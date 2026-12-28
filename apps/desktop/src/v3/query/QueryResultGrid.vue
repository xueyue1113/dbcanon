<script setup lang="ts">
import { onActivated, onBeforeUnmount, onDeactivated, onMounted, ref, watch } from "vue";
import Icon from "../Icon.vue";
import { tryCopyText } from "../clipboard";
import { showToast, state, t, toast } from "../state";
import { inferSourceTable } from "../sqlCompletion";
import { registerDismissable } from "../useModal";

export interface GridColumn {
  name: string;
  data_type: string;
}

export interface GridRowItem {
  row: unknown[];
  origIndex: number;
}

export interface VirtualGridItem {
  item: GridRowItem;
  index: number;
}

export interface SnapshotDiffState {
  active: boolean;
  addedRows: Set<number>;
  changedCells: Set<string>;
}

interface CellMenuState {
  rowIndex: number;
  colIndex: number;
  colName: string;
  dataType: string;
  isNull: boolean;
  rawValue: string;
  whereClause: string;
  predicate: string;
  x: number;
  y: number;
}

const props = defineProps<{
  hasResult: boolean;
  columns: GridColumn[];
  totalRows: number;
  displayRowsCount: number;
  virtualItems: VirtualGridItem[];
  topPad: number;
  bottomPad: number;
  visibleColumnIndices: number[];
  pinnedCols: number[];
  sortCol: number | null;
  sortDir: "asc" | "desc" | null;
  profileCol: number | null;
  inspectedRowIndex: number | null;
  snapshotDiff: SnapshotDiffState;
  privacyDemoMask: boolean;
  currentSql: string;
  isNullCell: (value: unknown) => boolean;
  rawCell: (value: unknown) => string;
  displayCell: (value: unknown, colName?: string) => string;
  exportCellText: (value: unknown, colName: string) => string;
  sqlLiteralForCell: (value: unknown, dataType?: string | null) => string;
}>();

const emit = defineEmits<{
  "scroll-el": [el: HTMLElement | null];
  "grid-scroll": [event: Event];
  "toggle-sort": [colIndex: number];
  "toggle-pin": [colIndex: number];
  "toggle-profile": [colIndex: number];
  "open-row": [origIndex: number];
  "open-cell-popover": [event: MouseEvent, origIndex: number, colIndex: number];
  "append-where": [predicate: string, colName: string];
  "open-group-by": [sql: string, colName: string];
  "col-widths-change": [widths: Record<number, number>];
}>();

const scrollEl = ref<HTMLElement | null>(null);
const colWidths = ref<Record<number, number>>({});
const cellMenu = ref<CellMenuState | null>(null);
const cellMenuRef = ref<HTMLElement | null>(null);

let resizingCol: { index: number; startX: number; startWidth: number } | null = null;
let docClickBound = false;

function qText(zh: string, en: string): string {
  return state.lang === "zh" ? zh : en;
}

watch(
  scrollEl,
  (el) => {
    emit("scroll-el", el);
  },
  { immediate: true },
);

watch(
  () => props.privacyDemoMask,
  () => {
    cellMenu.value = null;
  },
);

function isColPinned(colIndex: number): boolean {
  return props.pinnedCols.includes(colIndex);
}

function pinnedLeftPx(colIndex: number): string | undefined {
  const pos = props.pinnedCols.indexOf(colIndex);
  if (pos === -1) return undefined;
  let offset = 0;
  for (let i = 0; i < pos; i += 1) {
    const prev = props.pinnedCols[i];
    offset += colWidths.value[prev] ?? 160;
  }
  return `${offset}px`;
}

function thStyle(colIndex: number): Record<string, string> | undefined {
  const style: Record<string, string> = {};
  if (isColPinned(colIndex)) {
    const left = pinnedLeftPx(colIndex);
    if (left) style.left = left;
  }
  const w = colWidths.value[colIndex];
  if (w) {
    style.width = `${w}px`;
    style.minWidth = `${w}px`;
    style.maxWidth = `${w}px`;
  }
  return Object.keys(style).length ? style : undefined;
}

function onColResizeMove(event: MouseEvent): void {
  if (!resizingCol) return;
  const next = Math.max(64, Math.min(960, Math.round(resizingCol.startWidth + (event.clientX - resizingCol.startX))));
  const updated = { ...colWidths.value, [resizingCol.index]: next };
  colWidths.value = updated;
  emit("col-widths-change", updated);
}

function onColResizeEnd(): void {
  resizingCol = null;
  window.removeEventListener("mousemove", onColResizeMove);
  window.removeEventListener("mouseup", onColResizeEnd);
}

function startColResize(colIndex: number, event: MouseEvent): void {
  const th = (event.currentTarget as HTMLElement | null)?.closest("th");
  const measured = th ? th.getBoundingClientRect().width : 160;
  resizingCol = {
    index: colIndex,
    startX: event.clientX,
    startWidth: colWidths.value[colIndex] ?? Math.max(64, Math.round(measured)),
  };
  window.addEventListener("mousemove", onColResizeMove);
  window.addEventListener("mouseup", onColResizeEnd);
}

function resetColWidth(colIndex: number): void {
  if (!(colIndex in colWidths.value)) return;
  const next = { ...colWidths.value };
  delete next[colIndex];
  colWidths.value = next;
  emit("col-widths-change", next);
}

function openCellMenu(event: MouseEvent, row: unknown[], origIndex: number, colIndex: number): void {
  const col = props.columns[colIndex];
  if (!col) return;
  const cell = row[colIndex];
  const isNull = props.isNullCell(cell);
  const rawValue = isNull ? "" : props.exportCellText(cell, col.name);
  const predicate = isNull
    ? `${col.name} IS NULL`
    : props.privacyDemoMask
      ? ""
      : `${col.name} = ${props.sqlLiteralForCell(cell, col.data_type)}`;
  const whereClause = predicate ? `WHERE ${predicate}` : "";
  const maxW = typeof window !== "undefined" ? window.innerWidth : 1200;
  const maxH = typeof window !== "undefined" ? window.innerHeight : 800;
  const x = Math.max(12, Math.min(event.clientX + 6, maxW - 252));
  const y = Math.max(12, Math.min(event.clientY + 6, maxH - 220));
  cellMenu.value = {
    rowIndex: origIndex,
    colIndex,
    colName: col.name,
    dataType: col.data_type,
    isNull,
    rawValue,
    whereClause,
    predicate,
    x,
    y,
  };
}

function closeCellMenu(): void {
  cellMenu.value = null;
}

async function copyCellValue(): Promise<void> {
  const menu = cellMenu.value;
  if (!menu) return;
  closeCellMenu();
  const text = menu.isNull ? "NULL" : menu.rawValue;
  if (!(await tryCopyText(text))) {
    showToast(t("copyFailed"), { tone: "error" });
    return;
  }
  toast(t("toastCopied"));
}

async function copyWhereClause(): Promise<void> {
  const menu = cellMenu.value;
  if (!menu) return;
  closeCellMenu();
  if (props.privacyDemoMask && !menu.isNull) {
    showToast(t("queryPrivacyCopyBlocked"), { tone: "warn" });
    return;
  }
  if (!menu.whereClause) return;
  if (!(await tryCopyText(menu.whereClause))) {
    showToast(t("copyFailed"), { tone: "error" });
    return;
  }
  toast(qText("已复制 WHERE 条件", "Copied WHERE clause"));
}

function appendWhereToSql(): void {
  const menu = cellMenu.value;
  if (!menu) return;
  closeCellMenu();
  if (props.privacyDemoMask && !menu.isNull) {
    showToast(t("queryPrivacyCopyBlocked"), { tone: "warn" });
    return;
  }
  if (!menu.predicate) return;
  emit("append-where", menu.predicate, menu.colName);
}

function generateGroupByQuery(): void {
  const menu = cellMenu.value;
  if (!menu) return;
  closeCellMenu();
  const table = inferSourceTable(props.currentSql) ?? "<table_name>";
  const col = menu.colName;
  const sql = `SELECT ${col}, COUNT(*) AS cnt\nFROM ${table}\nGROUP BY ${col}\nORDER BY cnt DESC\nLIMIT 50`;
  emit("open-group-by", sql, col);
}

function inspectFromMenu(event: MouseEvent): void {
  const menu = cellMenu.value;
  if (!menu) return;
  const { rowIndex, colIndex } = menu;
  closeCellMenu();
  emit("open-cell-popover", event, rowIndex, colIndex);
}

function onDocClick(event: MouseEvent): void {
  if (!cellMenu.value) return;
  const target = event.target as Node | null;
  if (cellMenuRef.value && target && !cellMenuRef.value.contains(target)) {
    closeCellMenu();
  }
}

function bindDocListeners(): void {
  if (docClickBound) return;
  window.addEventListener("click", onDocClick);
  docClickBound = true;
}

function unbindDocListeners(): void {
  if (!docClickBound) return;
  window.removeEventListener("click", onDocClick);
  docClickBound = false;
}

registerDismissable({
  active: () => cellMenu.value !== null,
  priority: 55,
  onDismiss: () => {
    closeCellMenu();
  },
});

onMounted(() => {
  bindDocListeners();
});

onActivated(() => {
  bindDocListeners();
});

onDeactivated(() => {
  unbindDocListeners();
  onColResizeEnd();
  closeCellMenu();
});

onBeforeUnmount(() => {
  unbindDocListeners();
  onColResizeEnd();
  closeCellMenu();
});
</script>

<template>
  <div ref="scrollEl" class="table-wrap query-result-table" @scroll="emit('grid-scroll', $event)">
    <table v-if="hasResult" class="precision-table">
      <thead>
        <tr>
          <th
            v-for="colIndex in visibleColumnIndices"
            :key="`${colIndex}-${columns[colIndex]?.name}`"
            class="query-sort-th"
            :class="{ 'is-col-pinned': isColPinned(colIndex) }"
            :style="thStyle(colIndex)"
          >
            <div class="query-th-inner">
              <button type="button" class="query-sort-btn" @click="emit('toggle-sort', colIndex)">
                <span class="mono">{{ columns[colIndex]?.name }}</span>
                <span class="section-note"> {{ columns[colIndex]?.data_type }}</span>
                <Icon v-if="sortCol === colIndex && sortDir === 'asc'" name="chevronUp" :size="11" />
                <Icon v-else-if="sortCol === colIndex && sortDir === 'desc'" name="chevronDown" :size="11" />
              </button>
              <button
                type="button"
                class="query-col-pin-btn"
                :class="{ active: isColPinned(colIndex) }"
                :title="isColPinned(colIndex) ? t('queryUnpinCol') : t('queryPinCol')"
                :aria-label="isColPinned(colIndex) ? t('queryUnpinCol') : t('queryPinCol')"
                @click.stop="emit('toggle-pin', colIndex)"
              >
                <Icon name="lock" :size="10" />
              </button>
              <button
                type="button"
                class="query-col-profile-btn"
                :class="{ active: profileCol === colIndex }"
                :title="t('queryProfileBtnTitle')"
                :aria-label="`${t('queryProfileBtnTitle')} ${columns[colIndex]?.name}`"
                @click.stop="emit('toggle-profile', colIndex)"
              >
                <Icon name="barChart" :size="11" />
              </button>
            </div>
            <span
              class="query-col-resize-handle"
              @mousedown.stop.prevent="startColResize(colIndex, $event)"
              @dblclick.stop="resetColWidth(colIndex)"
              @click.stop
            />
          </th>
        </tr>
      </thead>
      <tbody>
        <tr v-if="topPad > 0" aria-hidden="true">
          <td :colspan="visibleColumnIndices.length || 1" :style="{ height: `${topPad}px`, padding: 0, border: 0 }"></td>
        </tr>
        <tr
          v-for="vRow in virtualItems"
          :key="vRow.item.origIndex"
          class="clickable-row"
          :class="{
            'is-selected': inspectedRowIndex === vRow.item.origIndex,
            'is-diff-added': snapshotDiff.active && snapshotDiff.addedRows.has(vRow.item.origIndex),
          }"
          @click="emit('open-row', vRow.item.origIndex)"
        >
          <td
            v-for="cellIndex in visibleColumnIndices"
            :key="cellIndex"
            class="mono tabular query-cell-td"
            :class="{
              'cell-null': isNullCell(vRow.item.row[cellIndex]),
              'is-col-pinned': isColPinned(cellIndex),
              'is-diff-changed': snapshotDiff.active && snapshotDiff.changedCells.has(`${vRow.item.origIndex}:${cellIndex}`),
            }"
            :style="thStyle(cellIndex)"
            @dblclick.stop="emit('open-cell-popover', $event, vRow.item.origIndex, cellIndex)"
            @contextmenu.prevent.stop="openCellMenu($event, vRow.item.row, vRow.item.origIndex, cellIndex)"
          >
            <span class="query-cell-inner">
              <span class="query-cell-text">{{ displayCell(vRow.item.row[cellIndex], columns[cellIndex]?.name) }}</span>
              <button
                type="button"
                class="query-cell-inspect-btn"
                :title="qText('查看单元格 / 快捷菜单', 'Inspect cell / actions')"
                :aria-label="qText('单元格操作', 'Cell actions')"
                @click.stop="openCellMenu($event, vRow.item.row, vRow.item.origIndex, cellIndex)"
              >
                <Icon name="view" :size="10" />
              </button>
            </span>
          </td>
        </tr>
        <tr v-if="bottomPad > 0" aria-hidden="true">
          <td :colspan="visibleColumnIndices.length || 1" :style="{ height: `${bottomPad}px`, padding: 0, border: 0 }"></td>
        </tr>
        <tr v-if="!displayRowsCount && totalRows">
          <td :colspan="visibleColumnIndices.length || 1" class="query-result-nomatch">
            {{ t("queryResultNoMatch") }}
          </td>
        </tr>
      </tbody>
    </table>
    <div v-else class="query-result-empty">
      <span>{{ t("resultEmpty") }}</span>
    </div>

    <Teleport to="body">
      <div
        v-if="cellMenu"
        ref="cellMenuRef"
        class="row-more-menu"
        role="menu"
        :style="{
          position: 'fixed',
          left: `${cellMenu.x}px`,
          top: `${cellMenu.y}px`,
          zIndex: 1200,
          minWidth: '220px',
          background: 'var(--dc-surface, #fff)',
          border: '1px solid var(--dc-line, rgba(0,0,0,0.12))',
          borderRadius: '8px',
          boxShadow: 'var(--dc-shadow-md, 0 8px 24px rgba(0,0,0,0.14))',
          padding: '4px',
        }"
        @click.stop
      >
        <div
          class="mono"
          :style="{
            fontSize: '11px',
            color: 'var(--dc-ink-muted, #6b7280)',
            padding: '4px 8px 6px',
            borderBottom: '1px solid var(--dc-line, rgba(0,0,0,0.08))',
            marginBottom: '4px',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
            whiteSpace: 'nowrap',
          }"
        >
          {{ cellMenu.colName }} · {{ cellMenu.isNull ? "NULL" : cellMenu.dataType || "TEXT" }}
        </div>
        <button type="button" class="row-more-item" role="menuitem" @click="copyCellValue()">
          <Icon name="copy" :size="12" />
          <span>{{ qText("复制单元格值", "Copy cell value") }}</span>
        </button>
        <button
          type="button"
          class="row-more-item"
          role="menuitem"
          :disabled="!cellMenu.whereClause"
          @click="copyWhereClause()"
        >
          <Icon name="filter" :size="12" />
          <span>{{ cellMenu.isNull ? qText("复制 WHERE ... IS NULL", "Copy WHERE ... IS NULL") : qText("复制 WHERE col = ...", "Copy WHERE col = ...") }}</span>
        </button>
        <button
          type="button"
          class="row-more-item"
          role="menuitem"
          :disabled="!cellMenu.predicate"
          @click="appendWhereToSql()"
        >
          <Icon name="plus" :size="12" />
          <span>{{ qText("追加 WHERE 筛选到 SQL", "Append WHERE to SQL") }}</span>
        </button>
        <button type="button" class="row-more-item" role="menuitem" @click="generateGroupByQuery()">
          <Icon name="barChart" :size="12" />
          <span>{{ qText("生成 GROUP BY 分布查询", "Generate GROUP BY query") }}</span>
        </button>
        <button type="button" class="row-more-item" role="menuitem" @click="inspectFromMenu($event)">
          <Icon name="view" :size="12" />
          <span>{{ qText("查看完整值 / JSON", "Inspect value / JSON") }}</span>
        </button>
      </div>
    </Teleport>
  </div>
</template>

<style scoped>
.query-col-resize-handle {
  position: absolute;
  top: 0;
  right: 0;
  width: 5px;
  height: 100%;
  cursor: col-resize;
  user-select: none;
}
.query-col-resize-handle:hover {
  background: var(--dc-accent-line);
}
</style>
