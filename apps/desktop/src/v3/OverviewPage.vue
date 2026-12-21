<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Icon from "./Icon.vue";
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
const tableQuery = ref("");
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

const pendingGroups = computed(() => workload.value?.decide ?? 0);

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

const folderOf = (file: ArtifactInfo): string => (file.group === "knowledge" ? "knowledge/" : "report/");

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

function tableCoverage(table: { column_count: number; missing_count: number }): number {
  if (!table.column_count) return 0;
  return Math.round(((table.column_count - table.missing_count) / table.column_count) * 100);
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

    <div v-if="!activeConnection" class="setup-grid overview-page-gap">
      <div class="well overview-well-pad">
        <h2 class="section-title">{{ t("emptyTitle") }}</h2>
        <p class="section-note">{{ t("emptyHint") }}</p>
        <div class="overview-row-actions">
          <button class="btn btn-primary" @click="state.connEditId = ''; state.connOpen = true">{{ t("emptyConnect") }}</button>
          <button class="btn" @click="runDemo()">{{ t("emptyDemo") }}</button>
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
        <button class="btn btn-primary" @click="state.exportOpen = true">{{ t("export") }}</button>
      </div>
    </div>

    <template v-if="overview && overview.ready">
      <section class="overview-summary">
        <div class="overview-ledger">
          <div class="ledger-cell">
            <span class="ledger-cell-label">{{ t("kpiObjects") }}</span>
            <strong class="ledger-cell-value tabular">{{ objectTotal }}</strong>
            <span class="ledger-cell-sub">{{ t("kpiTables", counts?.tables ?? 0) }}</span>
            <span class="ledger-cell-sub">{{ t("kpiViews", counts?.views ?? 0) }}</span>
          </div>
          <div class="ledger-cell">
            <span class="ledger-cell-label">{{ t("ledgerCoverageLabel") }}</span>
            <strong class="ledger-cell-value tabular">{{ counts?.coverage_pct ?? 0 }}%</strong>
            <span class="ledger-cell-track">
              <span class="ledger-cell-fill" :style="{ width: `${counts?.coverage_pct ?? 0}%` }"></span>
            </span>
            <span class="ledger-cell-sub">{{ t("summaryDescribed", counts?.covered_fields ?? 0) }}</span>
            <span class="ledger-cell-sub">{{ t("kpiFields", counts?.fields ?? 0) }}</span>
          </div>
          <div class="ledger-cell">
            <span class="ledger-cell-label">{{ t("overviewLedgerPending") }}</span>
            <strong class="ledger-cell-value is-issue tabular">{{ counts?.issues ?? 0 }}</strong>
            <span class="ledger-cell-sub">
              {{ t("overviewLedgerPendingValue", pendingGroups, counts?.issues ?? 0) }}
            </span>
          </div>
          <div class="ledger-cell">
            <span class="ledger-cell-label">{{ t("ledgerConfirmed") }}</span>
            <strong class="ledger-cell-value tabular">{{ counts?.confirmed_fields ?? 0 }}</strong>
            <span class="ledger-cell-sub">
              {{ t("overviewLedgerConfirmedValue", counts?.confirmed_fields ?? 0) }}
            </span>
            <div class="ledger-cell-foot">
              <span class="section-note">{{ t("ledgerTitle") }}</span>
              <strong class="tabular">{{ ledgerLatest ? `${ledgerLatest.comment_coverage_pct.toFixed(1)}%` : "—" }}</strong>
              <span v-if="ledgerDelta !== null" :class="ledgerDelta >= 0 ? 'ledger-up' : 'ledger-down'">
                {{ t("ledgerDelta", ledgerDelta >= 0 ? `+${ledgerDelta}` : `${ledgerDelta}`) }}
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
            <div class="ledger-cell-foot">
              <span v-if="ledgerLatest" class="section-note">{{ t("ledgerMissing", ledgerLatest.missing_columns) }}</span>
              <span v-if="ledgerLatest && ledgerLatest.open_issues !== null" class="section-note">
                {{ t("ledgerOpenIssues", ledgerLatest.open_issues) }}
              </span>
              <span class="section-note">{{ t("ledgerPoints", ledger.length) }}</span>
            </div>
            <button v-if="ledgerLatest" class="btn btn-sm btn-quiet" @click="go('patrol')">
              {{ t("ledgerGoPatrol") }}
            </button>
          </div>
        </div>

        <div class="next-action-bar">
          <div class="next-action-main">
            <span class="next-action-title">{{ t("overviewNextAction") }}</span>
            <span id="overview-next-hint" class="next-action-note">{{ t(nextTask.hint) }}</span>
            <span v-if="workload" class="section-note" :title="t('workloadHint')">
              {{ t("workloadLine", workload.decide + workload.prefill, workload.none) }}
            </span>
          </div>
          <div class="next-action-actions">
            <button
              class="btn btn-primary"
              aria-describedby="overview-next-hint"
              @click="nextTask.action()"
            >
              {{ t(nextTask.key, nextTask.value) }}
            </button>
            <button
              v-if="draftsPending > 0"
              class="btn btn-sm"
              :disabled="acceptingDrafts"
              @click="openDraftConfirm()"
            >
              {{ t("aiDraftAcceptAll", draftsPending) }}
            </button>
            <button
              class="btn btn-sm btn-quiet"
              :disabled="draftingProject"
              :title="t('aiDraftProjectHint')"
              @click="draftForProject()"
            >
              {{ draftingProject ? t("aiDrafting") : t("aiDraftProjectButton") }}
            </button>
          </div>
        </div>
      </section>

      <div
        v-if="gateReport"
        class="gate-strip"
        :class="gateReport.passed ? 'passed' : 'failed'"
      >
        <span class="gate-dot"></span>
        <strong>{{ gateReport.passed ? t("gatePassed") : t("gateFailed") }}</strong>
        <span v-for="check in gateReport.passed ? [] : failedChecks" :key="check.id" class="gate-check">
          {{ gateCheckLabel(check) }}
        </span>
      </div>

      <SegmentedTabs v-model="tab" :items="tabItems" :aria-label="t('dossierTitle')" />

      <template v-if="tab === 'overview'">
        <div class="section-head">
          <h2 class="section-title">{{ t("issueSection") }}</h2>
          <button class="btn btn-sm btn-quiet" @click="go('issues')">{{ t("navIssues") }}</button>
        </div>
        <div v-if="issueGroups.length">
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
              <Icon name="arrowRight" :size="13" />
            </span>
          </button>
        </div>
        <p v-else class="section-note">{{ t("issueEmpty") }}</p>

        <div class="section-head">
          <h2 class="section-title">{{ t("objectSection") }}</h2>
          <span class="section-note">{{ activeConnection?.project_root }}</span>
        </div>

        <div class="query-toolbar overview-toolbar">
          <div class="filter-row">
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
          <div class="overview-toolbar-search">
            <input v-model="tableQuery" class="input overview-table-search" type="text" :placeholder="t('searchTables')" />
            <span class="mono tabular overview-table-count">{{ filteredTables.length }} / {{ tables.length }}</span>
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
                <tr class="clickable-row" @click="openTable(table.name)">
                  <td>
                    <div class="overview-object-name">
                      <button
                        class="btn btn-sm btn-quiet overview-expand-btn"
                        :aria-expanded="Boolean(expanded[table.name])"
                        :aria-label="table.name"
                        @click.stop="expanded[table.name] = !expanded[table.name]"
                      >
                        {{ expanded[table.name] ? '▾' : '▸' }}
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
                    <span class="coverage-bar-inline">
                      <span class="coverage-track">
                        <span
                          class="coverage-fill"
                          :style="{ width: `${tableCoverage(table)}%` }"
                        ></span>
                      </span>
                      <span class="tabular">{{ tableCoverage(table) }}%</span>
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
                    <button class="btn btn-sm overview-expand-open" @click.stop="openTable(table.name)">{{ t("openTable") }}</button>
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
        <div class="dict-toolbar">
          <div class="dict-toolbar-left">
            <div class="seg-tabs dict-status-tabs" role="group">
              <button class="seg-tab" :class="{ active: dictStatus === 'all' }" @click="dictStatus = 'all'">{{ t("dictFilterAll") }}</button>
              <button class="seg-tab" :class="{ active: dictStatus === 'missing' }" @click="dictStatus = 'missing'">{{ t("dictFilterMissing") }}</button>
              <button class="seg-tab" :class="{ active: dictStatus === 'issues' }" @click="dictStatus = 'issues'">{{ t("dictFilterIssues") }}</button>
              <button class="seg-tab" :class="{ active: dictStatus === 'confirmed' }" @click="dictStatus = 'confirmed'">{{ t("dictFilterConfirmed") }}</button>
            </div>
            <input v-model="dictQuery" class="input dict-search" type="text" :placeholder="t('dictSearch')" />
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
          <p v-if="dictError" class="section-note dict-state issue-error-text" role="alert">
            {{ t("dictError", dictError) }}
          </p>
          <p v-else-if="dictBusy" class="section-note dict-state">{{ t("loading") }}</p>
          <p v-else-if="!dictRows.length" class="section-note dict-state">{{ t("dictEmpty") }}</p>
        </div>
        <div v-if="dictPages > 1" class="pager-row">
          <button class="btn btn-sm" :disabled="dictPage === 0" @click="loadDict(dictPage - 1)">{{ t("pagePrev") }}</button>
          <span class="mono tabular section-note">{{ t("pageOf", dictPage + 1, dictPages, dictRows.length) }}</span>
          <button class="btn btn-sm" :disabled="dictPage + 1 >= dictPages" @click="loadDict(dictPage + 1)">{{ t("pageNext") }}</button>
        </div>
      </template>

      <template v-else>
        <div class="export-split export-split-tight">
          <div class="export-sidebar">
            <div class="export-side-head">
              {{ t("exportAllFiles", artifacts.length) }}
            </div>
            <button
              v-for="file in artifacts"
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
          <div class="code-well export-preview-well">
            <div class="code-well-head export-preview-head">
              <span class="mono export-preview-title">{{ selectedArtifact?.relative ?? t("exportSelect") }}</span>
              <div class="export-preview-actions">
                <button class="btn btn-sm" :disabled="!selectedArtifact" @click="openArtifactDir()">{{ t("exportOpenDir") }}</button>
                <button class="btn btn-sm" :disabled="artifactBusy" @click="exportAll()">{{ t("exportAll") }}</button>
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
          <button class="btn btn-sm modal-close" :disabled="acceptingDrafts" :aria-label="t('cancel')" @click="draftModal.close()">
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p class="batch-lead">{{ t("aiDraftConfirmBody", draftsPending) }}</p>
          <p class="section-note">{{ t("aiDraftConfirmWhere") }}</p>
          <p class="section-note">{{ t("aiDraftConfirmUndo") }}</p>
        </div>
        <div class="modal-foot">
          <button class="btn" :disabled="acceptingDrafts" @click="draftModal.close()">{{ t("aiDraftConfirmCancel") }}</button>
          <button class="btn btn-primary" :disabled="acceptingDrafts" @click="acceptAllProjectDrafts()">
            {{ t("aiDraftConfirmRun") }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
