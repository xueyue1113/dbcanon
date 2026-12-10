<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { registryPage } from "../../data/registry";
import { buildGroups, type DictModel, type MappingRowLike } from "../../lib/dictionary";
import type { RegistryRow } from "../../data/registry";
import DictionaryPage from "./DictionaryPage.vue";
import AskPage from "./AskPage.vue";

const props = defineProps<{ workbench: any }>();

const views = props.workbench.registryView;
const model = ref<DictModel | null>(null);
const indexLoading = ref(false);
const indexError = ref("");
const indexLoaded = ref(0);
const indexTotal = ref(0);

const projectRoot = computed(() => String(props.workbench.form.project_root ?? "").trim());

function toRowLike(row: RegistryRow): MappingRowLike {
  return {
    table: row.table ?? "",
    column: row.column ?? "",
    concept_id: row.concept_id ?? null,
    status: row.status ?? null,
    confidence: row.confidence ?? null,
    evidence: row.evidence ?? [],
  };
}

async function fetchConflictNames(root: string): Promise<Set<string>> {
  const names = new Set<string>();
  try {
    const first = await registryPage({ project_root: root, view: "issues", offset: 0, limit: 500 });
    const total = first.total;
    for (const row of first.rows) collectConflictName(row, names);
    let offset = first.rows.length;
    while (offset < total) {
      const page = await registryPage({ project_root: root, view: "issues", offset, limit: 500 });
      for (const row of page.rows) collectConflictName(row, names);
      offset += page.rows.length;
    }
  } catch {
    return names;
  }
  return names;
}

function collectConflictName(row: RegistryRow, names: Set<string>): void {
  const summary = row.evidence?.[0]?.summary ?? "";
  const match = /字段名\s*([A-Za-z0-9_]+)/.exec(summary);
  if (match) names.add(match[1].toLowerCase());
}

async function loadIndex(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    model.value = null;
    indexError.value = "";
    return;
  }
  indexLoading.value = true;
  indexError.value = "";
  model.value = null;
  void views.loadSummary();
  try {
    const PAGE = 500;
    const first = await registryPage({ project_root: root, view: "mappings", offset: 0, limit: PAGE });
    indexTotal.value = first.total;
    const rows: MappingRowLike[] = first.rows.map(toRowLike);
    indexLoaded.value = rows.length;
    let offset = first.rows.length;
    while (offset < first.total) {
      const starts: number[] = [];
      for (let i = 0; i < 6 && offset < first.total; i += 1) {
        starts.push(offset);
        offset += PAGE;
      }
      const pages = await Promise.all(
        starts.map((start) => registryPage({ project_root: root, view: "mappings", offset: start, limit: PAGE })),
      );
      for (const page of pages) {
        for (const row of page.rows) rows.push(toRowLike(row));
        indexLoaded.value = rows.length;
      }
    }
    const conflictNames = await fetchConflictNames(root);
    model.value = buildGroups(rows, conflictNames);
  } catch {
    indexError.value = "读取数据字典没有成功。请检查连接后重试，数据不会因此被改动。";
    model.value = null;
  } finally {
    indexLoading.value = false;
  }
}

watch(projectRoot, () => void loadIndex(), { immediate: true });

const progress = computed(() => {
  const summary = views.summary.value;
  const total = summary?.total_fields ?? model.value?.totals.fields ?? 0;
  const confirmed = summary?.confirmed ?? 0;
  const percent = total ? Math.round((confirmed / total) * 100) : 0;
  return { confirmed, total, percent };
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
  const parts = label.split(/[\/]/).filter(Boolean);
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

        <div class="canon-progress" :title="`已确认 ${progress.confirmed} / 总字段 ${progress.total}`">
          <span class="canon-progress-text">已确认 <b>{{ progress.confirmed }}</b> / 总字段 {{ progress.total }}</span>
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
        <DictionaryPage
          v-if="activePage === 'dictionary'"
          :workbench="workbench"
          :model="model"
          :loading="indexLoading"
          :loaded="indexLoaded"
          :total="indexTotal"
          :error="indexError"
          :retry="loadIndex"
        />
        <AskPage v-else-if="activePage === 'ask'" :workbench="workbench" :model="model" :initial-question="question" />
      </div>
    </div>
  </div>
</template>
