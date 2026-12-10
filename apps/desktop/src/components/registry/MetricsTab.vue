<script setup lang="ts">
import DataTable from "../ui/DataTable.vue";
import FilterBar from "../ui/FilterBar.vue";
import StatusBadge from "../ui/StatusBadge.vue";
import type { Metric } from "../../types";

const props = defineProps<{
  metrics: Metric[];
  filtered: Metric[];
  term: string;
  selectedId: string | null;
  showConfidence: boolean;
  busy: boolean;
  totalOverride?: number;
  loadMore?: () => void;
}>();

const emit = defineEmits<{
  "update:term": [value: string];
  select: [metric: Metric];
}>();

const columns = [
  { key: "name", label: "名称", width: "22%" },
  { key: "expression", label: "表达式", width: "34%", mono: true },
  { key: "sources", label: "来源", width: "22%" },
  { key: "status", label: "状态", width: "12%" },
  { key: "confidence", label: "置信度", width: "10%" },
];

function confidence(value: number | null): string {
  return value === null ? "-" : value.toFixed(2);
}
</script>

<template>
  <div class="card tight">
    <div class="card-head"><h3>指标</h3><span class="muted">系统识别出的指标口径（怎么算、来自哪张表）</span></div>
    <FilterBar
      :model-value="term"
      placeholder="搜索名称、表达式或来源"
      :total="totalOverride ?? metrics.length"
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
      empty-title="本次读取未生成指标"
      @select="emit('select', $event)"
    >
      <template #sources="{ value }">{{ (value as string[]).join("、") || "-" }}</template>
      <template #status="{ value }"><StatusBadge :value="String(value)" /></template>
      <template #confidence="{ value }">
        <span v-if="showConfidence">{{ confidence(value as number | null) }}</span>
        <span v-else class="muted">隐藏</span>
      </template>
    </DataTable>
  </div>
</template>
