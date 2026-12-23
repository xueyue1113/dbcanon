<script setup lang="ts">
import { computed, ref } from "vue";
import Icon from "../Icon.vue";
import type { LineageVerificationStatus } from "../api";
import { t } from "../state";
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
  toggleBranch: [branchKey: string];
  focusNode: [nodeId: string];
  openTable: [tableName: string];
}>();

const prioritizeProblems = ref(false);

function rowPriority(row: LineageTableRow): number {
  if (row.problems.length > 0) return 2;
  if (row.edge.verification_status === "review_required") return 1;
  return 0;
}

const displayRows = computed(() => {
  if (!prioritizeProblems.value) return props.rows;
  return [...props.rows].sort((a, b) => rowPriority(b) - rowPriority(a));
});

function matchOf(nodeId: string): CatalogMatchStatus | null {
  if (!props.hasCatalog) return null;
  return props.matchByNodeId.get(nodeId) ?? null;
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
          :disabled="!totalRows"
          @click="emit('exportCsv')"
        >
          <Icon name="download" :size="12" />
          <span>{{ t("lineageExportCsv") }}</span>
        </button>
      </div>
    </div>
    <div v-if="!totalRows" class="lineage-empty">
      <p class="section-note">{{ t("lineageTableEmpty") }}</p>
    </div>
    <div v-else class="lineage-table-scroll">
      <table class="data-table lineage-branch-table">
        <thead>
          <tr>
            <th>{{ t("lineageColBranch") }}</th>
            <th>{{ t("lineageColSource") }}</th>
            <th>{{ t("lineageColScript") }}</th>
            <th>{{ t("lineageColTarget") }}</th>
            <th>{{ t("lineageColStatus") }}</th>
            <th>{{ t("lineageColActions") }}</th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="row in displayRows"
            :key="row.edge.id"
            :class="{ active: row.edge.id === selectedEdgeId, 'is-problem-row': row.problems.length > 0 }"
            @click="emit('selectEdge', row.edge.id)"
          >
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
                  type="button"
                  class="btn btn-sm"
                  @click.stop="emit('focusNode', row.edge.target_node_id)"
                >
                  {{ t("lineageFocusAction") }}
                </button>
                <button
                  type="button"
                  class="btn btn-sm"
                  @click.stop="emit('selectEdge', row.edge.id)"
                >
                  {{ t("lineageDetailAction") }}
                </button>
              </div>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-if="totalTablePages > 1" class="lineage-pager">
      <button
        type="button"
        class="btn btn-sm"
        :disabled="tablePage <= 1"
        @click="emit('update:tablePage', tablePage - 1)"
      >
        {{ t("lineagePrevPage") }}
      </button>
      <span class="mono section-note">{{ tablePage }} / {{ totalTablePages }}</span>
      <button
        type="button"
        class="btn btn-sm"
        :disabled="tablePage >= totalTablePages"
        @click="emit('update:tablePage', tablePage + 1)"
      >
        {{ t("lineageNextPage") }}
      </button>
    </div>
  </div>
</template>
