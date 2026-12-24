<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import Icon from "./Icon.vue";
import ErrorBanner from "./ErrorBanner.vue";
import VimViewer from "./VimViewer.vue";
import GovSwitch from "./GovSwitch.vue";
import { copyText } from "./clipboard";
import { useModal } from "./useModal";
import {
  notifyPreviewDigest,
  patrolConfigGet,
  patrolConfigSave,
  patrolDiffEntries,
  patrolEntryDetail,
  patrolHistoryList,
  patrolPinEntry,
  patrolRunNow,
  patrolScheduleScript,
  agentEnv,
  type ArchiveEntryView,
  type DownstreamImpactView,
  type DigestPreviewView,
  type PatrolDetailView,
  type PatrolHistoryView,
  type PatrolView,
} from "./api";
import { activeConnection, go, loadLedger, openTable, projectRoot, state, t, toast } from "./state";
import { useQueryPreset } from "./queryBus";
import { patrolDecisionLabel, patrolGitLabel } from "./i18n";
import { formatStamp } from "./time";

const planEl = ref<HTMLElement | null>(null);
const detailEl = ref<HTMLElement | null>(null);
const previewEl = ref<HTMLElement | null>(null);
const plan = ref<PatrolView | null>(null);
const history = ref<PatrolHistoryView | null>(null);
const planOpen = ref(false);
const busy = ref(false);
const error = ref("");
const lastRun = ref<string>("");
const scriptCopied = ref(false);
const detail = ref<PatrolDetailView | null>(null);
const diffText = ref("");
const diffNote = ref("");
const diffFrom = ref("");
const diffTo = ref("");
const preview = ref<DigestPreviewView | null>(null);
const form = ref({
  enabled: false,
  interval_hours: 24,
  retain: 30,
  archive_dir: "",
  git_commit: false,
  git_template: "",
  policy: { send_on_new_issues: true, send_on_structural_changes: true, send_on_first_run: false },
});

const planModal = useModal({
  open: planOpen,
  container: planEl,
  busy,
  onClose: () => {
    planOpen.value = false;
  },
});

const detailOpen = computed({
  get: () => detail.value !== null,
  set: (open: boolean) => {
    if (!open) detail.value = null;
  },
});

const detailModal = useModal({
  open: detailOpen,
  container: detailEl,
  onClose: () => {
    detail.value = null;
  },
});

const previewOpen = computed({
  get: () => preview.value !== null,
  set: (open: boolean) => {
    if (!open) preview.value = null;
  },
});

const previewModal = useModal({
  open: previewOpen,
  container: previewEl,
  onClose: () => {
    preview.value = null;
  },
});

const entries = computed<ArchiveEntryView[]>(() => history.value?.entries ?? []);
const impactGroups = computed(() => {
  const latest = entries.value[0];
  const impacts: DownstreamImpactView[] = latest?.downstream_impact ?? [];
  const grouped = new Map<string, DownstreamImpactView[]>();
  for (const item of impacts) {
    const list = grouped.get(item.source_table) ?? [];
    list.push(item);
    grouped.set(item.source_table, list);
  }
  return Array.from(grouped.entries())
    .map(([source, items]) => ({
      source,
      items: items.slice().sort((a, b) => a.hops - b.hops || a.affected_table.localeCompare(b.affected_table)),
    }))
    .sort((a, b) => b.items.length - a.items.length || a.source.localeCompare(b.source));
});
const totalImpactedTables = computed(() => {
  const seen = new Set<string>();
  for (const group of impactGroups.value) {
    for (const item of group.items) seen.add(item.affected_table);
  }
  return seen.size;
});

type ImpactLayerFilter = "ALL" | "ADS" | "DWS";
type ArchiveStatusFilter = "all" | "pinned" | "issues" | "changes";
const impactQuery = ref("");
const impactLayer = ref<ImpactLayerFilter>("ALL");
const archiveQuery = ref("");
const archiveFilter = ref<ArchiveStatusFilter>("all");

const filteredImpactGroups = computed(() => {
  const needle = impactQuery.value.trim().toLowerCase();
  const out: { source: string; items: DownstreamImpactView[] }[] = [];
  for (const group of impactGroups.value) {
    const items = group.items.filter((item) => {
      if (impactLayer.value !== "ALL" && item.layer.toUpperCase() !== impactLayer.value) return false;
      if (!needle) return true;
      return `${group.source} ${item.affected_table} ${item.layer} ${item.path.join(" ")}`.toLowerCase().includes(needle);
    });
    if (items.length) out.push({ source: group.source, items });
  }
  return out;
});

const filteredImpactCount = computed(() =>
  filteredImpactGroups.value.reduce((sum, g) => sum + g.items.length, 0),
);

const filteredEntries = computed(() => {
  const needle = archiveQuery.value.trim().toLowerCase();
  return entries.value.filter((entry) => {
    if (archiveFilter.value === "pinned" && !entry.starred) return false;
    if (archiveFilter.value === "issues" && entry.issue_count <= 0) return false;
    if (archiveFilter.value === "changes" && entry.change_total <= 0) return false;
    if (!needle) return true;
    const hay = `${entry.id} ${formatStamp(entry.created_at, state.lang)} ${(entry.issue_ids ?? []).join(" ")}`.toLowerCase();
    return hay.includes(needle);
  });
});

const latestSummary = computed(() => {
  const latest = entries.value[0];
  if (!latest) return null;
  const prev = entries.value[1] ?? null;
  const impacts = latest.downstream_impact ?? [];
  let adsCount = 0;
  let dwsCount = 0;
  for (const item of impacts) {
    const upper = item.layer.toUpperCase();
    if (upper === "ADS") adsCount += 1;
    else if (upper === "DWS") dwsCount += 1;
  }
  const health: "pass" | "warn" | "fail" =
    adsCount > 0 ? "fail" : latest.issue_count > 0 || latest.change_total > 0 || dwsCount > 0 ? "warn" : "pass";
  const issueDelta = prev ? latest.issue_count - prev.issue_count : null;
  const issueDeltaText = issueDelta === null ? "" : issueDelta > 0 ? `+${issueDelta}` : String(issueDelta);
  return {
    latest,
    health,
    healthLabel: health === "fail" ? t("patrolStatusFail") : health === "warn" ? t("patrolStatusWarn") : t("patrolStatusPass"),
    issueDeltaText,
    adsCount,
    dwsCount,
  };
});

function buildPatrolDigest(entry: ArchiveEntryView): string {
  const impacts = entry.downstream_impact ?? [];
  const hasAds = impacts.some((item) => item.layer.toUpperCase() === "ADS");
  const statusText =
    entry.issue_count === 0 && entry.change_total === 0
      ? t("patrolStatusPass")
      : hasAds
        ? t("patrolStatusFail")
        : t("patrolStatusWarn");
  const conn = activeConnection.value?.name || activeConnection.value?.database || projectRoot.value || "—";
  const lines: string[] = [
    `# dbcanon Patrol Digest — ${statusText}`,
    "",
    `- ${conn} · ${formatStamp(entry.created_at, state.lang)} · \`${shortId(entry.id)}\``,
    `- ${t("patrolKpiScope", entry.table_count, entry.column_count)}`,
    `- ${t("patrolIssues")}: ${entry.issue_count} · ${t("patrolStructural")}: ${entry.change_total} · ${t("patrolKpiImpact")}: ${impacts.length}`,
  ];
  if (impacts.length) {
    lines.push("", `## ${t("patrolImpactTitle")}`);
    const sorted = impacts
      .slice()
      .sort((a, b) => (a.layer.toUpperCase() === "ADS" ? 0 : 1) - (b.layer.toUpperCase() === "ADS" ? 0 : 1) || a.hops - b.hops);
    for (const item of sorted.slice(0, 15)) {
      lines.push(`- [${item.layer}] \`${item.source_table}\` → \`${item.affected_table}\` (${item.hops} hops): ${item.path.join(" → ")}`);
    }
  }
  if ((entry.issue_ids ?? []).length) {
    lines.push("", `## ${t("patrolIssues")}`, ...entry.issue_ids.slice(0, 10).map((id) => `- \`${id}\``));
  }
  return lines.join("\n");
}

async function copyLatestDigest(): Promise<void> {
  const latest = entries.value[0];
  if (!latest) return;
  await copyText(buildPatrolDigest(latest));
  toast(t("patrolDigestCopied"));
}

async function copyEntryDigest(entry: ArchiveEntryView): Promise<void> {
  await copyText(buildPatrolDigest(entry));
  toast(t("patrolDigestCopied"));
}

async function copyPreviewDigest(): Promise<void> {
  if (!preview.value) return;
  await copyText(`# ${preview.value.title}\n\n${preview.value.text}`);
  toast(t("patrolDigestCopied"));
}

async function copyDetailIssues(): Promise<void> {
  if (!detail.value) return;
  await copyText(detail.value.issues_markdown);
  toast(t("toastCopied"));
}

async function copyDiffText(): Promise<void> {
  if (!diffText.value) return;
  await copyText(diffText.value);
  toast(t("toastCopied"));
}

const intervalValid = computed(() => {
  const value = Number(form.value.interval_hours);
  return Number.isInteger(value) && value >= 1 && value <= 720;
});

const retainValid = computed(() => {
  const value = Number(form.value.retain);
  return Number.isInteger(value) && value >= 1 && value <= 365;
});

const intervalError = computed(() => (intervalValid.value ? "" : t("patrolRangeInvalid", 1, 720)));
const retainError = computed(() => (retainValid.value ? "" : t("patrolRangeInvalid", 1, 365)));

const samePair = computed(() => Boolean(diffFrom.value) && diffFrom.value === diffTo.value);

const samePairNote = computed(() =>
  samePair.value ? t("patrolDiffSame", shortId(diffFrom.value)) : "",
);

const enabledText = computed(() => (plan.value?.enabled ? t("patrolEnabled") : t("patrolDisabled")));

function shortId(value: string): string {
  return value.length > 8 ? value.slice(0, 8) : value;
}

function verifyImpactTable(tableName: string): void {
  useQueryPreset(`SELECT * FROM ${tableName} LIMIT 20;`, tableName);
  go("query");
}

function applyPlan(view: PatrolView): void {
  plan.value = view;
  form.value = {
    enabled: view.enabled,
    interval_hours: view.interval_hours,
    retain: view.retain,
    archive_dir: view.archive_dir,
    git_commit: view.git_commit,
    git_template: view.git_template,
    policy: { ...view.policy },
  };
}

async function load(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  error.value = "";
  try {
    applyPlan(await patrolConfigGet(root));
    history.value = await patrolHistoryList(root);
    if (!diffFrom.value) diffFrom.value = history.value.entries[1]?.id ?? "";
    if (!diffTo.value) diffTo.value = history.value.entries[0]?.id ?? "";
  } catch (reason) {
    error.value = String(reason);
  }
}

async function toggleEnabled(): Promise<void> {
  const root = projectRoot.value;
  const saved = plan.value;
  if (!root || !saved || busy.value) return;
  error.value = "";
  try {
    plan.value = await patrolConfigSave({
      project_root: root,
      enabled: !saved.enabled,
      interval_hours: saved.interval_hours,
      retain: saved.retain,
      archive_dir: saved.archive_dir.trim() || null,
      git_commit: saved.git_commit,
      git_template: saved.git_template.trim() || null,
      policy: saved.policy,
    });
  } catch (reason) {
    error.value = String(reason);
  }
}

async function savePlan(): Promise<void> {
  const root = projectRoot.value;
  if (!root || busy.value) return;
  if (!intervalValid.value || !retainValid.value) return;
  busy.value = true;
  error.value = "";
  try {
    applyPlan(
      await patrolConfigSave({
        project_root: root,
        enabled: form.value.enabled,
        interval_hours: Number(form.value.interval_hours),
        retain: Number(form.value.retain),
        archive_dir: form.value.archive_dir.trim() || null,
        git_commit: form.value.git_commit,
        git_template: form.value.git_template.trim() || null,
        policy: form.value.policy,
      }),
    );
    planOpen.value = false;
    toast(t("patrolPlanSaved"));
  } catch (reason) {
    error.value = String(reason);
  } finally {
    busy.value = false;
  }
}

async function runNow(): Promise<void> {
  const root = projectRoot.value;
  if (!root || busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    const result = await patrolRunNow({ project_root: root, lang: state.lang });
    lastRun.value = `${result.entry.id} · ${patrolGitLabel(state.lang, result.git)} · ${patrolDecisionLabel(state.lang, result.notify_decision)}`;
    toast(t("patrolRunDone", result.new_issues, result.structural_changes));
    await load();
    void loadLedger();
  } catch (reason) {
    error.value = String(reason);
  } finally {
    busy.value = false;
  }
}

async function pin(entry: ArchiveEntryView): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  error.value = "";
  try {
    plan.value = await patrolPinEntry({ project_root: root, id: entry.id, pinned: !entry.starred });
    history.value = await patrolHistoryList(root);
  } catch (reason) {
    error.value = String(reason);
  }
}

async function openDetail(entry: ArchiveEntryView): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  error.value = "";
  try {
    detail.value = await patrolEntryDetail({ project_root: root, id: entry.id });
  } catch (reason) {
    error.value = String(reason);
  }
}

async function compare(): Promise<void> {
  const root = projectRoot.value;
  if (!root || !diffFrom.value || !diffTo.value || samePair.value) return;
  error.value = "";
  try {
    const result = await patrolDiffEntries({
      project_root: root,
      from: diffFrom.value,
      to: diffTo.value,
      lang: state.lang,
    });
    diffText.value = result.markdown;
    diffNote.value = result.markdown.trim() ? "" : t("patrolDiffEmpty");
  } catch (reason) {
    error.value = String(reason);
  }
}

async function exportScript(os: string): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  error.value = "";
  scriptCopied.value = false;
  try {
    const discovered = await agentEnv({ project_root: root, allow_readonly_query: false });
    if (!discovered.cli_path) {
      error.value = t("patrolScriptNoCli");
      return;
    }
    const script = await patrolScheduleScript({
      project_root: root,
      os,
      cli_path: discovered.cli_path,
    });
    toast(t("patrolScriptSaved", script.written_path));
    try {
      await copyText(script.content);
      scriptCopied.value = true;
    } catch {
      scriptCopied.value = false;
    }
  } catch (reason) {
    error.value = String(reason);
  }
}

async function loadPreview(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  error.value = "";
  try {
    preview.value = await notifyPreviewDigest({ project_root: root, lang: state.lang });
  } catch (reason) {
    error.value = String(reason);
  }
}

onMounted(() => {
  void load();
});
</script>

<template>
  <div class="canvas-container fluid-wide patrol-page">
    <div class="page-title-row">
      <div class="page-title-main">
        <h1 class="page-h1">{{ t("patrolTitle") }}</h1>
        <p class="page-subtitle">{{ t("patrolDesc") }}</p>
      </div>
      <div class="title-actions">
        <button class="btn btn-sm" :disabled="!entries.length" @click="copyLatestDigest()">
          <Icon name="copy" :size="12" />
          <span>{{ t("patrolCopyDigest") }}</span>
        </button>
        <button class="btn btn-sm" :disabled="!projectRoot" @click="planOpen = true">{{ t("patrolPlan") }}</button>
        <button class="btn btn-sm" :disabled="!projectRoot" @click="loadPreview()">{{ t("settingNotifyPreview") }}</button>
        <button class="btn btn-sm btn-primary" :disabled="busy || !projectRoot" @click="runNow()">
          {{ busy ? t("loading") : t("patrolRun") }}
        </button>
      </div>
    </div>

    <section v-if="!projectRoot" class="well patrol-well" role="status">
      <div class="section-note patrol-empty-block">{{ t("patrolNoProject") }}</div>
    </section>

    <template v-else>
      <div class="policy-strip patrol-strip">
        <span class="section-note">{{ t("patrolToggle") }}</span>
        <GovSwitch
          :model-value="plan?.enabled ?? false"
          :label="enabledText"
          :aria-label="t('patrolToggle')"
          :disabled="busy || !plan"
          @update:model-value="toggleEnabled()"
        />
        <span class="policy-sep">·</span>
        <span class="mono section-note">
          {{ history?.next_run_at ? t("patrolNextRun", formatStamp(history.next_run_at, state.lang)) : t("patrolNoPlan") }}
        </span>
        <span class="policy-sep">·</span>
        <span class="mono section-note">{{ history?.archive_dir ?? plan?.archive_dir ?? "—" }}</span>
      </div>
      <p v-if="plan?.enabled" class="section-note patrol-note">{{ t("patrolInAppHint") }}</p>
      <p v-if="lastRun" class="mono section-note patrol-note" role="status">{{ lastRun }}</p>
      <ErrorBanner v-if="error" :summary="error" />

      <div v-if="latestSummary" class="patrol-kpi-grid">
        <div class="patrol-kpi-card">
          <span class="patrol-kpi-label">{{ t("patrolKpiHealth") }}</span>
          <div class="patrol-kpi-value-row">
            <span class="patrol-health-pill" :class="`is-${latestSummary.health}`">{{ latestSummary.healthLabel }}</span>
          </div>
          <span class="section-note mono">{{ formatStamp(latestSummary.latest.created_at, state.lang) }}</span>
        </div>
        <div class="patrol-kpi-card">
          <span class="patrol-kpi-label">{{ t("patrolKpiIssues") }}</span>
          <div class="patrol-kpi-value-row">
            <strong class="patrol-kpi-num tabular">{{ latestSummary.latest.issue_count }}</strong>
            <span v-if="latestSummary.issueDeltaText" class="section-note tabular">{{ t("patrolKpiDeltaPrev", latestSummary.issueDeltaText) }}</span>
          </div>
          <span class="section-note">{{ t("patrolEntryCount", entries.length) }}</span>
        </div>
        <div class="patrol-kpi-card">
          <span class="patrol-kpi-label">{{ t("patrolKpiChanges") }}</span>
          <div class="patrol-kpi-value-row">
            <strong class="patrol-kpi-num tabular">{{ latestSummary.latest.change_total }}</strong>
          </div>
          <span class="section-note tabular">{{ t("patrolKpiScope", latestSummary.latest.table_count, latestSummary.latest.column_count) }}</span>
        </div>
        <div class="patrol-kpi-card">
          <span class="patrol-kpi-label">{{ t("patrolKpiImpact") }}</span>
          <div class="patrol-kpi-value-row">
            <strong class="patrol-kpi-num tabular">{{ totalImpactedTables }}</strong>
          </div>
          <span class="section-note mono tabular">ADS {{ latestSummary.adsCount }} · DWS {{ latestSummary.dwsCount }}</span>
        </div>
      </div>

      <div v-if="impactGroups.length" class="well patrol-well patrol-impact-card" role="alert">
        <div class="section-head">
          <h2 class="section-title">{{ t("patrolImpactTitle") }}</h2>
          <span class="badge mono patrol-impact-badge">{{ t("patrolImpactBadge", totalImpactedTables) }}</span>
        </div>
        <div class="patrol-filter-bar">
          <div class="dc-search patrol-filter-search">
            <span class="dc-search__icon"><Icon name="search" :size="12" /></span>
            <input v-model="impactQuery" class="input" type="text" :placeholder="t('patrolImpactSearch')" />
          </div>
          <div class="patrol-filter-chips">
            <button type="button" class="patrol-chip" :class="{ active: impactLayer === 'ALL' }" @click="impactLayer = 'ALL'">{{ t("patrolImpactLayerAll") }}</button>
            <button type="button" class="patrol-chip is-ads" :class="{ active: impactLayer === 'ADS' }" @click="impactLayer = 'ADS'">ADS</button>
            <button type="button" class="patrol-chip is-dws" :class="{ active: impactLayer === 'DWS' }" @click="impactLayer = 'DWS'">DWS</button>
            <span class="section-note tabular">{{ filteredImpactCount }} / {{ totalImpactedTables }}</span>
          </div>
        </div>
        <div v-if="!filteredImpactGroups.length" class="section-note">{{ t("patrolImpactNoMatch") }}</div>
        <div v-else class="patrol-impact-groups">
          <div v-for="group in filteredImpactGroups" :key="group.source" class="patrol-impact-group">
            <div class="patrol-impact-head">
              <button type="button" class="patrol-impact-source-btn mono" @click="openTable(group.source)">
                {{ t("patrolImpactSource", group.source, group.items.length) }}
              </button>
            </div>
            <ul class="patrol-impact-list">
              <li v-for="item in group.items" :key="`${item.source_table}-${item.affected_table}`" class="patrol-impact-row">
                <span class="badge mono patrol-layer-badge" :class="`patrol-layer-${item.layer.toLowerCase()}`">{{ item.layer }}</span>
                <span class="mono">{{ item.affected_table }}</span>
                <span class="section-note tabular">{{ t("patrolImpactHops", item.hops) }}</span>
                <span class="section-note mono patrol-impact-path">{{ item.path.join(" → ") }}</span>
                <span class="patrol-impact-actions">
                  <button type="button" class="btn btn-sm" @click="openTable(item.affected_table)">{{ t("patrolOpenTable") }}</button>
                  <button type="button" class="btn btn-sm" @click="verifyImpactTable(item.affected_table)">{{ t("patrolVerifyQuery") }}</button>
                </span>
              </li>
            </ul>
          </div>
        </div>
      </div>

      <div class="well patrol-well">
        <div class="section-head">
          <h2 class="section-title">{{ t("patrolTimeline") }}</h2>
          <span class="badge mono">{{ t("patrolEntryCount", entries.length) }}</span>
        </div>
        <div v-if="entries.length" class="patrol-filter-bar">
          <div class="dc-search patrol-filter-search">
            <span class="dc-search__icon"><Icon name="search" :size="12" /></span>
            <input v-model="archiveQuery" class="input" type="text" :placeholder="t('patrolArchiveSearch')" />
          </div>
          <div class="patrol-filter-chips">
            <button type="button" class="patrol-chip" :class="{ active: archiveFilter === 'all' }" @click="archiveFilter = 'all'">{{ t("patrolFilterAll") }}</button>
            <button type="button" class="patrol-chip" :class="{ active: archiveFilter === 'pinned' }" @click="archiveFilter = 'pinned'">{{ t("patrolFilterPinned") }}</button>
            <button type="button" class="patrol-chip" :class="{ active: archiveFilter === 'issues' }" @click="archiveFilter = 'issues'">{{ t("patrolFilterIssues") }}</button>
            <button type="button" class="patrol-chip" :class="{ active: archiveFilter === 'changes' }" @click="archiveFilter = 'changes'">{{ t("patrolFilterChanges") }}</button>
            <button
              v-if="archiveFilter !== 'all' || archiveQuery.trim()"
              type="button"
              class="btn btn-sm btn-quiet"
              @click="archiveFilter = 'all'; archiveQuery = ''"
            >
              {{ t("patrolFilterReset") }}
            </button>
          </div>
        </div>
        <div v-if="entries.length && !filteredEntries.length" class="section-note">{{ t("patrolFilterEmpty") }}</div>
        <div v-else-if="entries.length" class="archive-timeline">
          <div v-for="entry in filteredEntries" :key="entry.id" class="policy-strip patrol-strip">
            <span class="mono patrol-entry-time">{{ formatStamp(entry.created_at, state.lang) }}</span>
            <span class="section-note">{{ t("patrolIssues") }} {{ entry.issue_count }}</span>
            <span class="section-note">{{ t("patrolStructural") }} {{ entry.change_total }}</span>
            <span class="section-note mono">{{ entry.table_count }} / {{ entry.column_count }}</span>
            <span v-if="entry.starred" class="badge mono">{{ t("patrolPin") }}</span>
            <div class="patrol-entry-actions">
              <button type="button" class="btn btn-sm" :title="t('patrolCopyDigest')" @click="copyEntryDigest(entry)">
                <Icon name="copy" :size="12" />
              </button>
              <button class="btn btn-sm" @click="openDetail(entry)">{{ t("patrolDetail") }}</button>
              <button class="btn btn-sm" @click="pin(entry)">{{ entry.starred ? t("patrolUnpin") : t("patrolPin") }}</button>
            </div>
          </div>
        </div>
        <div v-else class="archive-timeline">
          <div class="section-note patrol-empty-block">{{ t("patrolEmptyTitle") }}</div>
          <p class="section-note">{{ t("patrolEmptyHint") }}</p>
        </div>
      </div>

      <div v-if="entries.length > 1" class="well patrol-well-tight">
        <div class="section-head">
          <h2 class="section-title">{{ t("patrolDiffTitle") }}</h2>
          <span class="section-note">{{ t("patrolCompareHint") }}</span>
        </div>
        <div class="patrol-diff-row">
          <select v-model="diffFrom" class="select patrol-diff-select" :aria-label="t('patrolDiffTitle')">
            <option v-for="entry in entries" :key="entry.id" :value="entry.id">
              {{ formatStamp(entry.created_at, state.lang) }} · {{ shortId(entry.id) }}
            </option>
          </select>
          <span class="section-note">→</span>
          <select v-model="diffTo" class="select patrol-diff-select" :aria-label="t('patrolDiffTitle')">
            <option v-for="entry in entries" :key="entry.id" :value="entry.id">
              {{ formatStamp(entry.created_at, state.lang) }} · {{ shortId(entry.id) }}
            </option>
          </select>
          <button class="btn btn-sm" :disabled="samePair" @click="compare()">{{ t("patrolCompare") }}</button>
          <button v-if="diffText" type="button" class="btn btn-sm" @click="copyDiffText()">
            <Icon name="copy" :size="12" />
            <span>{{ t("patrolCopyDiff") }}</span>
          </button>
        </div>
        <p v-if="samePairNote" class="cw-warn" role="alert">
          <Icon name="alert" :size="12" />
          <span>{{ samePairNote }}</span>
        </p>
        <p v-if="diffNote" class="section-note patrol-note" role="status">
          <Icon name="check" :size="12" />
          <span>{{ diffNote }}</span>
        </p>
        <VimViewer v-if="diffText" :text="diffText" filename="diff.patch" max-height="320px" class="patrol-note" />
      </div>
    </template>

    <div v-if="planOpen" class="backdrop drawer-backdrop" @click.self="planModal.closeFromOverlay()">
      <aside ref="planEl" class="drawer-sheet wide" role="dialog" aria-modal="true" :aria-label="t('patrolPlan')">
        <div class="modal-head">
          <div class="modal-title">{{ t("patrolPlan") }}</div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="planModal.close()">
            <Icon name="close" :size="14" />
          </button>
        </div>
        <div class="modal-body">
          <div class="setting-row">
            <label class="setting-label" for="patrol-interval">{{ t("patrolPlanInterval") }}</label>
            <div class="setting-field-group">
              <input
                id="patrol-interval"
                v-model.number="form.interval_hours"
                class="input patrol-range-input"
                type="number"
                min="1"
                max="720"
                :aria-invalid="intervalError ? 'true' : undefined"
                :aria-describedby="intervalError ? 'patrol-interval-error' : undefined"
              />
              <span v-if="intervalError" id="patrol-interval-error" class="setting-inline-error" role="alert">
                <Icon name="alert" :size="12" />
                <span>{{ intervalError }}</span>
              </span>
            </div>
          </div>
          <div class="setting-row">
            <label class="setting-label" for="patrol-retain">{{ t("patrolPlanRetain") }}</label>
            <div class="setting-field-group">
              <input
                id="patrol-retain"
                v-model.number="form.retain"
                class="input patrol-range-input"
                type="number"
                min="1"
                max="365"
                :aria-invalid="retainError ? 'true' : undefined"
                :aria-describedby="retainError ? 'patrol-retain-error' : undefined"
              />
              <span v-if="retainError" id="patrol-retain-error" class="setting-inline-error" role="alert">
                <Icon name="alert" :size="12" />
                <span>{{ retainError }}</span>
              </span>
            </div>
          </div>
          <div class="setting-row">
            <label class="setting-label" for="patrol-archive">{{ t("patrolPlanArchive") }}</label>
            <input id="patrol-archive" v-model="form.archive_dir" class="input mono" type="text" autocomplete="off" />
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("patrolPlanGit") }}</span>
            <GovSwitch v-model="form.git_commit" :label="t('patrolPlanGit')" :aria-label="t('patrolPlanGit')" />
          </div>
          <div class="setting-row">
            <label class="setting-label" for="patrol-template">{{ t("patrolPlanTemplate") }}</label>
            <input id="patrol-template" v-model="form.git_template" class="input mono" type="text" autocomplete="off" />
          </div>
          <div class="section-head setting-sub-tabs">
            <h2 class="section-title">{{ t("patrolPlanPolicy") }}</h2>
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("patrolPolicyNew") }}</span>
            <GovSwitch
              v-model="form.policy.send_on_new_issues"
              :label="t('patrolPolicyNew')"
              :aria-label="t('patrolPolicyNew')"
            />
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("patrolPolicyStructural") }}</span>
            <GovSwitch
              v-model="form.policy.send_on_structural_changes"
              :label="t('patrolPolicyStructural')"
              :aria-label="t('patrolPolicyStructural')"
            />
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("patrolPolicyFirst") }}</span>
            <GovSwitch
              v-model="form.policy.send_on_first_run"
              :label="t('patrolPolicyFirst')"
              :aria-label="t('patrolPolicyFirst')"
            />
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("patrolScriptExport") }}</span>
            <div class="patrol-script-actions">
              <button class="btn btn-sm" @click="exportScript('windows')">Windows</button>
              <button class="btn btn-sm" @click="exportScript('macos')">macOS</button>
              <button class="btn btn-sm" @click="exportScript('linux')">Linux</button>
            </div>
          </div>
          <p v-if="scriptCopied" class="section-note patrol-note" role="status">
            <Icon name="check" :size="12" />
            <span>{{ t("patrolScriptCopied") }}</span>
          </p>
          <div class="patrol-detail-actions">
            <button class="btn btn-teal" :disabled="busy || !intervalValid || !retainValid" @click="savePlan()">
              {{ t("patrolPlanSave") }}
            </button>
            <button class="btn" @click="planModal.close()">{{ t("cancel") }}</button>
          </div>
        </div>
      </aside>
    </div>

    <div v-if="detail" class="backdrop drawer-backdrop" @click.self="detailModal.closeFromOverlay()">
      <aside ref="detailEl" class="drawer-sheet wide" role="dialog" aria-modal="true" :aria-label="t('patrolDetail')">
        <div class="modal-head">
          <div>
            <div class="modal-title mono">{{ detail.entry.id }}</div>
            <div class="section-note">{{ formatStamp(detail.entry.created_at, state.lang) }}</div>
          </div>
          <div class="patrol-entry-actions">
            <button type="button" class="btn btn-sm" @click="copyDetailIssues()">
              <Icon name="copy" :size="12" />
              <span>{{ t("patrolCopyIssues") }}</span>
            </button>
            <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="detailModal.close()">
              <Icon name="close" :size="14" />
            </button>
          </div>
        </div>
        <div class="modal-body">
          <div class="policy-strip patrol-strip">
            <span class="section-note">{{ t("patrolIssues") }} {{ detail.entry.issue_count }}</span>
            <span class="section-note">{{ t("patrolStructural") }} {{ detail.entry.change_total }}</span>
            <span class="section-note mono">{{ detail.entry.table_count }} / {{ detail.entry.column_count }}</span>
          </div>
          <VimViewer :text="detail.issues_markdown" filename="issues.md" max-height="460px" class="patrol-note" />
        </div>
      </aside>
    </div>

    <div v-if="preview" class="backdrop" @click.self="previewModal.closeFromOverlay()">
      <div ref="previewEl" class="modal-sheet patrol-preview-sheet" role="dialog" aria-modal="true" :aria-label="t('settingNotifyPreview')">
        <div class="modal-head">
          <div>
            <div class="modal-title">{{ t("settingNotifyPreview") }}</div>
            <div class="section-note">{{ patrolDecisionLabel(state.lang, preview.send_decision) }}</div>
          </div>
          <div class="patrol-entry-actions">
            <button type="button" class="btn btn-sm" @click="copyPreviewDigest()">
              <Icon name="copy" :size="12" />
              <span>{{ t("patrolCopyDigest") }}</span>
            </button>
            <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="previewModal.close()">
              <Icon name="close" :size="14" />
            </button>
          </div>
        </div>
        <div class="modal-body">
          <p class="mono patrol-preview-title">{{ preview.title }}</p>
          <VimViewer :text="preview.text" :filename="preview.title" max-height="320px" class="patrol-note" />
          <p class="section-note patrol-preview-note">
            {{ t("patrolNewIssues") }} {{ preview.new_issues }} · {{ t("patrolIssues") }} {{ preview.total_issues }}
          </p>
        </div>
      </div>
    </div>
  </div>
</template>
