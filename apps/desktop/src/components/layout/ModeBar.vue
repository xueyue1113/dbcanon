<script setup lang="ts">
import { computed } from "vue";
import type { WorkbenchMode, WorkbenchTab } from "../../types";
import { translate, type UiLang } from "../../lib/i18n";

const props = defineProps<{
  active: WorkbenchTab;
  counts: Partial<Record<WorkbenchTab, number>>;
  lang?: UiLang;
}>();

const emit = defineEmits<{
  "select-mode": [mode: WorkbenchMode];
  "select-tab": [tab: WorkbenchTab];
  "toggle-lang": [];
}>();

const currentLang = computed<UiLang>(() => props.lang ?? "en");
const t = (key: string) => translate(currentLang.value, key);

const modes = computed<{ id: WorkbenchMode; label: string }[]>(() => [
  { id: "assets", label: t("mode.context") },
  { id: "semantic", label: t("mode.triage") },
  { id: "query", label: t("mode.query") },
  { id: "settings", label: t("mode.settings") },
]);

const semanticTabs = computed<{ id: WorkbenchTab; label: string }[]>(() => [
  { id: "triage", label: t("sub.triage") },
  { id: "overview", label: t("sub.overview") },
  { id: "concepts", label: t("sub.concepts") },
  { id: "mappings", label: t("sub.mappings") },
  { id: "metrics", label: t("sub.metrics") },
  { id: "issues", label: t("sub.issues") },
]);

const activeMode = computed<WorkbenchMode>(() => {
  if (props.active === "query") return "query";
  if (props.active === "assets" || props.active === "export") return "assets";
  if (props.active === "settings" || props.active === "drivers") return "settings";
  return "semantic";
});
</script>

<template>
  <nav class="modebar" aria-label="Primary navigation">
    <div class="modebar-modes" role="tablist" aria-label="Workspaces">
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
        <span v-if="mode.id === 'semantic' && counts.issues !== undefined && counts.issues > 0" class="mode-count">{{ counts.issues }}</span>
      </button>
    </div>
    <div v-if="activeMode === 'semantic'" class="mode-subtabs" role="tablist" aria-label="Triage and Catalog sections">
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
        class="mode-action lang-pill"
        :title="t('settings.lang')"
        @click="emit('toggle-lang')"
      >
        {{ currentLang === "en" ? "EN / 中文" : "中文 / EN" }}
      </button>
      <button
        type="button"
        class="mode-action"
        :aria-current="active === 'export' ? 'page' : undefined"
        @click="emit('select-tab', 'export')"
      >
        {{ t("mode.export") }}
      </button>
    </div>
  </nav>
</template>
