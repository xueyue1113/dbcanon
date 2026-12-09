<script setup lang="ts">
import { ref } from "vue";
import type { QueryResultView } from "../../types";

const props = defineProps<{
  result: QueryResultView | null;
  selectedRow: number | null;
  cellText: (value: unknown) => string;
  running?: boolean;
}>();

const emit = defineEmits<{ "select-row": [index: number] }>();

const selectedCell = ref<{ row: number; col: number } | null>(null);
const copyStatus = ref("");

function kindOf(value: unknown): string {
  if (value && typeof value === "object") return (value as { kind: string }).kind;
  return "text";
}

function truncationText(reason: string): string {
  const map: Record<string, string> = {
    none: "完整",
    max_rows: "达到行数上限",
    max_bytes: "达到字节上限",
    timeout: "超时截断",
  };
  return map[reason] ?? reason;
}

function cellTitle(value: unknown): string {
  const text = props.cellText(value);
  return text.length > 200 ? text.slice(0, 200) : text;
}

function selectCell(row: number, col: number): void {
  selectedCell.value = { row, col };
}

async function writeClipboard(text: string): Promise<void> {
  if (!text) {
    copyStatus.value = "没有可复制的内容";
    return;
  }
  try {
    const clipboard = typeof navigator !== "undefined" ? navigator.clipboard : undefined;
    if (clipboard?.writeText) {
      await clipboard.writeText(text);
      copyStatus.value = "已复制";
    } else {
      copyStatus.value = "当前环境不支持剪贴板";
    }
  } catch {
    copyStatus.value = "复制失败";
  }
  window.setTimeout(() => {
    copyStatus.value = "";
  }, 1800);
}

function copyCell(): void {
  if (!props.result || !selectedCell.value) return;
  const row = props.result.rows[selectedCell.value.row];
  if (!row) return;
  void writeClipboard(props.cellText(row[selectedCell.value.col]));
}

function copyColumn(): void {
  if (!props.result || !selectedCell.value) return;
  const index = selectedCell.value.col;
  const lines = props.result.rows.map((row) => props.cellText(row[index]));
  void writeClipboard(lines.join("\n"));
}

function copyAll(): void {
  if (!props.result) return;
  const header = props.result.columns.map((column) => column.name).join("\t");
  const body = props.result.rows.map((row) => row.map((cell) => props.cellText(cell)).join("\t"));
  void writeClipboard([header, ...body].join("\n"));
}
</script>

<template>
  <div class="result-pane">
    <div v-if="running" class="query-results-hint" role="status">
      <span class="spinner"></span>
      <span>正在执行查询…</span>
    </div>
    <template v-else-if="result">
      <div class="result-meta">
        <span>{{ result.rows.length }} 行 × {{ result.columns.length }} 列</span>
        <span>{{ result.elapsed_ms }} ms</span>
        <span v-if="result.has_more">还有更多行</span>
      </div>
      <div v-if="result.truncation !== 'none'" class="truncation-banner" role="status">
        截断：{{ truncationText(result.truncation) }}，依赖完整结果的操作请谨慎使用。
      </div>
      <div class="result-toolbar">
        <button type="button" class="btn" :disabled="!selectedCell" @click="copyCell">复制单元格</button>
        <button type="button" class="btn" :disabled="!selectedCell" @click="copyColumn">复制列</button>
        <button type="button" class="btn" @click="copyAll">复制结果</button>
        <span class="copy-status">{{ copyStatus }}</span>
        <span class="copy-status">{{ selectedCell ? `已选第 ${selectedCell.row + 1} 行 · ${result.columns[selectedCell.col]?.name ?? ""}` : "点选单元格可复制" }}</span>
      </div>
      <div class="result-scroll">
        <table class="result-table" role="grid" :aria-rowcount="result.rows.length" :aria-colcount="result.columns.length">
          <thead>
            <tr>
              <th class="row-index">#</th>
              <th v-for="column in result.columns" :key="column.name">
                {{ column.name }}<span class="column-type">{{ column.data_type }}</span>
              </th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="(row, index) in result.rows"
              :key="index"
              :class="{ selected: selectedRow === index }"
              :aria-rowindex="index + 1"
              @click="emit('select-row', index)"
            >
              <td class="row-index">{{ index + 1 }}</td>
              <td
                v-for="(cell, cellIndex) in row"
                :key="cellIndex"
                :class="['cell', `cell-${kindOf(cell)}`, { 'cell-selected': selectedCell && selectedCell.row === index && selectedCell.col === cellIndex }]"
                :title="cellTitle(cell)"
                @click.stop="selectCell(index, cellIndex)"
              >{{ props.cellText(cell) }}</td>
            </tr>
          </tbody>
        </table>
      </div>
      <div class="result-statusbar">
        <span>{{ result.rows.length }} 行 × {{ result.columns.length }} 列</span>
        <span>{{ result.elapsed_ms }} ms</span>
        <span>{{ truncationText(result.truncation) }}</span>
        <span class="spacer"></span>
        <span>{{ result.has_more ? "还有更多行" : "已到末尾" }}</span>
      </div>
    </template>
    <div v-else class="query-results-hint">
      <strong>尚未执行</strong>
      <span>写一条只读 SELECT，按 Ctrl+Enter 执行。</span>
    </div>
  </div>
</template>