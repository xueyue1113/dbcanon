<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import Icon from "../Icon.vue";
import type { LineageEdge, LineageVerificationStatus } from "../api";
import { tryCopyText } from "../clipboard";
import { t, toast, showToast } from "../state";
import type { CatalogMatchStatus, LineageTableRow } from "./useLineageGraph";

const props = defineProps<{
  rows: LineageTableRow[];
  totalRows: number;
  branchCount: number;
  problemEdgeCount: number;
  selectedEdgeId: string;
  selectedBranchKey: string;
  tablePage: number;
  totalTablePages: number;
  canBatchConfirm: boolean;
  canReview: boolean;
  reviewBusy: boolean;
  batchConfirmCount: number;
  batchReviewBusy: boolean;
  hasCatalog: boolean;
  matchByNodeId: Map<string, CatalogMatchStatus>;
  statusLabel: (status: LineageVerificationStatus) => string;
}>();

const emit = defineEmits<{
  "update:tablePage": [value: number];
  batchConfirm: [];
  exportCsv: [];
  selectEdge: [edgeId: string];
  quickReview: [edge: LineageEdge, action: "accept" | "reject"];
  toggleBranch: [branchKey: string];
  focusNode: [nodeId: string];
  openTable: [tableName: string];
}>();

const prioritizeProblems = ref(false);
const expandedEdgeIds = ref<Set<string>>(new Set());
const tableSearch = ref("");
const layerFilter = ref("all");
const copyState = ref<"" | "md" | "csv">("");
let copyTimer: number | null = null;

function rowPriority(row: LineageTableRow): number {
  if (row.problems.length > 0) return 2;
  if (row.edge.verification_status === "review_required") return 1;
  return 0;
}

const availableLayers = computed(() => {
  const set = new Set<string>();
  for (const row of props.rows) {
    if (row.sourceLayer) set.add(row.sourceLayer.toUpperCase());
    if (row.targetLayer) set.add(row.targetLayer.toUpperCase());
  }
  return Array.from(set).sort();
});

const filteredRows = computed(() => {
  const q = tableSearch.value.trim().toLowerCase();
  const lf = layerFilter.value;
  return props.rows.filter((row) => {
    if (lf !== "all") {
      const s = row.sourceLayer.toUpperCase();
      const d = row.targetLayer.toUpperCase();
      if (s !== lf && d !== lf) return false;
    }
    if (q) {
      const hay = `${row.branchLabel} ${row.sourceName} ${row.targetName} ${row.scriptLabel} ${row.edge.relation_type} ${row.edge.expression ?? ""} ${row.problems.join(" ")}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });
});

const TABLE_PAGE_SIZE = 50;

const sortedRows = computed(() => {
  if (!prioritizeProblems.value) return filteredRows.value;
  return [...filteredRows.value].sort((a, b) => rowPriority(b) - rowPriority(a));
});

const effectiveTotalPages = computed(() => Math.max(1, Math.ceil(sortedRows.value.length / TABLE_PAGE_SIZE)));

const displayRows = computed(() => {
  const page = Math.min(props.tablePage, effectiveTotalPages.value);
  const start = (page - 1) * TABLE_PAGE_SIZE;
  return sortedRows.value.slice(start, start + TABLE_PAGE_SIZE);
});

watch([tableSearch, layerFilter, prioritizeProblems], () => {
  if (props.tablePage !== 1) emit("update:tablePage", 1);
});

onBeforeUnmount(() => {
  if (copyTimer !== null) {
    window.clearTimeout(copyTimer);
    copyTimer = null;
  }
});

function csvCell(value: string): string {
  const escaped = value.replace(/"/g, '""');
  return `"${escaped}"`;
}

function setCopied(kind: "md" | "csv", count: number): void {
  copyState.value = kind;
  if (copyTimer !== null) window.clearTimeout(copyTimer);
  copyTimer = window.setTimeout(() => { copyState.value = ""; }, 1600);
  toast(t("lineageTableCopied", kind === "md" ? "Markdown" : "CSV", count));
}

async function copyRowsMarkdown(): Promise<void> {
  const list = displayRows.value;
  if (!list.length) return;
  const header = "| Branch | Source | Layer | Target | Layer | Relation | Script | Status | Problems |";
  const sep = "| --- | --- | --- | --- | --- | --- | --- | --- | --- |";
  const body = list.map((r) => [
    r.branchLabel,
    r.sourceName,
    r.sourceLayer,
    r.targetName,
    r.targetLayer,
    r.edge.relation_type,
    r.scriptLabel,
    props.statusLabel(r.edge.verification_status),
    r.problems.join("; ") || "—",
  ].map((c) => String(c).replace(/\|/g, "\\|")).join(" | ")).map((line) => `| ${line} |`);
  try {
    if (!(await tryCopyText([header, sep, ...body].join("\n")))) { showToast(t("copyFailed"), { tone: "error" }); return; }
    setCopied("md", list.length);
  } catch {
    toast(t("lineageTableCopyFailed"));
  }
}

async function copyRowsCsv(): Promise<void> {
  const list = displayRows.value;
  if (!list.length) return;
  const header = ["branch", "source", "source_layer", "target", "target_layer", "relation", "script", "status", "problems"].join(",");
  const body = list.map((r) => [
    r.branchLabel,
    r.sourceName,
    r.sourceLayer,
    r.targetName,
    r.targetLayer,
    r.edge.relation_type,
    r.scriptLabel,
    props.statusLabel(r.edge.verification_status),
    r.problems.join("; "),
  ].map((c) => csvCell(String(c))).join(","));
  try {
    if (!(await tryCopyText([header, ...body].join("\n")))) { showToast(t("copyFailed"), { tone: "error" }); return; }
    setCopied("csv", list.length);
  } catch {
    toast(t("lineageTableCopyFailed"));
  }
}

function matchOf(nodeId: string): CatalogMatchStatus | null {
  if (!props.hasCatalog) return null;
  return props.matchByNodeId.get(nodeId) ?? null;
}

function toggleExpand(edgeId: string): void {
  const next = new Set(expandedEdgeIds.value);
  if (next.has(edgeId)) next.delete(edgeId);
  else next.add(edgeId);
  expandedEdgeIds.value = next;
}

function isExpanded(edgeId: string): boolean {
  return expandedEdgeIds.value.has(edgeId);
}
</script>

<template>
  <div class="lineage-table-wrap">
    <div class="lineage-table-head">
      <span class="section-note tabular">
        {{ t("lineageTableSummary", totalRows, branchCount, problemEdgeCount) }}
      </span>
      <div class="lineage-head-actions">
        <button
          type="button"
          class="btn btn-sm"
          :class="{ active: prioritizeProblems }"
          :aria-pressed="prioritizeProblems"
          @click="prioritizeProblems = !prioritizeProblems"
        >
          <Icon name="alert" :size="12" />
          <span>{{ prioritizeProblems ? t("lineageDefaultOrder") : t("lineagePrioritizeProblems") }}</span>
        </button>
        <button
          type="button"
          class="btn btn-sm"
          :disabled="!canBatchConfirm || !batchConfirmCount || batchReviewBusy"
          @click="emit('batchConfirm')"
        >
          <Icon name="check" :size="12" />
          <span>{{ t("lineageBatchConfirmBtn", batchConfirmCount) }}</span>
        </button>
        <button
          type="button"
          class="btn btn-sm"
          :disabled="!displayRows.length"
          @click="copyRowsMarkdown()"
        >
          <Icon :name="copyState === 'md' ? 'check' : 'copy'" :size="12" />
          <span>{{ t("lineageTableCopyMd") }}</span>
        </button>
        <button
          type="button"
          class="btn btn-sm"
          :disabled="!displayRows.length"
          @click="copyRowsCsv()"
        >
          <Icon :name="copyState === 'csv' ? 'check' : 'copy'" :size="12" />
          <span>{{ t("lineageTableCopyCsv") }}</span>
        </button>
        <button
          type="button"
          class="btn btn-sm"
          :disabled="!totalRows"
          @click="emit('exportCsv')"
        >
          <Icon name="download" :size="12" />
          <span>{{ t("lineageExportCsv") }}</span>
        </button>
      </div>
    </div>
    <div v-if="totalRows" class="lineage-table-filterbar">
      <div class="lineage-table-search-wrap">
        <Icon name="search" :size="12" />
        <input
          v-model="tableSearch"
          type="search"
          class="input lineage-table-search"
          :placeholder="t('lineageTableSearchPlaceholder')"
        />
      </div>
      <div v-if="availableLayers.length > 1" class="lineage-table-layer-pills">
        <button
          type="button"
          class="lineage-history-chip"
          :class="{ active: layerFilter === 'all' }"
          @click="layerFilter = 'all'"
        >
          {{ t("lineageTableFilterAll") }}
        </button>
        <button
          v-for="layer in availableLayers"
          :key="layer"
          type="button"
          class="lineage-history-chip mono"
          :class="{ active: layerFilter === layer }"
          @click="layerFilter = layerFilter === layer ? 'all' : layer"
        >
          {{ layer }}
        </button>
      </div>
    </div>
    <div v-if="!totalRows" class="lineage-empty">
      <p class="section-note">{{ t("lineageTableEmpty") }}</p>
    </div>
    <div v-else-if="!displayRows.length" class="lineage-empty">
      <p class="section-note">{{ t("lineageTableNoMatch") }}</p>
    </div>
    <div v-else class="lineage-table-scroll">
      <table class="data-table lineage-branch-table">
        <thead>
          <tr>
            <th class="lineage-col-expand"></th>
            <th>{{ t("lineageColBranch") }}</th>
            <th>{{ t("lineageColSource") }}</th>
            <th>{{ t("lineageColScript") }}</th>
            <th>{{ t("lineageColTarget") }}</th>
            <th>{{ t("lineageColStatus") }}</th>
            <th>{{ t("lineageColActions") }}</th>
          </tr>
        </thead>
        <tbody>
          <template v-for="row in displayRows" :key="row.edge.id">
            <tr
              :class="{ active: row.edge.id === selectedEdgeId, 'is-problem-row': row.problems.length > 0 }"
              @click="emit('selectEdge', row.edge.id)"
            >
              <td class="lineage-col-expand">
                <button
                  type="button"
                  class="lineage-expand-btn"
                  :class="{ open: isExpanded(row.edge.id) }"
                  :title="t('lineageExpandRow')"
                  :aria-expanded="isExpanded(row.edge.id)"
                  @click.stop="toggleExpand(row.edge.id)"
                >
                  <Icon :name="isExpanded(row.edge.id) ? 'chevronDown' : 'chevronRight'" :size="12" />
                </button>
              </td>
              <td>
                <button
                  type="button"
                  class="lineage-branch-tag mono"
                  @click.stop="emit('toggleBranch', selectedBranchKey === row.branchKey ? 'all' : row.branchKey)"
                >
                  {{ row.branchLabel }}
                </button>
              </td>
              <td>
                <div class="lineage-cell-table">
                  <button
                    type="button"
                    class="lineage-cell-table lineage-table-link"
                    @click.stop="emit('focusNode', row.edge.source_node_id)"
                  >
                    <i class="sl-dot" :class="`sl-layer-${row.sourceLayer.toLowerCase()}`"></i>
                    <span class="mono">{{ row.sourceName }}</span>
                  </button>
                  <button
                    v-if="matchOf(row.edge.source_node_id)?.matched && matchOf(row.edge.source_node_id)?.canonicalTable"
                    type="button"
                    class="lineage-match-dot-btn"
                    :title="t('lineageJumpToTable')"
                    @click.stop="emit('openTable', matchOf(row.edge.source_node_id)!.canonicalTable!)"
                  >
                    <i class="sl-dot sl-dot-matched"></i>
                  </button>
                  <i
                    v-else-if="matchOf(row.edge.source_node_id) && !matchOf(row.edge.source_node_id)!.matched"
                    class="sl-dot sl-dot-ghost"
                    :title="t('lineageCatalogGhost')"
                  ></i>
                </div>
              </td>
              <td>
                <div class="lineage-cell-script">
                  <span class="badge">{{ row.edge.relation_type }}</span>
                  <span class="mono section-note">{{ row.scriptLabel }}</span>
                </div>
              </td>
              <td>
                <div class="lineage-cell-table">
                  <button
                    type="button"
                    class="lineage-cell-table lineage-table-link"
                    @click.stop="emit('focusNode', row.edge.target_node_id)"
                  >
                    <i class="sl-dot" :class="`sl-layer-${row.targetLayer.toLowerCase()}`"></i>
                    <span class="mono">{{ row.targetName }}</span>
                  </button>
                  <button
                    v-if="matchOf(row.edge.target_node_id)?.matched && matchOf(row.edge.target_node_id)?.canonicalTable"
                    type="button"
                    class="lineage-match-dot-btn"
                    :title="t('lineageJumpToTable')"
                    @click.stop="emit('openTable', matchOf(row.edge.target_node_id)!.canonicalTable!)"
                  >
                    <i class="sl-dot sl-dot-matched"></i>
                  </button>
                  <i
                    v-else-if="matchOf(row.edge.target_node_id) && !matchOf(row.edge.target_node_id)!.matched"
                    class="sl-dot sl-dot-ghost"
                    :title="t('lineageCatalogGhost')"
                  ></i>
                </div>
              </td>
              <td>
                <div class="lineage-cell-status">
                  <span class="badge">{{ statusLabel(row.edge.verification_status) }}</span>
                  <span
                    v-for="reason in row.problems"
                    :key="reason"
                    class="lineage-problem-badge"
                    :title="`${t('lineageProblemBadgeHint')}: ${reason}`"
                  >
                    {{ reason }}
                  </span>
                </div>
              </td>
              <td>
                <div class="lineage-cell-actions">
                  <button
                    v-if="canReview && row.edge.verification_status !== 'accepted'"
                    type="button"
                    class="btn btn-sm lineage-quick-btn is-ok"
                    :disabled="reviewBusy"
                    :title="t('lineageQuickAccept')"
                    @click.stop="emit('quickReview', row.edge, 'accept')"
                  >
                    <Icon name="check" :size="12" />
                  </button>
                  <button
                    v-if="canReview && row.edge.verification_status !== 'rejected'"
                    type="button"
                    class="btn btn-sm lineage-quick-btn is-bad"
                    :disabled="reviewBusy"
                    :title="t('lineageQuickReject')"
                    @click.stop="emit('quickReview', row.edge, 'reject')"
                  >
                    <Icon name="close" :size="12" />
                  </button>
                  <button
                    type="button"
                    class="btn btn-sm"
                    @click.stop="emit('focusNode', row.edge.target_node_id)"
                  >
                    {{ t("lineageFocusAction") }}
                  </button>
                  <button
                    type="button"
                    class="btn btn-sm btn-quiet"
                    @click.stop="emit('selectEdge', row.edge.id)"
                  >
                    {{ t("lineageDetailAction") }}
                  </button>
                </div>
              </td>
            </tr>
            <tr v-if="isExpanded(row.edge.id)" class="lineage-expand-row">
              <td colspan="7">
                <div class="lineage-inline-detail">
                  <div v-if="row.edge.source_field_id || row.edge.target_field_id" class="lineage-inline-mapping mono">
                    <span>{{ row.edge.source_field_id ?? "*" }}</span>
                    <span>→</span>
                    <span>{{ row.edge.target_field_id ?? "*" }}</span>
                    <span v-if="row.edge.transform_type" class="badge">{{ row.edge.transform_type }}</span><span v-if="row.edge.expression" class="section-note">{{ row.edge.expression }}</span>
                  </div>
                  <p v-else class="section-note">{{ t("lineageNoFieldMappings") }}</p>
                  <div v-if="row.edge.evidence_refs.length" class="lineage-inline-evidence">
                    <span v-for="(ev, idx) in row.edge.evidence_refs.slice(0, 3)" :key="idx" class="mono lineage-inline-excerpt">
                      {{ ev.quote || `${ev.file_id}${ev.start_line ? `:${ev.start_line}` : ""}` }}
                    </span>
                  </div>
                </div>
              </td>
            </tr>
          </template>
        </tbody>
      </table>
    </div>
    <div v-if="effectiveTotalPages > 1" class="lineage-pager">
      <button
        type="button"
        class="btn btn-sm"
        :disabled="tablePage <= 1"
        @click="emit('update:tablePage', tablePage - 1)"
      >
        {{ t("lineagePrevPage") }}
      </button>
      <span class="mono section-note">{{ tablePage }} / {{ effectiveTotalPages }}</span>
      <button
        type="button"
        class="btn btn-sm"
        :disabled="tablePage >= effectiveTotalPages"
        @click="emit('update:tablePage', tablePage + 1)"
      >
        {{ t("lineageNextPage") }}
      </button>
    </div>
  </div>
</template>
