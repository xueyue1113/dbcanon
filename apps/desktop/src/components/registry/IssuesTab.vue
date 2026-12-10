<script setup lang="ts">
import DataTable from "../ui/DataTable.vue";
import FilterBar from "../ui/FilterBar.vue";
import StatusBadge from "../ui/StatusBadge.vue";
import type { Issue } from "../../types";

const props = defineProps<{
  issues: Issue[];
  filtered: Issue[];
  term: string;
  selectedId: string | null;
  busy: boolean;
  totalOverride?: number;
  loadMore?: () => void;
}>();

const emit = defineEmits<{
  "update:term": [value: string];
  select: [issue: Issue];
}>();

const columns = [
  { key: "kind", label: "问题", width: "30%" },
  { key: "severity", label: "严重度", width: "14%" },
  { key: "status", label: "状态", width: "16%" },
  { key: "source", label: "来源", width: "20%" },
  { key: "evidence", label: "证据", width: "20%" },
];
</script>

<template>
  <div class="card tight">
    <div class="card-head"><h3>问题清单</h3><span class="muted">系统发现的口径冲突等问题，严重的排在前面</span></div>
    <FilterBar
      :model-value="term"
      placeholder="搜索问题、严重度或证据"
      :total="totalOverride ?? issues.length"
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
      empty-title="没有匹配的问题"
      @select="emit('select', $event)"
    >
      <template #severity="{ value }"><StatusBadge :value="String(value)" /></template>
      <template #status="{ value }"><StatusBadge :value="String(value)" /></template>
      <template #source="{ value }">{{ value ?? "core" }}</template>
      <template #evidence="{ row }">{{ row.evidence.length }}</template>
    </DataTable>
  </div>
</template>
