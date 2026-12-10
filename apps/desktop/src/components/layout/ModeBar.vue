<script setup lang="ts">
import { computed } from "vue";
import type { WorkbenchTab } from "../../types";
import { translate, type UiLang } from "../../lib/i18n";

const props = defineProps<{
  active: WorkbenchTab;
  counts: Partial<Record<WorkbenchTab, number>>;
  lang?: UiLang;
  connectionLabel?: string;
  search?: string;
  status?: string;
  busy?: boolean;
  canLoad?: boolean;
  aiOpen?: boolean;
}>();

const emit = defineEmits<{
  "select-tab": [tab: WorkbenchTab];
  query: [];
  "toggle-lang": [];
  "update:search": [value: string];
  load: [];
  scan: [];
  demo: [];
  "toggle-ai": [];
}>();

const currentLang = computed<UiLang>(() => props.lang ?? "en");
const t = (key: string) => translate(currentLang.value, key);

const GOVERNANCE_TABS: WorkbenchTab[] = ["triage", "concepts", "mappings", "metrics", "issues"];

const inGovernance = computed(() => GOVERNANCE_TABS.includes(props.active));

const semanticTabs = computed<{ id: WorkbenchTab; label: string }[]>(() => [
  { id: "triage", label: t("sub.triage") },
  { id: "concepts", label: t("sub.concepts") },
  { id: "mappings", label: t("sub.mappings") },
  { id: "metrics", label: t("sub.metrics") },
  { id: "issues", label: t("sub.issues") },
]);

const viewLabel = computed(() => {
  const map: Record<string, string> = {
    triage: t("gov.title"),
    overview: t("today.title"),
    concepts: t("sub.concepts"),
    mappings: t("sub.mappings"),
    metrics: t("sub.metrics"),
    issues: t("sub.issues"),
    assets: t("nav.assets"),
    export: t("mode.export"),
    settings: t("mode.settings"),
    drivers: t("mode.settings"),
    query: t("mode.query"),
  };
  return map[props.active] ?? t("today.title");
});

const scanLabel = computed(() => (props.busy ? t("toolbar.scanning") : t("toolbar.scan")));

function onSearch(event: Event): void {
  emit("update:search", (event.target as HTMLInputElement).value);
}
</script>

<template>
  <nav class="wb-top" :class="{ 'wb-top--gov': inGovernance }" aria-label="Primary navigation">
    <div class="wb-top-crumb">
      <span>{{ connectionLabel || "dbcanon" }}</span>
      <i>/</i>
      <b>{{ viewLabel }}</b>
      <span v-if="status" class="wb-status" :data-state="status">{{ status }}</span>
    </div>

    <div v-if="inGovernance" class="wb-subtabs" role="tablist" aria-label="Governance sections">
      <button
        v-for="tab in semanticTabs"
        :key="tab.id"
        type="button"
        role="tab"
        class="wb-subtab"
        :class="{ on: active === tab.id }"
        :aria-selected="active === tab.id"
        @click="emit('select-tab', tab.id)"
      >
        {{ tab.label }}
      </button>
      <button type="button" class="wb-subtab back" @click="emit('select-tab', 'overview')">
        ← {{ t("nav.backToday") }}
      </button>
    </div>
    <div v-else class="wb-subtabs"></div>

    <label class="wb-search">
      <svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4">
        <circle cx="7" cy="7" r="4.6" /><path d="M10.5 10.5 14 14" />
      </svg>
      <input type="text" :value="search ?? ''" :placeholder="t('gov.search')" @input="onSearch" />
    </label>

    <div class="wb-top-actions">
      <button type="button" class="wb-act" :class="{ on: active === 'query' }" @click="emit('query')">
        {{ t("sidebar.queryBtn") }}
      </button>
      <button type="button" class="wb-act" :class="{ on: active === 'export' }" @click="emit('select-tab', 'export')">
        {{ t("mode.export") }}
      </button>
      <button type="button" class="wb-act lang-pill" :title="t('settings.lang')" @click="emit('toggle-lang')">
        {{ currentLang === "en" ? "EN / 中文" : "中文 / EN" }}
      </button>
      <span class="wb-sep" aria-hidden="true"></span>
      <button type="button" class="wb-act ai-toggle" :aria-pressed="aiOpen" @click="emit('toggle-ai')">
        {{ t("toolbar.ai") }}
      </button>
      <button type="button" class="wb-act" :disabled="busy" @click="emit('demo')">
        {{ t("toolbar.demo") }}
      </button>
      <button type="button" class="wb-act" :disabled="!canLoad || busy" @click="emit('load')">
        {{ t("toolbar.load") }}
      </button>
      <button type="button" class="wb-act primary" :disabled="busy" @click="emit('scan')">
        {{ scanLabel }}
      </button>
    </div>
  </nav>
</template>