<script setup lang="ts">
import { computed } from "vue";
import type { WorkbenchMode, WorkbenchTab } from "../../types";

const props = defineProps<{
  active: WorkbenchTab;
  counts: Partial<Record<WorkbenchTab, number>>;
}>();

const emit = defineEmits<{
  "select-mode": [mode: WorkbenchMode];
  "select-tab": [tab: WorkbenchTab];
}>();

const modes: { id: WorkbenchMode; label: string }[] = [
  { id: "query", label: "查询" },
  { id: "assets", label: "数字资产" },
  { id: "semantic", label: "语义治理" },
  { id: "settings", label: "设置" },
];

const semanticTabs: { id: WorkbenchTab; label: string }[] = [
  { id: "triage", label: "治理" },
  { id: "overview", label: "概览" },
  { id: "concepts", label: "概念" },
  { id: "mappings", label: "字段映射" },
  { id: "metrics", label: "指标" },
  { id: "issues", label: "问题" },
];

const activeMode = computed<WorkbenchMode>(() => {
  if (props.active === "query") return "query";
  if (props.active === "assets" || props.active === "export") return "assets";
  if (props.active === "settings" || props.active === "drivers") return "settings";
  return "semantic";
});
</script>

<template>
  <nav class="modebar" aria-label="主导航">
    <div class="modebar-modes" role="tablist" aria-label="工作区">
      <button
        v-for="mode in modes"
        :key="mode.id"
        type="button"
        role="tab"
        class="mode-btn"
        :aria-current="activeMode === mode.id ? 'page' : undefined"
        :aria-selected="activeMode === mode.id"
        @click="emit('select-mode', mode.id)"
      >
        {{ mode.label }}
        <span v-if="mode.id === 'semantic' && counts.issues !== undefined" class="mode-count">{{ counts.issues }}</span>
      </button>
    </div>
    <div v-if="activeMode === 'semantic'" class="mode-subtabs" role="tablist" aria-label="语义治理分区">
      <button
        v-for="tab in semanticTabs"
        :key="tab.id"
        type="button"
        role="tab"
        class="subtab"
        :aria-selected="active === tab.id"
        @click="emit('select-tab', tab.id)"
      >
        {{ tab.label }}
      </button>
    </div>
    <div v-else class="mode-subtabs"></div>
    <div class="modebar-actions">
      <button
        type="button"
        class="mode-action"
        :aria-current="active === 'export' ? 'page' : undefined"
        @click="emit('select-tab', 'export')"
      >
        报告导出
      </button>
    </div>
  </nav>
</template>