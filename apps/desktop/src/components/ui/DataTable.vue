<script setup lang="ts" generic="T extends Record<string, unknown>">
import { computed } from "vue";
import VirtualTable from "./VirtualTable.vue";

const props = defineProps<{
  rows: T[];
  columns: { key: string; label: string; width?: string; mono?: boolean }[];
  selectedKey: string | null;
  rowKey: (row: T) => string;
  busy?: boolean;
  emptyTitle?: string;
  emptyDetail?: string;
  total?: number;
  loadMore?: () => void;
}>();

const emit = defineEmits<{ select: [row: T] }>();

function cell(row: T, key: string): unknown {
  return row[key];
}

const VIRTUAL_THRESHOLD = 40;

const virtual = computed(() => Boolean(props.loadMore) && props.rows.length > VIRTUAL_THRESHOLD);

const gridColumns = computed(() => props.columns.map((column) => column.width ?? "1fr").join(" "));

function onRange(start: number, end: number): void {
  const total = props.total ?? props.rows.length;
  if (end >= props.rows.length - 10 && props.rows.length < total) props.loadMore?.();
}
</script>

<template>
  <div v-if="busy" class="loading-state" role="status"><span class="spinner"></span>正在载入数据…</div>
  <div v-else-if="!rows.length" class="empty-state">
    <strong>{{ emptyTitle ?? "没有数据" }}</strong>
    <p>{{ emptyDetail ?? "调整筛选条件，或先执行一次读取。" }}</p>
  </div>
  <div v-else-if="virtual" class="table-wrap">
    <div class="data-grid-head" :style="{ gridTemplateColumns: gridColumns }">
      <span v-for="column in columns" :key="column.key">{{ column.label }}</span>
    </div>
    <VirtualTable
      :rows="rows"
      :total="total ?? rows.length"
      :row-key="rowKey"
      :row-height="36"
      :height="520"
      @select="emit('select', $event)"
      @range="onRange"
    >
      <template #default="{ row }">
        <div
          class="data-grid-row"
          :class="{ selected: selectedKey === rowKey(row) }"
          :style="{ gridTemplateColumns: gridColumns }"
          tabindex="0"
          @keydown.enter="emit('select', row)"
          @keydown.space.prevent="emit('select', row)"
        >
          <span
            v-for="column in columns"
            :key="column.key"
            class="data-grid-cell"
            :class="{ 'cell-id': column.mono }"
            :title="String(cell(row, column.key) ?? '')"
          >
            <slot :name="column.key" :row="row" :value="cell(row, column.key)">{{ cell(row, column.key) ?? "-" }}</slot>
          </span>
        </div>
      </template>
    </VirtualTable>
    <div class="table-foot"><span>{{ total ?? rows.length }} 行</span><span>点击行查看右侧证据</span></div>
  </div>
  <div v-else class="table-wrap">
    <table class="data-table">
      <thead>
        <tr>
          <th v-for="column in columns" :key="column.key" :style="column.width ? { width: column.width } : undefined">
            {{ column.label }}
          </th>
        </tr>
      </thead>
      <tbody>
        <tr
          v-for="row in rows"
          :key="rowKey(row)"
          :class="{ selected: selectedKey === rowKey(row) }"
          tabindex="0"
          @click="emit('select', row)"
          @keydown.enter="emit('select', row)"
          @keydown.space.prevent="emit('select', row)"
        >
          <td
            v-for="column in columns"
            :key="column.key"
            :class="{ 'cell-id': column.mono }"
            :title="String(cell(row, column.key) ?? '')"
          >
            <slot :name="column.key" :row="row" :value="cell(row, column.key)">
              {{ cell(row, column.key) ?? "-" }}
            </slot>
          </td>
        </tr>
      </tbody>
    </table>
    <div class="table-foot"><span>{{ rows.length }} 行</span><span>点击行查看右侧证据</span></div>
  </div>
</template>
