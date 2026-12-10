<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import DictionaryPage from "./DictionaryPage.vue";
import AskPage from "./AskPage.vue";
import PublishPage from "./PublishPage.vue";
import FreshPage from "./FreshPage.vue";
import SettingsPage from "./SettingsPage.vue";
import QueryWorkbench from "../query/QueryWorkbench.vue";
import EvidenceInspector from "../evidence/EvidenceInspector.vue";

const props = defineProps<{ workbench: any }>();

const views = props.workbench.registryView;
const askDraft = ref("");
const question = ref("");

const PAGES = [
  { key: "dictionary", label: "数据字典/口径" },
  { key: "ask", label: "提问" },
  { key: "publish", label: "发布" },
  { key: "fresh", label: "保鲜" },
  { key: "settings", label: "设置" },
];

const GROUP: Record<string, string[]> = {
  dictionary: ["dictionary"],
  ask: ["ask"],
  publish: ["publish", "assets", "export"],
  fresh: ["fresh", "overview", "triage"],
  settings: ["settings", "drivers"],
};

const activePage = computed(() => {
  const tab = props.workbench.activeTab.value;
  for (const page of PAGES) {
    if (GROUP[page.key].includes(tab)) return page.key;
  }
  return "dictionary";
});

const queryOpen = computed(() => props.workbench.activeTab.value === "query");
const busy = computed(() => props.workbench.busy.value !== null);
const theme = computed(() => props.workbench.theme.value);
const connected = computed(() => props.workbench.isLive.value);
const progress = computed(() => {
  const summary = views.summary.value;
  const total = summary?.total_fields ?? 0;
  const confirmed = summary?.confirmed ?? 0;
  const percent = total ? Math.round((confirmed / total) * 100) : 0;
  return { confirmed, total, percent };
});

const progressTitle = computed(() => `已确认字段 ${progress.confirmed} / 总字段 ${progress.total}（分面「已确认」按整组计）`);

const projectName = computed(() => {
  const label = String(props.workbench.projectLabel.value || "").trim();
  if (!label || label === "未选择项目") return "未选择项目";
  const parts = label.split(/[\/]/).filter(Boolean);
  return parts.length ? parts[parts.length - 1] : label;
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

function toggleTheme(): void {
  props.workbench.updateSettings({ theme: theme.value === "dark" ? "light" : "dark" });
}

function closeQuery(): void {
  props.workbench.setTab("dictionary");
}

onMounted(() => {
  if (props.workbench.form.project_root.trim() && !props.workbench.isLive.value) {
    void props.workbench.runLoad(true);
  }
});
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

        <div class="canon-progress" :title="progressTitle">
          <span class="canon-progress-text">已确认字段 <b>{{ progress.confirmed }}</b> / 总字段 {{ progress.total }}</span>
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

      <div v-if="workbench.error.value" class="error-banner" role="alert">
        <span>{{ workbench.error.value }}</span>
        <button type="button" class="btn link" @click="workbench.error.value = ''">关闭</button>
      </div>

      <div class="canon-content">
        <DictionaryPage v-if="activePage === 'dictionary' || queryOpen" :workbench="workbench" />
        <AskPage v-else-if="activePage === 'ask'" :workbench="workbench" :initial-question="question" />
        <PublishPage v-else-if="activePage === 'publish'" :workbench="workbench" />
        <FreshPage v-else-if="activePage === 'fresh'" :workbench="workbench" />
        <SettingsPage v-else-if="activePage === 'settings'" :workbench="workbench" />
      </div>
    </div>

    <div v-if="queryOpen" class="canon-drawer" role="dialog" aria-label="只读查询">
      <div class="canon-drawer-head">
        <b>只读查询</b>
        <span v-if="workbench.verifyNotice.value" class="canon-note">{{ workbench.verifyNotice.value }}</span>
        <button type="button" class="canon-btn" @click="closeQuery">收起</button>
      </div>
      <div class="canon-drawer-body">
        <QueryWorkbench :session="workbench.querySession" :project-root="workbench.form.project_root">
          <template #evidence>
            <EvidenceInspector
              :model="workbench.inspector.value"
              :concepts="workbench.concepts.value.map((item) => ({ id: item.id, name: item.name }))"
              :draft="workbench.confirmDraft.value"
              :confirm-target="workbench.confirmTarget.value"
              :busy="busy"
              :show-confidence="workbench.settings.value.showConfidence"
              @update:draft="workbench.confirmDraft.value = $event"
              @request-confirm="workbench.beginConfirm($event.table, $event.column, $event.conceptId)"
              @confirm="workbench.runConfirm()"
              @cancel="workbench.cancelConfirm()"
            />
          </template>
        </QueryWorkbench>
      </div>
    </div>
  </div>
</template>
