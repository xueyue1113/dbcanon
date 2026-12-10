<script setup lang="ts">
import DataTable from "../ui/DataTable.vue";
import FilterBar from "../ui/FilterBar.vue";
import StatusBadge from "../ui/StatusBadge.vue";
import type { FieldMapping } from "../../types";

const props = defineProps<{
  mappings: FieldMapping[];
  filtered: FieldMapping[];
  term: string;
  selectedKey: string | null;
  showConfidence: boolean;
  busy: boolean;
  totalOverride?: number;
  loadMore?: () => void;
}>();

const emit = defineEmits<{
  "update:term": [value: string];
  select: [mapping: FieldMapping];
}>();

const columns = [
  { key: "field", label: "字段", width: "34%" },
  { key: "concept", label: "概念 ID", width: "26%", mono: true },
  { key: "status", label: "状态", width: "16%" },
  { key: "confidence", label: "置信度", width: "12%" },
  { key: "evidence", label: "证据", width: "12%" },
];

function key(item: FieldMapping): string {
  return `${item.field.table}.${item.field.column}`;
}

function confidence(value: number | null): string {
  return value === null ? "-" : value.toFixed(2);
}
</script>

<template>
  <div class="card tight">
    <div class="card-head"><h3>字段映射</h3><span class="muted">每个字段属于哪个业务名词；点一行，在右侧核对并改成对的</span></div>
    <FilterBar
      :model-value="term"
      placeholder="搜索表、字段、概念或证据"
      :total="totalOverride ?? mappings.length"
      :shown="filtered.length"
      @update:model-value="emit('update:term', $event)"
    />
    <DataTable
      :rows="filtered"
      :columns="columns"
      :selected-key="selectedKey"
      :row-key="key"
      :busy="busy"
      empty-title="没有匹配的字段映射"
      @select="emit('select', $event)"
          :total="totalOverride"
      :load-more="loadMore"
    >
      <template #field="{ row }"><span class="mono">{{ row.field.table }}.{{ row.field.column }}</span></template>
      <template #concept="{ value }">{{ value ?? "未映射" }}</template>
      <template #status="{ value }"><StatusBadge :value="String(value)" /></template>
      <template #confidence="{ value }">
        <span v-if="showConfidence">{{ confidence(value as number | null) }}</span>
        <span v-else class="muted">隐藏</span>
      </template>
      <template #evidence="{ row }">{{ row.evidence.length }}</template>
    </DataTable>
  </div>
</template>
