<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Icon from "./Icon.vue";
import ErrorBanner from "./ErrorBanner.vue";
import VimViewer from "./VimViewer.vue";
import SegmentedTabs, { type SegmentedTabItem } from "./SegmentedTabs.vue";
import { useModal } from "./useModal";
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
  governanceAudit,
  governancePruneStale,
  type ArtifactInfo,
  type CatalogColumn,
  type GovernanceAuditReport,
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
  unconfirmed_pii: "gateCheckUnconfirmedPii",
  unowned_sensitive_tables: "gateCheckUnownedSensitive",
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

const gateChecks = computed(() => gateReport.value?.checks ?? []);
const failedChecks = computed(() => gateChecks.value.filter((check) => !check.passed));

function gateCheckName(check: { id: string }): string {
  return t(GATE_LABELS[check.id] ?? check.id);
}

function gateCheckLabel(check: { id: string; actual: string; required: string }): string {
  return t("gateCheckLine", gateCheckName(check), check.actual, check.required);
}

function gateCheckValue(check: { id: string; passed: boolean; actual: string; required: string }): string {
  if (check.passed) return check.actual;
  const name = gateCheckName(check);
  const line = gateCheckLabel(check);
  return line.startsWith(name) ? line.slice(name.length).trim() : check.actual;
}

const tab = ref<string>("overview");
const tabItems = computed<SegmentedTabItem[]>(() => [
  { value: "overview", label: t("tabOverview") },
  { value: "dictionary", label: t("tabDictionary") },
  { value: "exports", label: t("tabExports") },
]);

const acceptingDrafts = ref(false);
const draftingProject = ref(false);
const draftConfirmOpen = ref(false);
const draftConfirmEl = ref<HTMLElement | null>(null);

const draftModal = useModal({
  open: draftConfirmOpen,
  container: draftConfirmEl,
  busy: acceptingDrafts,
  onClose: () => {
    draftConfirmOpen.value = false;
  },
});

const draftsPending = computed(() => overview.value?.counts?.drafts_pending ?? 0);

function openDraftConfirm(): void {
  if (draftsPending.value <= 0) return;
  draftConfirmOpen.value = true;
}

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
    draftConfirmOpen.value = false;
    await loadOverview();
    toast(t("aiDraftAcceptedAll", result.accepted));
  } catch (reason) {
    toast(String(reason));
  } finally {
    acceptingDrafts.value = false;
  }
}

const prefixFilter = ref("all");
const healthFilter = ref<"all" | "pinned" | "missing" | "issues" | "masking" | "unowned">("all");
const tableQuery = ref("");

const PINNED_STORAGE_KEY = "dbcanon.v3.pinnedTables";

function readPinnedMap(): Record<string, string[]> {
  try {
    const raw = localStorage.getItem(PINNED_STORAGE_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === "object" ? (parsed as Record<string, string[]>) : {};
  } catch {
    return {};
  }
}

const pinnedMap = ref<Record<string, string[]>>(readPinnedMap());
const pinnedScopeKey = computed(() => activeConnection.value?.id || "default");
const pinnedSet = computed(() => new Set(pinnedMap.value[pinnedScopeKey.value] ?? []));
const pinnedCount = computed(() => tables.value.filter((table) => pinnedSet.value.has(table.name)).length);

function isPinned(name: string): boolean {
  return pinnedSet.value.has(name);
}

function togglePin(name: string): void {
  const scope = pinnedScopeKey.value;
  const list = pinnedMap.value[scope] ?? [];
  const next = list.includes(name) ? list.filter((item) => item !== name) : [name, ...list];
  pinnedMap.value = { ...pinnedMap.value, [scope]: next };
  try {
    localStorage.setItem(PINNED_STORAGE_KEY, JSON.stringify(pinnedMap.value));
  } catch {
    undefined;
  }
  window.dispatchEvent(new CustomEvent("dbcanon:pinned-changed", { detail: { scope } }));
}
const expanded = ref<Record<string, boolean>>({});
const dictRows = ref<CatalogColumn[]>([]);
const dictTotal = ref(0);
const dictMatched = ref(0);
const dictPage = ref(0);
const dictQuery = ref("");
const dictStatus = ref("all");
const dictBusy = ref(false);
const dictError = ref("");
let dictSeq = 0;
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

const objectTotal = computed(() => (counts.value?.tables ?? 0) + (counts.value?.views ?? 0));

const coveragePct = computed(() => counts.value?.coverage_pct ?? 0);
const rawCommentFields = computed(() => counts.value?.raw_comment_fields ?? null);
const rawCommentPct = computed(() => counts.value?.raw_comment_coverage_pct ?? null);
const coverageDeltaPct = computed(() => {
  if (rawCommentPct.value === null) return 0;
  return Math.round((coveragePct.value - rawCommentPct.value) * 10) / 10;
});

const statusDist = computed(() => {
  let confirmed = 0;
  let commented = 0;
  let missing = 0;
  for (const table of tables.value) {
    const total = table.column_count;
    const ok = Math.max(0, Math.min(table.confirmed_count, total));
    const gap = Math.max(0, Math.min(table.missing_count, total - ok));
    confirmed += ok;
    missing += gap;
    commented += total - ok - gap;
  }
  return { confirmed, commented, missing, total: confirmed + commented + missing };
});

function distShare(value: number): number {
  const total = statusDist.value.total;
  if (!total) return 0;
  return Math.round((value / total) * 1000) / 10;
}

function jumpDictionary(statusFilter: string): void {
  dictStatus.value = statusFilter;
  tab.value = "dictionary";
}

const pendingGroups = computed(() => workload.value?.decide ?? 0);

const ownerFilter = ref("all");
const coverageTier = ref<"all" | "low" | "mid" | "high">("all");
const prSummaryCopied = ref(false);

const tierCounts = computed(() => {
  let low = 0;
  let mid = 0;
  let high = 0;
  for (const table of tables.value) {
    const pct = tableCoverage(table);
    if (pct < 50) low += 1;
    else if (pct < 90) mid += 1;
    else high += 1;
  }
  return { low, mid, high };
});

function csvEscape(value: string): string {
  return `"${value.replace(/"/g, '""')}"`;
}

function exportInventoryCsv(): void {
  const list = filteredTables.value;
  const header = [
    "name",
    "schema",
    "kind",
    "column_count",
    "missing_count",
    "coverage_pct",
    "issue_count",
    "security_level",
    "owner",
    "domain",
    "comment",
  ];
  const lines = [header.join(",")];
  for (const tbl of list) {
    lines.push(
      [
        tbl.name,
        tbl.schema,
        tbl.kind,
        String(tbl.column_count),
        String(tbl.missing_count),
        tableCoverage(tbl).toFixed(1),
        String(tbl.issue_count),
        tbl.security_level ?? "",
        tbl.owner ?? "",
        tbl.domain ?? "",
        tbl.comment ?? "",
      ]
        .map(csvEscape)
        .join(","),
    );
  }
  const stamp = new Date().toISOString().slice(0, 10);
  const blob = new Blob([`\ufeff${lines.join("\n")}`], { type: "text/csv;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = `dbcanon-table-inventory-${stamp}.csv`;
  link.click();
  URL.revokeObjectURL(url);
  toast(t("ovExportCsvDone", list.length));
}

const prefixes = computed(() => {
  const set = new Set<string>();
  for (const table of tables.value) if (table.prefix) set.add(table.prefix);
  return [...set].sort();
});

const owners = computed(() => {
  const set = new Set<string>();
  for (const table of tables.value) {
    if (table.owner && table.owner.trim()) set.add(table.owner.trim());
  }
  return [...set].sort((a, b) => a.localeCompare(b));
});

async function copyPrSummary(): Promise<void> {
  const c = counts.value;
  const stamp = new Date().toISOString().slice(0, 10);
  const lines = [
    `## dbcanon Governance Snapshot (${stamp})`,
    `- Objects: ${objectTotal.value} (${c?.tables ?? 0} tables, ${c?.views ?? 0} views)`,
    `- Effective meaning coverage: ${coveragePct.value.toFixed(1)}% (${c?.covered_fields ?? 0} / ${c?.fields ?? 0})`,
  ];
  if (rawCommentPct.value !== null && rawCommentFields.value !== null) {
    lines.push(`- Source DB comment coverage: ${rawCommentPct.value.toFixed(1)}% (${rawCommentFields.value})`);
    if (coverageDeltaPct.value > 0) {
      lines.push(`- Drafts/manual delta: +${coverageDeltaPct.value.toFixed(1)}%`);
    }
  }
  lines.push(`- Pending issues: ${c?.issues ?? 0}`);
  lines.push(`- Missing docs tables: ${healthCounts.value.missing}`);
  lines.push(`- Masking tables: ${healthCounts.value.masking}`);
  lines.push(`- Unowned tables: ${healthCounts.value.unowned}`);
  const payload = lines.join("\n");
  try {
    await navigator.clipboard.writeText(payload);
    prSummaryCopied.value = true;
    window.setTimeout(() => { prSummaryCopied.value = false; }, 1800);
  } catch {
    const el = document.createElement("textarea");
    el.value = payload;
    el.setAttribute("readonly", "");
    el.style.position = "fixed";
    el.style.opacity = "0";
    document.body.appendChild(el);
    el.select();
    const ok = document.execCommand("copy");
    document.body.removeChild(el);
    prSummaryCopied.value = ok;
    if (ok) window.setTimeout(() => { prSummaryCopied.value = false; }, 1800);
  }
}

const healthCounts = computed(() => {
  let missing = 0;
  let issues = 0;
  let masking = 0;
  let unowned = 0;
  for (const table of tables.value) {
    if (table.missing_count > 0) missing += 1;
    if (table.issue_count > 0) issues += 1;
    if ((table.pii_suspected_count ?? 0) > 0 || (table.pii_confirmed_count ?? 0) > 0) masking += 1;
    if (!table.owner) unowned += 1;
  }
  return { missing, issues, masking, unowned };
});

const filteredTables = computed(() => {
  const needle = tableQuery.value.trim().toLowerCase();
  const pinned = pinnedSet.value;
  const matched = tables.value.filter((table) => {
    if (prefixFilter.value !== "all" && table.prefix !== prefixFilter.value) return false;
    if (healthFilter.value === "pinned" && !pinned.has(table.name)) return false;
    if (healthFilter.value === "missing" && table.missing_count === 0) return false;
    if (healthFilter.value === "issues" && table.issue_count === 0) return false;
    if (
      healthFilter.value === "masking" &&
      (table.pii_suspected_count ?? 0) === 0 &&
      (table.pii_confirmed_count ?? 0) === 0
    ) {
      return false;
    }
    if (healthFilter.value === "unowned" && Boolean(table.owner)) return false;
    if (ownerFilter.value === "unowned" && Boolean(table.owner)) return false;
    if (ownerFilter.value !== "all" && ownerFilter.value !== "unowned" && (table.owner ?? "").trim() !== ownerFilter.value) return false;
    if (coverageTier.value !== "all") {
      const pct = tableCoverage(table);
      if (coverageTier.value === "low" && pct >= 50) return false;
      if (coverageTier.value === "mid" && (pct < 50 || pct >= 90)) return false;
      if (coverageTier.value === "high" && pct < 90) return false;
    }
    if (!needle) return true;
    return `${table.name} ${table.schema} ${table.comment ?? ""}`.toLowerCase().includes(needle);
  });
  return [...matched].sort((left, right) => {
    const lp = pinned.has(left.name) ? 0 : 1;
    const rp = pinned.has(right.name) ? 0 : 1;
    return lp - rp;
  });
});

watch([tableQuery, prefixFilter, healthFilter, ownerFilter, coverageTier], () => {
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
    return {
      key: "workIssues",
      hint: "workIssuesHint",
      value: String(issues),
      action: () => go("issues"),
    };
  }
  if (drafts > 0) {
    return {
      key: "workDrafts",
      hint: "workDraftsHint",
      value: String(drafts),
      action: () => openDraftConfirm(),
    };
  }
  if (coverage < 100) {
    return {
      key: "workSemantic",
      hint: "workSemanticHint",
      value: "",
      action: () => go("semantic"),
    };
  }
  return {
    key: "workExport",
    hint: "workExportHint",
    value: "",
    action: () => {
      state.exportOpen = true;
    },
  };
});

const dictPages = computed(() => Math.max(1, Math.ceil(dictMatched.value / PAGE)));

const folderOf = (file: ArtifactInfo): string => {
  const zh = state.lang === "zh";
  if (file.group === "knowledge") return zh ? "知识库/" : "knowledge/";
  return zh ? "报告/" : "report/";
};

type OverviewExportBucket = "prompt_core" | "ide_integration" | "machine_reference" | "human_report";
const OVERVIEW_EXPORT_BUCKETS: { id: OverviewExportBucket; titleKey: string; badgeKey: string }[] = [
  { id: "prompt_core", titleKey: "exportGroupPromptTitle", badgeKey: "exportBadgePrompt" },
  { id: "ide_integration", titleKey: "exportGroupIdeTitle", badgeKey: "exportBadgeIde" },
  { id: "machine_reference", titleKey: "exportGroupRefTitle", badgeKey: "exportBadgeRef" },
  { id: "human_report", titleKey: "exportGroupHumanTitle", badgeKey: "exportBadgeHuman" },
];

function bucketOfArtifact(file: ArtifactInfo): OverviewExportBucket {
  if (["llms", "ddl", "joins", "recipes", "traps"].includes(file.key)) return "prompt_core";
  if (["claude", "cursor", "agents", "mcp"].includes(file.key)) return "ide_integration";
  if (["manifest", "schema", "concepts"].includes(file.key)) return "machine_reference";
  return "human_report";
}

const groupedArtifacts = computed(() =>
  OVERVIEW_EXPORT_BUCKETS.map((bucket) => ({
    ...bucket,
    items: artifacts.value.filter((file) => bucketOfArtifact(file) === bucket.id),
  })).filter((bucket) => bucket.items.length > 0),
);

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
  const root = projectRoot.value;
  if (!root) return;
  const seq = (dictSeq += 1);
  dictBusy.value = true;
  dictError.value = "";
  try {
    const result = await fieldPage({
      project_root: root,
      q: dictQuery.value.trim(),
      status: dictStatus.value === "all" ? null : dictStatus.value,
      offset: page * PAGE,
      limit: PAGE,
    });
    if (seq !== dictSeq) return;
    dictPage.value = page;
    dictRows.value = result.rows;
    dictTotal.value = result.total;
    dictMatched.value = result.matched;
  } catch (reason) {
    if (seq === dictSeq) dictError.value = String(reason);
  } finally {
    if (seq === dictSeq) dictBusy.value = false;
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

watch(projectRoot, () => {
  dictSeq += 1;
  dictRows.value = [];
  dictTotal.value = 0;
  dictMatched.value = 0;
  dictPage.value = 0;
  dictError.value = "";
  dictBusy.value = false;
  artifacts.value = [];
  artifactDir.value = "";
  artifactKey.value = "";
  if (tab.value === "dictionary") void loadDict(0);
  if (tab.value === "exports") void loadArtifacts();
});

watch(tab, (value) => {
  if (value === "dictionary") void loadDict(0);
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


const postureAudit = ref<GovernanceAuditReport | null>(null);
const posturePruning = ref(false);

watch(
  () => state.piiTriageOpen,
  (open) => {
    if (!open && projectRoot.value && overview.value?.ready) void loadPostureAudit();
  },
);

const staleCount = computed(
  () => (postureAudit.value?.stale_tables.length ?? 0) + (postureAudit.value?.stale_columns.length ?? 0),
);

async function loadPostureAudit(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    postureAudit.value = null;
    return;
  }
  try {
    postureAudit.value = await governanceAudit(root);
  } catch {
    postureAudit.value = null;
  }
}

async function pruneStaleRules(): Promise<void> {
  const root = projectRoot.value;
  if (!root || posturePruning.value) return;
  posturePruning.value = true;
  try {
    const res = await governancePruneStale(root);
    const total = res.removed_tables.length + res.removed_columns.length;
    toast(t("ovGovPrunedToast", total));
    await loadPostureAudit();
  } catch (reason) {
    toast(String(reason));
  } finally {
    posturePruning.value = false;
  }
}

watch(
  [projectRoot, () => overview.value?.ready, () => state.surface],
  ([root, ready, page]) => {
    if (root && ready && page === "overview") void loadPostureAudit();
    else if (!root || !ready) postureAudit.value = null;
  },
  { immediate: true },
);

function tableCoverage(table: { column_count: number; missing_count: number }): number {
  if (!table.column_count) return 0;
  return Math.round(((table.column_count - table.missing_count) / table.column_count) * 1000) / 10;
}
</script>

<template>
  <div class="canvas-container fluid-wide ov-page">
    <div class="page-title-row">
      <div class="page-title-main">
        <h1 class="page-h1">{{ t("dossierTitle") }}</h1>
        <p class="page-subtitle">{{ t("dossierDesc") }}</p>
      </div>
    </div>

    <div v-if="!activeConnection" class="setup-grid overview-page-gap">
      <div class="well overview-well-pad">
        <h2 class="section-title">{{ t("emptyTitle") }}</h2>
        <p class="section-note">{{ t("emptyHint") }}</p>
        <div class="overview-row-actions">
          <button class="dc-btn dc-btn--primary" @click="state.connEditId = ''; state.connOpen = true">{{ t("emptyConnect") }}</button>
          <button class="dc-btn" @click="runDemo()">{{ t("emptyDemo") }}</button>
        </div>
        <div class="onboarding-steps">
          <div><span class="onboarding-step">1</span><span>{{ t("onboardingStep1") }}</span></div>
          <div><span class="onboarding-step">2</span><span>{{ t("onboardingStep2") }}</span></div>
          <div><span class="onboarding-step">3</span><span>{{ t("onboardingStep3") }}</span></div>
        </div>
      </div>
    </div>

    <div v-else-if="overviewLoading" class="section-note overview-loading">{{ t("loading") }}</div>

    <div v-else-if="overview && !overview.ready" class="well overview-well-pad overview-page-gap">
      <h2 class="section-title">{{ t("emptyTitle") }}</h2>
      <p class="section-note">{{ overview.message }}</p>
      <div class="overview-row-actions">
        <button class="dc-btn dc-btn--primary" @click="state.exportOpen = true">{{ t("export") }}</button>
      </div>
    </div>

    <template v-if="overview && overview.ready">
      <section v-if="gateReport" class="gate-strip" :class="gateReport.passed ? 'passed' : 'failed'">
        <div class="gate-lead">
          <span class="gate-dot"></span>
          <strong class="gate-title">{{ gateReport.passed ? t("gatePassed") : t("gateFailed") }}</strong>
          <span v-if="!gateReport.passed" class="gate-ratio tabular">{{ failedChecks.length }} / {{ gateChecks.length }}</span>
          <span class="gate-hint">{{ t("gateHint") }}</span>
        </div>
        <ul class="gate-checks">
          <li
            v-for="check in gateChecks"
            :key="check.id"
            class="gate-check"
            :class="check.passed ? 'is-pass' : 'is-fail'"
            :role="!check.passed ? 'button' : undefined"
            :tabindex="!check.passed ? 0 : undefined"
            @click="!check.passed && go('issues')"
            @keydown.enter.prevent="!check.passed && go('issues')"
          >
            <span class="gate-check-label">{{ gateCheckName(check) }}</span> <span class="gate-check-value tabular">{{ gateCheckValue(check) }}</span>
          </li>
        </ul>
      </section>

      <section class="overview-summary">
        <div class="ov-cockpit">
          <div class="ov-maturity-card">
            <div class="ov-maturity-head">
              <div>
                <span class="ov-label">{{ t("ovMaturityTitle") }}</span>
                <div class="ov-maturity-score-row">
                  <span class="ov-big tabular">{{ coveragePct.toFixed(1) }}<span class="ov-pct">%</span></span>
                  <span class="ov-lead-note tabular">{{ counts?.covered_fields ?? 0 }} / {{ counts?.fields ?? 0 }} {{ t("ledgerFields") }}</span>
                </div>
                <div v-if="rawCommentPct !== null && rawCommentFields !== null" class="ov-maturity-explain tabular">
                  <span>{{ t("ovMaturityRawNote", rawCommentPct, rawCommentFields) }}</span>
                  <span v-if="coverageDeltaPct > 0" class="ov-maturity-delta">{{ t("ovMaturityDelta", coverageDeltaPct) }}</span>
                </div>
              </div>
              <span v-if="statusDist.total > 0" class="ov-maturity-hint">{{ t("ovMaturityClickHint") }}</span>
            </div>

            <div v-if="statusDist.total > 0" class="ov-maturity-bar" role="img" :aria-label="t('ovMaturityTitle')">
              <span class="ov-dist-seg is-confirmed" :style="{ width: `${distShare(statusDist.confirmed)}%` }"></span>
              <span class="ov-dist-seg is-commented" :style="{ width: `${distShare(statusDist.commented)}%` }"></span>
              <span class="ov-dist-seg is-missing" :style="{ width: `${distShare(statusDist.missing)}%` }"></span>
            </div>

            <div v-if="statusDist.total > 0" class="ov-maturity-pills">
              <button type="button" class="ov-maturity-pill" @click="jumpDictionary('confirmed')">
                <span class="ov-dot is-confirmed"></span>
                <span class="ov-mp-label">{{ t("ovMaturityConfirmed") }}</span>
                <strong class="ov-mp-val tabular">{{ statusDist.confirmed }}</strong>
                <span class="ov-mp-pct tabular">{{ distShare(statusDist.confirmed).toFixed(1) }}%</span>
              </button>
              <button type="button" class="ov-maturity-pill" :title="t('ovMaturityPrefillTitle')" @click="jumpDictionary('all')">
                <span class="ov-dot is-commented"></span>
                <span class="ov-mp-label">{{ t("ovMaturityPrefill") }}</span>
                <strong class="ov-mp-val tabular">{{ statusDist.commented }}</strong>
                <span class="ov-mp-pct tabular">{{ distShare(statusDist.commented).toFixed(1) }}%</span>
              </button>
              <button type="button" class="ov-maturity-pill" @click="jumpDictionary('missing')">
                <span class="ov-dot is-missing"></span>
                <span class="ov-mp-label">{{ t("ovMaturityMissing") }}</span>
                <strong class="ov-mp-val tabular">{{ statusDist.missing }}</strong>
                <span class="ov-mp-pct tabular">{{ distShare(statusDist.missing).toFixed(1) }}%</span>
              </button>
            </div>
          </div>

          <div class="ov-kpi-stack">
            <div class="ov-kpi-tile">
              <span class="ov-label">{{ t("kpiObjects") }}</span>
              <span class="ov-value tabular">{{ objectTotal }}</span>
              <span class="ov-note">{{ t("kpiTables", counts?.tables ?? 0) }} · {{ t("kpiViews", counts?.views ?? 0) }}</span>
            </div>

            <button type="button" class="ov-kpi-tile ov-kpi-tile--interactive" @click="go('issues')">
              <div class="ov-kpi-tile-head">
                <span class="ov-label">{{ t("overviewLedgerPending") }}</span>
                <Icon name="chevronRight" :size="12" />
              </div>
              <span class="ov-value is-pending tabular">{{ counts?.issues ?? 0 }}</span>
              <span class="ov-note">{{ t("overviewLedgerPendingValue", pendingGroups, counts?.issues ?? 0) }}</span>
            </button>

            <div class="ov-kpi-tile ov-kpi-tile--trend">
              <div class="ov-kpi-tile-head">
                <span class="ov-label">{{ t("ovTrendTitle") }}</span>
                <span
                  v-if="ledgerDelta !== null"
                  class="ov-delta"
                  :class="ledgerDelta >= 0 ? 'is-up' : 'is-down'"
                >{{ t("ledgerDelta", ledgerDelta >= 0 ? `+${ledgerDelta}` : `${ledgerDelta}`) }}</span>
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
              <div class="ov-trend-foot">
                <span class="ov-note">{{ ledgerLatest ? t("ledgerPoints", ledger.length) : t("ovNoTrend") }}</span>
                <button v-if="ledgerLatest" class="dc-btn dc-btn--sm dc-btn--ghost ov-progress-btn" @click="go('patrol')">
                  {{ t("ledgerGoPatrol") }}
                </button>
              </div>
            </div>
          </div>
        </div>

        <div class="next-action-bar">
          <div class="next-action-main">
            <span class="next-action-title">{{ t("overviewNextAction") }}</span>
            <span id="overview-next-hint" class="next-action-note">{{ t(nextTask.hint) }}</span>
            <span v-if="workload" class="ov-note" :title="t('workloadHint')">
              {{ t("workloadLine", workload.decide + workload.prefill, workload.none) }}
            </span>
          </div>
          <div class="next-action-actions">
            <button
              class="dc-btn dc-btn--primary"
              aria-describedby="overview-next-hint"
              @click="nextTask.action()"
            >
              {{ t(nextTask.key, nextTask.value) }}
            </button>
            <button
              v-if="draftsPending > 0"
              class="dc-btn dc-btn--sm"
              :disabled="acceptingDrafts"
              @click="openDraftConfirm()"
            >
              {{ t("aiDraftAcceptAll", draftsPending) }}
            </button>
            <button
              class="dc-btn dc-btn--sm dc-btn--ghost"
              :disabled="draftingProject"
              :title="t('aiDraftProjectHint')"
              @click="draftForProject()"
            >
              {{ draftingProject ? t("aiDrafting") : t("aiDraftProjectButton") }}
            </button>
          </div>
        </div>
      </section>

      <section v-if="postureAudit" class="ov-posture-card">
        <div class="ov-posture-head">
          <div>
            <span class="ov-label">{{ t("ovGovTitle") }}</span>
            <p class="section-note">{{ t("ovGovSubtitle") }}</p>
          </div>
          <div class="ov-posture-pii-stats tabular">
            <span class="ov-pii-stat is-confirmed">{{ t("ovGovPiiConfirmed") }} <strong>{{ postureAudit.confirmed_pii_columns }}</strong></span>
            <span class="ov-pii-stat is-suspected">{{ t("ovGovPiiSuspected") }} <strong>{{ postureAudit.suspected_pii_columns }}</strong></span>
            <span class="ov-pii-stat is-dismissed">{{ t("ovGovPiiDismissed") }} <strong>{{ postureAudit.dismissed_pii_columns }}</strong></span>
            <button
              type="button"
              class="dc-btn dc-btn--xs dc-btn--primary"
              @click="state.piiTriageOpen = true"
            >
              {{ t("piiDrawerOpenBtn") }}
            </button>
          </div>
        </div>

        <div class="ov-posture-levels tabular">
          <span class="ov-sec-pill is-l1">L1 <strong>{{ postureAudit.security_levels.l1 }}</strong></span>
          <span class="ov-sec-pill is-l2">L2 <strong>{{ postureAudit.security_levels.l2 }}</strong></span>
          <span class="ov-sec-pill is-l3">L3 <strong>{{ postureAudit.security_levels.l3 }}</strong></span>
          <span class="ov-sec-pill is-l4">L4 <strong>{{ postureAudit.security_levels.l4 }}</strong></span>
          <span class="ov-sec-pill is-none">{{ t("ovGovUnclassified") }} <strong>{{ postureAudit.security_levels.unclassified }}</strong></span>
        </div>

        <div v-if="postureAudit.unconfirmed_pii.length > 0" class="ov-posture-queue">
          <span class="ov-posture-queue-label">{{ t("ovGovSuspectedTitle") }}</span>
          <div class="ov-posture-chips">
            <button
              v-for="item in postureAudit.unconfirmed_pii.slice(0, 6)"
              :key="item.table + '.' + item.column"
              type="button"
              class="ov-posture-chip is-pii"
              @click="openTable(item.table)"
            >
              <span class="mono">{{ item.table }}.{{ item.column }}</span>
            </button>
          </div>
        </div>

        <div v-if="postureAudit.unowned_sensitive_tables.length > 0" class="ov-posture-queue">
          <span class="ov-posture-queue-label">{{ t("ovGovUnownedTitle") }}</span>
          <div class="ov-posture-chips">
            <button
              v-for="tbl in postureAudit.unowned_sensitive_tables.slice(0, 6)"
              :key="tbl"
              type="button"
              class="ov-posture-chip is-owner"
              @click="openTable(tbl)"
            >
              <span class="mono">{{ tbl }}</span>
            </button>
          </div>
        </div>

        <div v-if="staleCount > 0" class="ov-posture-drift">
          <span>{{ t("ovGovDriftAlert", staleCount) }}</span>
          <button
            type="button"
            class="btn btn-sm"
            :disabled="posturePruning"
            @click="pruneStaleRules()"
          >
            {{ t("ovGovPruneAction") }}
          </button>
        </div>
        <div v-else class="ov-posture-clean">{{ t("ovGovClean") }}</div>
      </section>

      <SegmentedTabs v-model="tab" :items="tabItems" :aria-label="t('dossierTitle')" />

      <template v-if="tab === 'overview'">
        <div class="ov-workspace-grid">
        <section class="dc-card ov-issues-card">
          <div class="dc-card__head">
            <span class="dc-card__title">{{ t("issueSection") }}</span>
            <span class="dc-card__hint tabular">{{ issueGroups.length }}</span>
            <div class="dc-card__actions">
              <button class="dc-btn dc-btn--sm dc-btn--ghost" @click="go('issues')">{{ t("navIssues") }}</button>
            </div>
          </div>
          <div class="dc-card__body dc-card__body--flush">
            <div v-if="issueGroups.length" class="ov-issue-list">
              <button
                v-for="table in issueGroups"
                :key="table.name"
                type="button"
                class="issue-list-row"
                @click="openTable(table.name)"
              >
                <div class="issue-list-main">
                  <div class="issue-list-title">
                    <span class="issue-count tabular">{{ t("overviewIssueUnit", table.issue_count) }}</span>
                    <strong class="mono">{{ table.name }}</strong>
                    <span class="kind-text">{{ table.kind }}</span>
                  </div>
                  <div class="issue-list-note">{{ table.comment ?? t("tableMissing") }}</div>
                </div>
                <span class="issue-list-chevron" aria-hidden="true">
                  <Icon name="chevronRight" :size="13" />
                </span>
              </button>
            </div>
            <div v-else class="dc-empty">
              <span class="dc-empty__title">{{ t("issueEmpty") }}</span>
            </div>
          </div>
        </section>

        <section class="dc-card ov-objects-card">
          <div class="dc-card__head">
            <span class="dc-card__title">{{ t("objectSection") }}</span>
            <span class="dc-card__hint tabular">{{ filteredTables.length }} / {{ tables.length }}</span>
            <div class="dc-card__actions">
              <div class="dc-search ov-table-search">
                <span class="dc-search__icon"><Icon name="search" :size="12" /></span>
                <input v-model="tableQuery" class="dc-input dc-input--sm" type="text" :placeholder="t('searchTables')" />
              </div>
            </div>
          </div>
          <div class="dc-card__body dc-card__body--flush">
            <div class="filter-row ov-health-row">
              <button class="filter-pill" :class="{ active: healthFilter === 'all' }" @click="healthFilter = 'all'">
                {{ t("ovFilterAllStatus") }}
              </button>
              <button class="filter-pill" :class="{ active: healthFilter === 'pinned' }" @click="healthFilter = 'pinned'">
                {{ t("ovFilterPinned") }} <span class="tabular">{{ pinnedCount }}</span>
              </button>
              <button class="filter-pill" :class="{ active: healthFilter === 'missing' }" @click="healthFilter = 'missing'">
                {{ t("ovFilterMissing") }} <span class="tabular">{{ healthCounts.missing }}</span>
              </button>
              <button class="filter-pill" :class="{ active: healthFilter === 'issues' }" @click="healthFilter = 'issues'">
                {{ t("ovFilterIssues") }} <span class="tabular">{{ healthCounts.issues }}</span>
              </button>
              <button class="filter-pill" :class="{ active: healthFilter === 'masking' }" @click="healthFilter = 'masking'">
                {{ t("ovFilterMasking") }} <span class="tabular">{{ healthCounts.masking }}</span>
              </button>
              <button class="filter-pill" :class="{ active: healthFilter === 'unowned' }" @click="healthFilter = 'unowned'">
                {{ t("ovFilterUnowned") }} <span class="tabular">{{ healthCounts.unowned }}</span>
              </button>
              <select v-model="ownerFilter" class="dc-select dc-select--sm ov-owner-select" :aria-label="t('ovOwnerLabel')">
                <option value="all">{{ t("ovOwnerFilterAll") }}</option>
                <option value="unowned">{{ t("ovOwnerFilterUnowned") }}</option>
                <option v-for="owner in owners" :key="owner" :value="owner">{{ owner }}</option>
              </select>
              <button
                type="button"
                class="filter-pill ov-tier-low"
                :class="{ active: coverageTier === 'low' }"
                @click="coverageTier = coverageTier === 'low' ? 'all' : 'low'"
              >
                {{ t("ovTierLow") }} <span class="tabular">{{ tierCounts.low }}</span>
              </button>
              <button
                type="button"
                class="filter-pill ov-tier-mid"
                :class="{ active: coverageTier === 'mid' }"
                @click="coverageTier = coverageTier === 'mid' ? 'all' : 'mid'"
              >
                {{ t("ovTierMid") }} <span class="tabular">{{ tierCounts.mid }}</span>
              </button>
              <button
                type="button"
                class="filter-pill ov-tier-high"
                :class="{ active: coverageTier === 'high' }"
                @click="coverageTier = coverageTier === 'high' ? 'all' : 'high'"
              >
                {{ t("ovTierHigh") }} <span class="tabular">{{ tierCounts.high }}</span>
              </button>
              <button
                v-if="healthFilter !== 'all' || ownerFilter !== 'all' || prefixFilter !== 'all' || coverageTier !== 'all' || tableQuery.trim()"
                type="button"
                class="filter-pill"
                @click="healthFilter = 'all'; ownerFilter = 'all'; prefixFilter = 'all'; coverageTier = 'all'; tableQuery = ''"
              >
                {{ t("ovResetFilters") }}
              </button>
              <button type="button" class="filter-pill" @click="copyPrSummary">
                {{ prSummaryCopied ? t("ovPrSummaryCopied") : t("ovCopyPrSummary") }}
              </button>
              <button type="button" class="filter-pill ov-export-csv-btn" :disabled="!filteredTables.length" @click="exportInventoryCsv()">
                <Icon name="download" :size="12" />
                <span>{{ t("ovExportCsv") }}</span>
              </button>
            </div>
            <div class="filter-row ov-prefix-row">
              <button class="filter-pill" :class="{ active: prefixFilter === 'all' }" @click="prefixFilter = 'all'">
                {{ t("filterAll") }} <span class="tabular">{{ tables.length }}</span>
              </button>
              <button
                v-for="prefix in prefixes"
                :key="prefix"
                class="filter-pill mono"
                :class="{ active: prefixFilter === prefix }"
                @click="prefixFilter = prefix"
              >
                {{ prefix }}*
              </button>
            </div>
            <div class="table-wrap ov-table-wrap">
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
                    <tr class="clickable-row" @click="openTable(table.name)">
                      <td>
                        <div class="overview-object-name">
                          <button
                            class="dc-btn dc-btn--sm dc-btn--ghost overview-expand-btn"
                            :aria-expanded="Boolean(expanded[table.name])"
                            :aria-label="table.name"
                            @click.stop="expanded[table.name] = !expanded[table.name]"
                          >
                            {{ expanded[table.name] ? '▾' : '▸' }}
                          </button>
                          <button
                            type="button"
                            class="dc-btn dc-btn--sm dc-btn--ghost ov-pin-btn"
                            :class="{ 'is-pinned': isPinned(table.name) }"
                            :title="isPinned(table.name) ? t('ovUnpinTable') : t('ovPinTable')"
                            :aria-label="isPinned(table.name) ? t('ovUnpinTable') : t('ovPinTable')"
                            :aria-pressed="isPinned(table.name)"
                            @click.stop="togglePin(table.name)"
                          >
                            <Icon :name="isPinned(table.name) ? 'sparkle' : 'dot'" :size="12" />
                          </button>
                          <span class="col-ident">{{ table.name }}</span>
                        </div>
                      </td>
                      <td class="kind-text">
                        <span class="mono">{{ table.schema }}</span>
                        <span class="summary-sep">·</span>
                        <span>{{ table.kind }}</span>
                      </td>
                      <td class="mono tabular overview-cell-muted">{{ table.column_count }}</td>
                      <td>
                        <span class="dc-bar-row ov-table-bar">
                          <span class="dc-bar">
                            <span
                              class="dc-bar__fill"
                              :class="tableCoverage(table) >= 80 ? 'dc-bar__fill--ok' : tableCoverage(table) >= 50 ? 'dc-bar__fill--warn' : 'dc-bar__fill--danger'"
                              :style="{ width: `${tableCoverage(table)}%` }"
                            ></span>
                          </span>
                          <span class="dc-bar-row__value tabular">{{ tableCoverage(table).toFixed(1) }}%</span>
                        </span>
                      </td>
                      <td class="overview-cell-comment">{{ table.comment ?? "—" }}</td>
                    </tr>
                    <tr v-if="expanded[table.name]" class="dossier-expand-row">
                      <td colspan="5" class="overview-expand-cell">
                        <div class="overview-expand-meta">
                          {{ table.column_count }} {{ t("tablePart") }} · {{ table.missing_count }} {{ t("tableMissing") }} ·
                          {{ table.confirmed_count }} {{ t("statusConfirmed") }}
                        </div>
                        <button class="dc-btn dc-btn--sm overview-expand-open" @click.stop="openTable(table.name)">
                          {{ t("openTable") }}
                        </button>
                      </td>
                    </tr>
                  </template>
                </tbody>
              </table>
            </div>
          </div>
          <div v-if="objectPages > 1" class="pager-row ov-pager">
            <button class="dc-btn dc-btn--sm" :disabled="objectPage === 0" @click="objectPage -= 1">
              {{ t("pagePrev") }}
            </button>
            <span class="mono tabular section-note">{{ t("pageOf", objectPage + 1, objectPages, pagedTables.length) }}</span>
            <button class="dc-btn dc-btn--sm" :disabled="objectPage + 1 >= objectPages" @click="objectPage += 1">
              {{ t("pageNext") }}
            </button>
          </div>
        </section>
        </div>
      </template>

      <template v-else-if="tab === 'dictionary'">
        <div class="dict-toolbar">
          <div class="dict-toolbar-left">
            <div class="seg-tabs dict-status-tabs" role="group">
              <button class="seg-tab" :class="{ active: dictStatus === 'all' }" @click="dictStatus = 'all'">{{ t("dictFilterAll") }}</button>
              <button class="seg-tab" :class="{ active: dictStatus === 'missing' }" @click="dictStatus = 'missing'">{{ t("dictFilterMissing") }}</button>
              <button class="seg-tab" :class="{ active: dictStatus === 'issues' }" @click="dictStatus = 'issues'">{{ t("dictFilterIssues") }}</button>
              <button class="seg-tab" :class="{ active: dictStatus === 'confirmed' }" @click="dictStatus = 'confirmed'">{{ t("dictFilterConfirmed") }}</button>
            </div>
            <input v-model="dictQuery" class="dc-input dc-input--sm dict-search" type="text" :placeholder="t('dictSearch')" />
          </div>
          <span class="mono tabular dict-count">{{ dictMatched }} / {{ dictTotal }}</span>
        </div>

        <div class="table-wrap dict-scroll" ref="viewport">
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
                <td class="mono dict-cell-table">{{ entry.table }}</td>
                <td class="mono dict-cell-name">
                  {{ entry.name }}
                  <span v-if="entry.primary_key" class="key-tag pk">PK</span>
                  <span v-else-if="entry.unique" class="key-tag">UK</span>
                </td>
                <td class="mono dict-cell-table">{{ entry.data_type }}</td>
                <td class="dict-cell-muted">{{ entry.source_comment ?? "—" }}</td>
                <td class="dict-cell-meaning">{{ meaningLabel(entry) }}</td>
                <td>
                  <span class="status-mark" :class="statusClass(entry.status)">
                    <Icon v-if="entry.status === 'confirmed'" name="check" :size="11" />
                    <span>{{ statusLabel(entry.status) }}</span>
                  </span>
                </td>
              </tr>
            </tbody>
          </table>
          <ErrorBanner v-if="dictError" :summary="t('dictError', dictError)" />
          <p v-else-if="dictBusy" class="section-note dict-state">{{ t("loading") }}</p>
          <p v-else-if="!dictRows.length" class="section-note dict-state">{{ t("dictEmpty") }}</p>
        </div>
        <div v-if="dictPages > 1" class="pager-row ov-pager">
          <button class="dc-btn dc-btn--sm" :disabled="dictPage === 0" @click="loadDict(dictPage - 1)">
            {{ t("pagePrev") }}
          </button>
          <span class="mono tabular section-note">{{ t("pageOf", dictPage + 1, dictPages, dictRows.length) }}</span>
          <button class="dc-btn dc-btn--sm" :disabled="dictPage + 1 >= dictPages" @click="loadDict(dictPage + 1)">
            {{ t("pageNext") }}
          </button>
        </div>
      </template>

      <template v-else>
        <div class="export-split export-split-tight">
          <div class="export-sidebar">
            <div class="export-side-head">
              {{ t("exportAllFiles", artifacts.length) }}
            </div>
            <div v-for="group in groupedArtifacts" :key="group.id" class="export-tier-group">
              <div class="export-tier-head">
                <span class="export-tier-title">{{ t(group.titleKey) }}</span>
                <span class="export-tier-badge" :class="`tier-${group.id}`">{{ t(group.badgeKey) }}</span>
              </div>
              <button
                v-for="file in group.items"
                :key="file.key"
                class="export-file-btn"
                :class="{ active: selectedArtifact?.key === file.key }"
                @click="artifactKey = file.key"
              >
                <span class="export-file-row">
                  <span class="export-file-main">
                    <span class="mono export-folder-tag" :class="{ knowledge: file.group === 'knowledge' }">{{ folderOf(file) }}</span>
                    <span class="export-file-name">{{ artifactLabel(file.key) }}</span>
                  </span>
                  <span class="mono tabular export-file-size">
                    {{ file.exists ? `${(file.bytes / 1024).toFixed(1)} KB` : t("exportMissing") }}
                  </span>
                </span>
              </button>
            </div>
          </div>
          <div class="code-well export-preview-well">
            <div class="code-well-head export-preview-head">
              <span class="mono export-preview-title">{{ selectedArtifact?.relative ?? t("exportSelect") }}</span>
              <div class="export-preview-actions">
                <button class="dc-btn dc-btn--sm dc-btn--primary" @click="state.exportOpen = true">
                  {{ t("export") }}
                </button>
                <button class="dc-btn dc-btn--sm" :disabled="!selectedArtifact" @click="openArtifactDir()">
                  {{ t("exportOpenDir") }}
                </button>
                <button class="dc-btn dc-btn--sm" :disabled="artifactBusy" @click="exportAll()">
                  {{ t("exportAll") }}
                </button>
              </div>
            </div>
            <VimViewer
              :text="selectedArtifact?.preview"
              :filename="selectedArtifact?.relative"
              :placeholder="t('exportEmpty')"
              max-height="460px"
              class="export-preview-body"
            />
          </div>
        </div>
        <p class="mono section-note export-dir">{{ artifactDir }}</p>
      </template>
    </template>

    <div v-if="draftConfirmOpen" class="backdrop" @click.self="draftModal.closeFromOverlay()">
      <div
        ref="draftConfirmEl"
        class="modal-sheet"
        role="dialog"
        aria-modal="true"
        aria-labelledby="draft-confirm-title"
      >
        <div class="modal-head">
          <h2 id="draft-confirm-title" class="modal-title">{{ t("aiDraftConfirmTitle") }}</h2>
          <button
            class="dc-btn dc-btn--sm dc-btn--icon modal-close"
            :disabled="acceptingDrafts"
            :aria-label="t('cancel')"
            @click="draftModal.close()"
          >
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p class="batch-lead">{{ t("aiDraftConfirmBody", draftsPending) }}</p>
          <p class="section-note">{{ t("aiDraftConfirmWhere") }}</p>
          <p class="section-note">{{ t("aiDraftConfirmUndo") }}</p>
        </div>
        <div class="modal-foot">
          <button class="dc-btn" :disabled="acceptingDrafts" @click="draftModal.close()">{{ t("aiDraftConfirmCancel") }}</button>
          <button class="dc-btn dc-btn--primary" :disabled="acceptingDrafts" @click="acceptAllProjectDrafts()">
            {{ t("aiDraftConfirmRun") }}
          </button>
        </div>
      </div>
    </div>
  </div>


</template>
