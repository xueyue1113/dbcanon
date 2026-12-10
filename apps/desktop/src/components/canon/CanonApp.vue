<script setup lang="ts">
import { computed, ref } from "vue";
import { buildDictionary } from "../../lib/dictionary";
import DictionaryPage from "./DictionaryPage.vue";
import AskPage from "./AskPage.vue";

const props = defineProps<{ workbench: any }>();

const model = computed(() => buildDictionary(props.workbench.registry.value));
const progress = computed(() => {
  const totals = model.value.totals;
  const noneFields = model.value.facets.find((item) => item.key === "none")?.fieldCount ?? 0;
  const withBasis = totals.fields - noneFields;
  const percent = totals.fields ? Math.round((withBasis / totals.fields) * 100) : 0;
  return { withBasis, total: totals.fields, percent };
});

const askDraft = ref("");
const question = ref("");

const PAGES = [
  { key: "dictionary", label: "数据字典/口径", hint: "目录 · 口径 · 依据" },
  { key: "ask", label: "提问", hint: "问一句，答或诚实说不确定" },
  { key: "assets", label: "发布", hint: "生成与发布说明书" },
  { key: "triage", label: "保鲜", hint: "扫描变化，保持新鲜" },
  { key: "settings", label: "设置", hint: "连接、主题与偏好" },
];

const GROUP: Record<string, string[]> = {
  dictionary: ["dictionary"],
  ask: ["ask"],
  assets: ["assets", "export"],
  triage: ["triage", "overview"],
  settings: ["settings", "drivers"],
};

const activePage = computed(() => {
  const tab = props.workbench.activeTab.value;
  for (const page of PAGES) {
    if (GROUP[page.key].includes(tab)) return page.key;
  }
  return "dictionary";
});

function go(key: string): void {
  props.workbench.setTab(key);
}

function submitAsk(): void {
  const text = askDraft.value.trim();
  if (!text) return;
  question.value = text;
  askDraft.value = "";
  props.workbench.setTab("ask");
}

const theme = computed(() => props.workbench.theme.value);

function toggleTheme(): void {
  props.workbench.updateSettings({ theme: theme.value === "dark" ? "light" : "dark" });
}

const projectName = computed(() => {
  const label = String(props.workbench.projectLabel.value || "").trim();
  if (!label || label === "未选择项目") return "未选择项目";
  const parts = label.split(/[\\/]/).filter(Boolean);
  return parts.length ? parts[parts.length - 1] : label;
});

const connected = computed(() => props.workbench.isLive.value);
</script>

<template>
  <div class="canon-app">
    <nav class="canon-rail" aria-label="主导航">
      <div class="canon-brand" title="dbcanon">
        <span class="canon-brand-mark">db</span>
      </div>
      <div class="canon-rail-items">
        <button
          v-for="page in PAGES"
          :key="page.key"
          type="button"
          class="canon-rail-item"
          :class="{ on: activePage === page.key }"
          :aria-current="activePage === page.key ? 'page' : undefined"
          @click="go(page.key)"
        >
          <span class="canon-rail-label">{{ page.label }}</span>
        </button>
      </div>
      <div class="canon-rail-foot">
        <button type="button" class="canon-rail-icon" :title="theme === 'dark' ? '切换浅色' : '切换深色'" :aria-label="theme === 'dark' ? '切换浅色' : '切换深色'" @click="toggleTheme">
          {{ theme === "dark" ? "☀" : "☾" }}
        </button>
      </div>
    </nav>

    <div class="canon-main">
      <header class="canon-topbar">
        <div class="canon-project">
          <span class="canon-project-name">{{ projectName }}</span>
          <span class="canon-conn" :class="{ live: connected }">
            <span class="canon-conn-dot" aria-hidden="true"></span>
            {{ connected ? "已连接" : "未连接" }}
          </span>
        </div>

        <div class="canon-progress" :title="`有依据 ${progress.withBasis} / ${progress.total}`">
          <span class="canon-progress-text">有依据 <b>{{ progress.withBasis }}</b> / {{ progress.total }}</span>
          <span class="canon-progress-bar" aria-hidden="true"><i :style="{ width: progress.percent + '%' }"></i></span>
        </div>

        <form class="canon-ask" @submit.prevent="submitAsk">
          <input v-model="askDraft" type="text" class="canon-ask-input" placeholder="问一句，例如：会员编码是什么意思" aria-label="提问" />
          <button type="submit" class="canon-ask-btn" :disabled="!askDraft.trim()">问</button>
        </form>

        <div class="canon-top-actions">
          <button type="button" class="canon-btn" @click="workbench.openConnectionDialog()">连接</button>
        </div>
      </header>

      <div class="canon-content">
        <DictionaryPage v-if="activePage === 'dictionary'" :workbench="workbench" :model="model" />
        <AskPage v-else-if="activePage === 'ask'" :workbench="workbench" :model="model" :initial-question="question" />
      </div>
    </div>
  </div>
</template>
