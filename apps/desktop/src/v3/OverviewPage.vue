<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Icon from "./Icon.vue";
import VimViewer from "./VimViewer.vue";
import {
  activeConnection,
  fieldPage,
  gateReport,
  go,
  ledger,
  loadOverview,
  openTable,
  overview,
  overviewLoading,
  workload,
  projectRoot,
  runDemo,
  state,
  t,
  toast,
} from "./state";
import {
  aiDraftAcceptBatch,
  aiDraftComments,
  exportBundle,
  exportStatus,
  type ArtifactInfo,
  type CatalogColumn,
} from "./api";
import { openPath } from "../api";

const GATE_LABELS: Record<string, string> = {
  column_comment_coverage: "gateCheckCoverage",
  missing_columns: "gateCheckMissingColumns",
  missing_tables: "gateCheckMissingTables",
  conflicts: "gateCheckConflicts",
  open_issues: "gateCheckOpenIssues",
  semantic_mismatch: "gateCheckSemanticMismatch",
  snapshot_freshness: "gateCheckFreshness",
};

const ledgerPoints = computed(() => ledger.value.slice(-12));
const ledgerLatest = computed(() =>
  ledger.value.length ? ledger.value[ledger.value.length - 1] : null,
);
const ledgerDelta = computed(() => {
  const points = ledger.value;
  if (points.length < 2) return null;
  const delta =
    points[points.length - 1].comment_coverage_pct - points[points.length - 2].comment_coverage_pct;
  return Math.round(delta * 10) / 10;
});
const ledgerSpark = computed(() => {
  const points = ledgerPoints.value;
  if (points.length < 2) return "";
  const width = 132;
  const height = 30;
  const pad = 3;
  return points
    .map((point, index) => {
      const x = pad + (index * (width - pad * 2)) / (points.length - 1);
      const y = pad + ((100 - Math.max(0, Math.min(100, point.comment_coverage_pct))) / 100) * (height - pad * 2);
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");
});

const failedChecks = computed(() =>
  (gateReport.value?.checks ?? []).filter((check) => !check.passed),
);

function gateCheckLabel(check: { id: string; actual: string; required: string }): string {
  const key = GATE_LABELS[check.id] ?? check.id;
  return t("gateCheckLine", t(key), check.actual, check.required);
}

const tab = ref<"overview" | "dictionary" | "exports">("overview");
const acceptingDrafts = ref(false);
const draftingProject = ref(false);

async function draftForProject(): Promise<void> {
  const root = projectRoot.value;
  if (!root || draftingProject.value) return;
  draftingProject.value = true;
  let total = 0;
  try {
    for (let round = 0; round < 5; round += 1) {
      const result = await aiDraftComments({ project_root: root, limit: 20 });
      total += result.drafts.length;
      if (result.drafts.length < 20) break;
    }
    await loadOverview();
    toast(total > 0 ? t("aiDraftProjectDone", total) : t("aiDraftProjectEmpty"));
  } catch (reason) {
    toast(String(reason));
  } finally {
    draftingProject.value = false;
  }
}

async function acceptAllProjectDrafts(): Promise<void> {
  const root = projectRoot.value;
  if (!root || acceptingDrafts.value) return;
  acceptingDrafts.value = true;
  try {
    const result = await aiDraftAcceptBatch({ project_root: root });
    await loadOverview();
    toast(t("aiDraftAcceptedAll", result.accepted));
  } catch (reason) {
    toast(String(reason));
  } finally {
    acceptingDrafts.value = false;
  }
}
const prefixFilter = ref("all");
const tableQuery = ref("");
const expanded = ref<Record<string, boolean>>({});
const dictRows = ref<CatalogColumn[]>([]);
const dictTotal = ref(0);
const dictMatched = ref(0);
const dictPage = ref(0);
const dictQuery = ref("");
const dictStatus = ref("all");
const dictBusy = ref(false);
const artifactKey = ref("");
const artifacts = ref<ArtifactInfo[]>([]);
const artifactDir = ref("");
const artifactBusy = ref(false);

const OBJECT_PAGE = 40;
const objectPage = ref(0);
const objectPages = computed(() => Math.max(1, Math.ceil(filteredTables.value.length / OBJECT_PAGE)));
const pagedTables = computed(() => {
  const start = objectPage.value * OBJECT_PAGE;
  return filteredTables.value.slice(start, start + OBJECT_PAGE);
});

const PAGE = 80;
const ROW = 34;
const viewport = ref<HTMLDivElement | null>(null);

const counts = computed(() => overview.value?.counts ?? null);
const tables = computed(() => overview.value?.tables ?? []);

const prefixes = computed(() => {
  const set = new Set<string>();
  for (const table of tables.value) if (table.prefix) set.add(table.prefix);
  return [...set].sort();
});

const filteredTables = computed(() => {
  const needle = tableQuery.value.trim().toLowerCase();
  return tables.value.filter((table) => {
    if (prefixFilter.value !== "all" && table.prefix !== prefixFilter.value) return false;
    if (!needle) return true;
    return `${table.name} ${table.schema} ${table.comment ?? ""}`.toLowerCase().includes(needle);
  });
});

watch([tableQuery, prefixFilter], () => {
  objectPage.value = 0;
});

const issueGroups = computed(() =>
  tables.value
    .filter((table) => table.issue_count > 0)
    .sort((left, right) => right.issue_count - left.issue_count)
    .slice(0, 6),
);

const nextTask = computed(() => {
  const metrics = counts.value;
  const issues = metrics?.issues ?? 0;
  const drafts = metrics?.drafts_pending ?? 0;
  const coverage = metrics?.coverage_pct ?? 0;
  if (issues > 0) {
    return { key: "workIssues", value: String(issues), action: () => go("issues") };
  }
  if (drafts > 0) {
    return { key: "workDrafts", value: String(drafts), action: () => void acceptAllProjectDrafts() };
  }
  if (coverage < 100) {
    return { key: "workSemantic", value: "", action: () => go("semantic") };
  }
  return {
    key: "workExport",
    value: "",
    action: () => {
      state.exportOpen = true;
    },
  };
});

const dictPages = computed(() => Math.max(1, Math.ceil(dictMatched.value / PAGE)));

const humanArtifacts = computed(() => artifacts.value.filter((file) => file.group === "human"));

const aiArtifacts = computed(() => artifacts.value.filter((file) => file.group === "ai"));

const selectedArtifact = computed(
  () => artifacts.value.find((file) => file.key === artifactKey.value) ?? artifacts.value[0] ?? null,
);

function artifactLabel(key: string): string {
  return t(`artifact_${key}`);
}

async function loadArtifacts(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  try {
    const bundle = await exportStatus({ project_root: root, lang: state.lang });
    artifacts.value = bundle.files;
    artifactDir.value = bundle.directory;
    if (!artifacts.value.some((file) => file.key === artifactKey.value)) {
      artifactKey.value = artifacts.value[0]?.key ?? "";
    }
  } catch (reason) {
    toast(String(reason));
  }
}

async function exportAll(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  artifactBusy.value = true;
  try {
    const bundle = await exportBundle({ project_root: root, lang: state.lang });
    artifacts.value = bundle.files;
    artifactDir.value = bundle.directory;
    toast(t("exportDone", bundle.files.length));
  } catch (reason) {
    toast(String(reason));
  } finally {
    artifactBusy.value = false;
  }
}

async function openArtifactDir(): Promise<void> {
  const target = selectedArtifact.value;
  if (!target || !artifactDir.value) return;
  const separator = target.path.includes("\\") ? "\\" : "/";
  const directory = target.path.split(separator).slice(0, -1).join(separator);
  try {
    await openPath(directory);
  } catch (reason) {
    toast(String(reason));
  }
}

async function loadDict(page = dictPage.value): Promise<void> {
  if (dictBusy.value) return;
  const root = projectRoot.value;
  if (!root) return;
  dictBusy.value = true;
  try {
    dictPage.value = page;
    const result = await fieldPage({
      project_root: root,
      q: dictQuery.value.trim(),
      status: dictStatus.value === "all" ? null : dictStatus.value,
      offset: page * PAGE,
      limit: PAGE,
    });
    dictRows.value = result.rows;
    dictTotal.value = result.total;
    dictMatched.value = result.matched;
  } finally {
    dictBusy.value = false;
  }
}



let dictTimer: number | undefined;

watch([dictQuery, dictStatus], () => {
  if (dictTimer !== undefined) window.clearTimeout(dictTimer);
  dictTimer = window.setTimeout(() => {
    if (viewport.value) viewport.value.scrollTop = 0;
    void loadDict(0);
  }, 220);
});

watch(tab, (value) => {
  if (value === "dictionary" && dictRows.value.length === 0) void loadDict(0);
  if (value === "exports" && artifacts.value.length === 0) void loadArtifacts();
});



function statusLabel(value: string): string {
  if (value === "confirmed") return t("statusConfirmed");
  if (value === "conflict") return t("statusConflict");
  if (value === "inferred") return t("statusInferred");
  return t("statusPending");
}

function statusClass(value: string): string {
  if (value === "confirmed") return "confirmed";
  if (value === "conflict") return "issue";
  if (value === "inferred") return "pending";
  return "missing";
}

function meaningLabel(row: CatalogColumn): string {
  if (row.meaning) return row.meaning;
  if (row.draft_state === "translation_pending" && row.source_comment) return row.source_comment;
  return t("statusMissing");
}
</script>

<template>
  <div class="canvas-container" :class="tab === 'overview' ? 'reading-narrow' : 'fluid-wide'">
    <div class="page-title-row">
      <div class="page-title-main">
        <h1 class="page-h1">{{ t("dossierTitle") }}</h1>
        <p class="page-subtitle">{{ t("dossierDesc") }}</p>
      </div>
    </div>

    <div v-if="!activeConnection" class="setup-grid" style="margin-top: 26px">
      <div class="well" style="padding: 18px">
        <h2 class="section-title">{{ t("emptyTitle") }}</h2>
        <p class="section-note">{{ t("emptyHint") }}</p>
        <div style="display: flex; gap: 8px; flex-wrap: wrap; margin-top: 12px">
          <button class="btn btn-primary" @click="state.connEditId = ''; state.connOpen = true">{{ t("emptyConnect") }}</button>
          <button class="btn" @click="runDemo()">{{ t("emptyDemo") }}</button>
          <button class="btn" disabled>{{ t("emptyPaste") }}</button>
        </div>
        <p class="section-note" style="margin-top: 8px">{{ t("emptyPasteNote") }}</p>
        <div class="onboarding-steps">
          <div><span class="onboarding-step">1</span><span>{{ t("onboardingStep1") }}</span></div>
          <div><span class="onboarding-step">2</span><span>{{ t("onboardingStep2") }}</span></div>
          <div><span class="onboarding-step">3</span><span>{{ t("onboardingStep3") }}</span></div>
        </div>
      </div>
    </div>

    <div v-else-if="overviewLoading" class="section-note" style="margin-top: 24px">{{ t("loading") }}</div>

    <div v-else-if="overview && !overview.ready" class="well" style="padding: 18px; margin-top: 24px">
      <h2 class="section-title">{{ t("emptyTitle") }}</h2>
      <p class="section-note">{{ overview.message }}</p>
      <div style="display: flex; gap: 8px; margin-top: 12px">
        <button class="btn btn-primary" @click="state.exportOpen = true">{{ t("export") }}</button>
      </div>
    </div>

    <template v-if="overview && overview.ready">
      <div
        v-if="gateReport"
        class="gate-strip"
        :class="gateReport.passed ? 'passed' : 'failed'"
      >
        <span class="gate-dot"></span>
        <strong>{{ gateReport.passed ? t("gatePassed") : t("gateFailed") }}</strong>
        <span class="gate-metric">
          {{ t("gateCoverage", gateReport.metrics.comment_coverage_pct) }}
        </span>
        <span v-for="check in gateReport.passed ? [] : failedChecks" :key="check.id" class="gate-check">
          {{ gateCheckLabel(check) }}
        </span>
      </div>
      <div class="well workbench-card">
        <div class="workbench-main">
          <span class="workbench-kicker">{{ t("workbenchKicker") }}</span>
          <strong class="workbench-title">{{ t(nextTask.key, nextTask.value) }}</strong>
          <span class="section-note">{{ t(`${nextTask.key}Hint`) }}</span>
        </div>
        <div class="workbench-actions">
          <button class="btn btn-teal" :aria-label="t(nextTask.key, nextTask.value)" @click="nextTask.action()">
            {{ t("workbenchContinue") }}
          </button>
          <button class="btn btn-sm" @click="go('semantic')">{{ t("navSemantic") }}</button>
        </div>
      </div>
      <div class="ledger-card">
        <div class="ledger-card-head">
          <strong>{{ t("ledgerTitle") }}</strong>
          <span v-if="ledgerLatest" class="section-note">
            {{ t("ledgerPoints", ledger.length) }}
          </span>
          <button class="btn btn-sm btn-quiet" style="margin-left: auto" @click="go('patrol')">
            {{ t("ledgerGoPatrol") }}
          </button>
        </div>
        <p v-if="!ledgerLatest" class="section-note" style="margin: 4px 0 0">{{ t("ledgerEmpty") }}</p>
        <template v-else>
          <div class="ledger-stats">
            <span class="ledger-main">
              <strong>{{ ledgerLatest.comment_coverage_pct.toFixed(1) }}%</strong>
              {{ t("ledgerCoverageLabel") }}
            </span>
            <span
              v-if="ledgerDelta !== null"
              :class="ledgerDelta >= 0 ? 'ledger-up' : 'ledger-down'"
            >
              {{ t("ledgerDelta", ledgerDelta >= 0 ? `+${ledgerDelta}` : `${ledgerDelta}`) }}
            </span>
            <span class="section-note">{{ t("ledgerMissing", ledgerLatest.missing_columns) }}</span>
            <span v-if="ledgerLatest.open_issues !== null" class="section-note">
              {{ t("ledgerOpenIssues", ledgerLatest.open_issues) }}
            </span>
          </div>
          <svg
            v-if="ledgerSpark"
            class="ledger-spark"
            viewBox="0 0 132 30"
            role="img"
            :aria-label="t('ledgerTitle')"
          >
            <polyline :points="ledgerSpark" fill="none" stroke="currentColor" stroke-width="1.8" />
          </svg>
        </template>
      </div>
      <div style="display: flex; gap: 8px; flex-wrap: wrap; margin-bottom: 12px">
        <button
          class="btn btn-teal-soft"
          :disabled="draftingProject"
          @click="draftForProject()"
        >
          {{ draftingProject ? t("aiDrafting") : t("aiDraftProjectButton") }}
        </button>
        <span class="section-note" style="align-self: center">{{ t("aiDraftProjectHint") }}</span>
      </div>
      <div class="editorial-ledger" aria-label="Database Ledger">
        <div class="ledger-cell">
          <div class="ledger-label">{{ t("ledgerTables") }}</div>
          <div class="ledger-val">{{ counts?.tables ?? 0 }}</div>
          <div class="ledger-sub mono">{{ overview.db_type ?? "—" }}</div>
        </div>
        <div class="ledger-cell">
          <div class="ledger-label">{{ t("ledgerViews") }}</div>
          <div class="ledger-val">{{ counts?.views ?? 0 }}</div>
          <div class="ledger-sub mono">{{ t("ledgerSource") }}</div>
        </div>
        <div class="ledger-cell">
          <div class="ledger-label">{{ t("ledgerFields") }}</div>
          <div class="ledger-val">{{ counts?.fields ?? 0 }}</div>
          <div class="ledger-sub tabular" :title="t('ledgerConfirmedHint')">
            {{ counts?.confirmed_fields ?? 0 }} {{ t("statusConfirmed") }}
          </div>
        </div>
        <div class="ledger-cell">
          <div class="ledger-label">{{ t("ledgerCoverage") }}</div>
          <div class="ledger-val teal">{{ counts?.coverage_pct ?? 0 }}%</div>
          <div class="ledger-sub tabular">{{ counts?.covered_fields ?? 0 }} / {{ counts?.fields ?? 0 }}</div>
        </div>
        <div class="ledger-cell">
          <div class="ledger-label">{{ t("ledgerIssues") }}</div>
          <div class="ledger-val" :class="{ issue: (counts?.issues ?? 0) > 0 }">{{ counts?.issues ?? 0 }}</div>
          <div class="ledger-sub">{{ counts?.drafts_pending ?? 0 }} {{ t("statusPrefill") }}</div>
          <button
            v-if="(counts?.drafts_pending ?? 0) > 0"
            class="btn btn-sm btn-teal"
            style="margin-top: 8px"
            :disabled="acceptingDrafts"
            @click="acceptAllProjectDrafts()"
          >
            {{ t("aiDraftAcceptAll", counts?.drafts_pending ?? 0) }}
          </button>
        </div>
      </div>

      <p v-if="workload" class="workload-line" :title="t('workloadHint')">
        {{ t("workloadLine", workload.decide, workload.prefill, workload.none) }}
      </p>

      <div class="seg-tabs" role="tablist" style="max-width: 620px">
        <button class="seg-tab" :class="{ active: tab === 'overview' }" @click="tab = 'overview'">{{ t("tabOverview") }}</button>
        <button class="seg-tab" :class="{ active: tab === 'dictionary' }" @click="tab = 'dictionary'">{{ t("tabDictionary") }}</button>
        <button class="seg-tab" :class="{ active: tab === 'exports' }" @click="tab = 'exports'">{{ t("tabExports") }}</button>
      </div>

      <template v-if="tab === 'overview'">
        <div class="section-head">
          <h2 class="section-title">{{ t("issueSection") }}</h2>
          <button class="btn btn-sm btn-quiet" @click="go('issues')">{{ t("navIssues") }}</button>
        </div>
        <div v-if="issueGroups.length">
          <div v-for="table in issueGroups" :key="table.name" class="issue-list-row">
            <div>
              <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap">
                <span class="badge issue">{{ table.issue_count }}</span>
                <strong class="mono" style="font-size: 13px">{{ table.name }}</strong>
                <span class="badge mono">{{ table.kind.toUpperCase() }}</span>
              </div>
              <div style="font-size: 12.5px; color: var(--ink-2); margin-top: 3px">{{ table.comment ?? t("tableMissing") }}</div>
            </div>
            <button class="btn btn-sm" @click="openTable(table.name)">{{ t("openTable") }}</button>
          </div>
        </div>
        <p v-else class="section-note">{{ t("issueEmpty") }}</p>

        <div class="section-head">
          <h2 class="section-title">{{ t("objectSection") }}</h2>
          <span class="section-note">{{ activeConnection?.project_root }}</span>
        </div>

        <div class="query-toolbar" style="margin-bottom: 12px">
          <div style="display: flex; align-items: center; gap: 4px; flex-wrap: wrap">
            <button class="btn btn-sm" :class="{ 'btn-teal-soft': prefixFilter === 'all' }" @click="prefixFilter = 'all'">
              {{ t("filterAll") }} ({{ tables.length }})
            </button>
            <button
              v-for="prefix in prefixes"
              :key="prefix"
              class="btn btn-sm mono"
              :class="{ 'btn-teal-soft': prefixFilter === prefix }"
              @click="prefixFilter = prefix"
            >
              {{ prefix }}*
            </button>
          </div>
          <div style="display: flex; align-items: center; gap: 8px">
            <input v-model="tableQuery" class="input" style="width: 220px" type="text" :placeholder="t('searchTables')" />
            <span class="mono tabular" style="font-size: 12px; color: var(--ink-3)">{{ filteredTables.length }} / {{ tables.length }}</span>
          </div>
        </div>

        <div class="table-wrap">
          <table class="precision-table">
            <thead>
              <tr>
                <th>{{ t("objectCol") }}</th>
                <th>{{ t("schemaCol") }}</th>
                <th>{{ t("rowsCol") }}</th>
                <th>{{ t("coverageCol") }}</th>
                <th>{{ t("summaryCol") }}</th>
              </tr>
            </thead>
            <tbody>
              <template v-for="table in pagedTables" :key="table.name">
                <tr>
                  <td>
                    <div style="display: inline-flex; align-items: center; gap: 6px">
                      <button
                        class="btn btn-sm btn-quiet"
                        style="padding: 2px 6px; font-family: var(--font-mono)"
                        :aria-expanded="Boolean(expanded[table.name])"
                        @click="expanded[table.name] = !expanded[table.name]"
                      >
                        {{ expanded[table.name] ? '▾' : '▸' }}
                      </button>
                      <button class="col-ident" style="border: 0; padding: 0; color: var(--teal); background: none" @click="openTable(table.name)">
                        {{ table.name }}
                      </button>
                    </div>
                  </td>
                  <td>
                    <span class="mono" style="font-size: 12px; color: var(--ink-2)">{{ table.schema }}</span>
                    · <span class="badge mono">{{ table.kind.toUpperCase() }}</span>
                  </td>
                  <td class="mono tabular" style="color: var(--ink-2)">{{ table.column_count }}</td>
                  <td>
                    <span class="coverage-bar-inline">
                      <span class="coverage-track">
                        <span
                          class="coverage-fill"
                          :style="{ width: `${table.column_count ? Math.round(((table.column_count - table.missing_count) / table.column_count) * 100) : 0}%` }"
                        ></span>
                      </span>
                      <span>{{ table.column_count ? Math.round(((table.column_count - table.missing_count) / table.column_count) * 100) : 0 }}%</span>
                    </span>
                  </td>
                  <td style="color: var(--ink-2)">{{ table.comment ?? "—" }}</td>
                </tr>
                <tr v-if="expanded[table.name]" class="dossier-expand-row">
                  <td colspan="5" style="padding: 0 12px 14px 36px; background: var(--bg-well)">
                    <div style="padding-top: 10px; font-size: 12px; color: var(--ink-2)">
                      {{ table.column_count }} {{ t("tablePart") }} · {{ table.missing_count }} {{ t("tableMissing") }} ·
                      {{ table.confirmed_count }} {{ t("statusConfirmed") }}
                    </div>
                    <button class="btn btn-sm" style="margin-top: 8px" @click="openTable(table.name)">{{ t("openTable") }}</button>
                  </td>
                </tr>
              </template>
            </tbody>
          </table>
        </div>
        <div v-if="objectPages > 1" class="pager-row">
          <button class="btn btn-sm" :disabled="objectPage === 0" @click="objectPage -= 1">{{ t("pagePrev") }}</button>
          <span class="mono tabular section-note">{{ t("pageOf", objectPage + 1, objectPages, pagedTables.length) }}</span>
          <button class="btn btn-sm" :disabled="objectPage + 1 >= objectPages" @click="objectPage += 1">{{ t("pageNext") }}</button>
        </div>
      </template>

      <template v-else-if="tab === 'dictionary'">
        <div class="query-toolbar" style="margin: 14px 0">
          <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap">
            <div class="seg-tabs" style="padding: 2px">
              <button class="seg-tab" :class="{ active: dictStatus === 'all' }" style="padding: 4px 9px; font-size: 11.5px" @click="dictStatus = 'all'">{{ t("dictFilterAll") }}</button>
              <button class="seg-tab" :class="{ active: dictStatus === 'missing' }" style="padding: 4px 9px; font-size: 11.5px" @click="dictStatus = 'missing'">{{ t("dictFilterMissing") }}</button>
              <button class="seg-tab" :class="{ active: dictStatus === 'issues' }" style="padding: 4px 9px; font-size: 11.5px" @click="dictStatus = 'issues'">{{ t("dictFilterIssues") }}</button>
              <button class="seg-tab" :class="{ active: dictStatus === 'confirmed' }" style="padding: 4px 9px; font-size: 11.5px" @click="dictStatus = 'confirmed'">{{ t("dictFilterConfirmed") }}</button>
            </div>
            <input v-model="dictQuery" class="input" style="width: 240px" type="text" :placeholder="t('dictSearch')" />
          </div>
          <span class="mono tabular" style="font-size: 12px; color: var(--ink-3)">{{ dictMatched }} / {{ dictTotal }}</span>
        </div>

        <div class="table-wrap" style="height: calc(100vh - 420px); min-height: 320px; overflow: auto" ref="viewport">
          <table class="precision-table">
            <thead>
              <tr>
                <th>{{ t("colTable") }}</th>
                <th>{{ t("colName") }}</th>
                <th>{{ t("colType") }}</th>
                <th>{{ t("colSourceComment") }}</th>
                <th>{{ t("colMeaning") }}</th>
                <th>{{ t("colStatus") }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="entry in dictRows" :key="`${entry.table}.${entry.name}`">
                <td class="mono" style="font-size: 12px; color: var(--ink-2)">{{ entry.table }}</td>
                <td class="mono" style="font-weight: 600">
                  {{ entry.name }}
                  <span v-if="entry.primary_key" class="key-tag pk">PK</span>
                  <span v-else-if="entry.unique" class="key-tag">UK</span>
                </td>
                <td class="mono" style="font-size: 12px; color: var(--ink-2)">{{ entry.data_type }}</td>
                <td style="font-size: 12px; color: var(--ink-3)">{{ entry.source_comment ?? "—" }}</td>
                <td style="font-size: 12.5px">{{ meaningLabel(entry) }}</td>
                <td>
                  <span class="status-mark" :class="statusClass(entry.status)">
                    <Icon v-if="entry.status === 'confirmed'" name="check" :size="11" />
                    <span>{{ statusLabel(entry.status) }}</span>
                  </span>
                </td>
              </tr>
            </tbody>
          </table>
          <div v-if="dictBusy" class="section-note" style="padding: 10px">{{ t("loading") }}</div>
        </div>
        <div v-if="dictPages > 1" class="pager-row">
          <button class="btn btn-sm" :disabled="dictPage === 0" @click="loadDict(dictPage - 1)">{{ t("pagePrev") }}</button>
          <span class="mono tabular section-note">{{ t("pageOf", dictPage + 1, dictPages, dictRows.length) }}</span>
          <button class="btn btn-sm" :disabled="dictPage + 1 >= dictPages" @click="loadDict(dictPage + 1)">{{ t("pageNext") }}</button>
        </div>
      </template>

      <template v-else>
        <div class="export-split" style="grid-template-columns: 290px 1fr; margin-top: 16px">
          <div class="export-sidebar">
            <div style="font-size: 12px; font-weight: 600; margin: 2px 0 4px">{{ t("exportHuman") }}</div>
            <button
              v-for="file in humanArtifacts"
              :key="file.key"
              class="export-file-btn"
              :class="{ active: selectedArtifact?.key === file.key }"
              @click="artifactKey = file.key"
            >
              <span style="display: flex; align-items: center; justify-content: space-between; gap: 8px">
                <span>{{ artifactLabel(file.key) }}</span>
                <span class="mono tabular" style="font-size: 10.5px; color: var(--ink-3)">
                  {{ file.exists ? `${(file.bytes / 1024).toFixed(1)} KB` : t("exportMissing") }}
                </span>
              </span>
            </button>
            <div style="font-size: 12px; font-weight: 600; margin: 12px 0 4px">{{ t("exportAi") }}</div>
            <button
              v-for="file in aiArtifacts"
              :key="file.key"
              class="export-file-btn"
              :class="{ active: selectedArtifact?.key === file.key }"
              @click="artifactKey = file.key"
            >
              <span style="display: flex; align-items: center; justify-content: space-between; gap: 8px">
                <span>{{ artifactLabel(file.key) }}</span>
                <span class="mono tabular" style="font-size: 10.5px; color: var(--ink-3)">
                  {{ file.exists ? `${(file.bytes / 1024).toFixed(1)} KB` : t("exportMissing") }}
                </span>
              </span>
            </button>
          </div>
          <div class="code-well" style="display: flex; flex-direction: column">
            <div class="code-well-head">
              <span class="mono" style="font-weight: 600">{{ selectedArtifact?.relative ?? t("exportSelect") }}</span>
              <div style="display: flex; gap: 6px">
                <button class="btn btn-sm" :disabled="!selectedArtifact" @click="openArtifactDir()">{{ t("exportOpenDir") }}</button>
                <button class="btn btn-sm btn-teal" :disabled="artifactBusy" @click="exportAll()">{{ t("exportAll") }}</button>
              </div>
            </div>
            <VimViewer
              :text="selectedArtifact?.preview"
              :filename="selectedArtifact?.relative"
              :placeholder="t('exportEmpty')"
              max-height="460px"
              style="flex: 1"
            />
          </div>
        </div>
        <p class="mono section-note" style="margin-top: 10px">{{ artifactDir }}</p>
      </template>
    </template>
  </div>
</template>
