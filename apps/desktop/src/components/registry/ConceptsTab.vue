<script setup lang="ts">
import DataTable from "../ui/DataTable.vue";
import FilterBar from "../ui/FilterBar.vue";
import StatusBadge from "../ui/StatusBadge.vue";
import type { Concept } from "../../types";

const props = defineProps<{
  concepts: Concept[];
  filtered: Concept[];
  term: string;
  selectedId: string | null;
  showConfidence: boolean;
  busy: boolean;
  totalOverride?: number;
  loadMore?: () => void;
}>();

const emit = defineEmits<{
  "update:term": [value: string];
  select: [concept: Concept];
}>();

const columns = [
  { key: "name", label: "名称", width: "26%" },
  { key: "id", label: "ID", width: "22%", mono: true },
  { key: "kind", label: "类型", width: "14%" },
  { key: "entity", label: "实体", width: "16%" },
  { key: "status", label: "状态", width: "12%" },
  { key: "confidence", label: "置信度", width: "10%" },
];

function confidence(value: number | null): string {
  return value === null ? "-" : value.toFixed(2);
}
</script>

<template>
  <div class="card tight">
    <div class="card-head"><h3>概念清单</h3><span class="muted">系统归纳出的业务名词，每个代表一类业务含义</span></div>
    <FilterBar
      :model-value="term"
      placeholder="搜索名称、ID、类型或实体"
      :total="totalOverride ?? concepts.length"
      :shown="filtered.length"
      @update:model-value="emit('update:term', $event)"
    />
    <DataTable
      :rows="filtered"
      :columns="columns"
      :selected-key="selectedId"
      :row-key="(row) => row.key"
      :total="totalOverride"
      :load-more="loadMore"
      :busy="busy"
      empty-title="没有匹配的概念"
      @select="emit('select', $event)"
    >
      <template #id="{ value }"><span class="mono">{{ value }}</span></template>
      <template #status="{ value }"><StatusBadge :value="String(value)" /></template>
      <template #confidence="{ value }">
        <span v-if="showConfidence">{{ confidence(value as number | null) }}</span>
        <span v-else class="muted">隐藏</span>
      </template>
    </DataTable>
  </div>
</template>
