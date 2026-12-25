<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import Icon from "./Icon.vue";
import { aiConfigGet, notifyConfigGet, type AiConfigView, type NotifyView } from "./api";
import SettingsAi from "./settings/SettingsAi.vue";
import SettingsConnections from "./settings/SettingsConnections.vue";
import SettingsGeneral from "./settings/SettingsGeneral.vue";
import SettingsNotify from "./settings/SettingsNotify.vue";
import StorageMountModal from "./StorageMountModal.vue";
import { aiConfig, state, t } from "./state";
import { useModal } from "./useModal";

type Section = "general" | "data" | "notify" | "ai" | "storage" | "agents" | "update";

const SECTIONS: { key: Section; icon: string; label: string; hint: string; manual: boolean; keywords: string[] }[] = [
  {
    key: "general",
    icon: "settings",
    label: "settingsGeneral",
    hint: "settingPaneHintAuto",
    manual: false,
    keywords: ["general", "language", "theme", "dark", "light", "accent", "density", "editor", "backup", "export", "import", "json", "layout", "通用", "语言", "主题", "强调色", "密度", "编辑器", "备份", "导出", "导入", "布局"],
  },
  {
    key: "data",
    icon: "scan",
    label: "settingsDataScan",
    hint: "settingPaneHintManual",
    manual: true,
    keywords: ["data", "scan", "connection", "connections", "directory", "archive", "log", "cache", "keychain", "markdown", "team", "数据", "扫描", "连接", "目录", "留档", "日志", "缓存", "钥匙串", "团队"],
  },
  {
    key: "notify",
    icon: "alert",
    label: "settingsNotifications",
    hint: "settingPaneHintManual",
    manual: true,
    keywords: ["notify", "notifications", "email", "smtp", "webhook", "alert", "patrol", "通知", "邮件", "告警", "推送", "巡查"],
  },
  {
    key: "ai",
    icon: "sparkles",
    label: "settingsAi",
    hint: "settingPaneHintManual",
    manual: true,
    keywords: ["ai", "llm", "model", "provider", "openai", "claude", "anthropic", "deepseek", "ollama", "api", "key", "lineage", "模型", "服务商", "密钥", "血缘", "协作"],
  },
  {
    key: "storage",
    icon: "database",
    label: "studioStorageSection",
    hint: "settingPaneHintAuto",
    manual: false,
    keywords: ["storage", "mount", "s3", "sftp", "webdav", "git", "kb", "obsidian", "confluence", "feishu", "yuque", "notion", "rag", "air-gapped", "e2ee", "存储", "挂载", "知识库", "物理隔离", "加密"],
  },
  {
    key: "agents",
    icon: "terminal",
    label: "settingsAgents",
    hint: "settingPaneHintAuto",
    manual: false,
    keywords: ["agent", "agents", "mcp", "cli", "cursor", "claude", "codex", "windsurf", "外部", "命令"],
  },
  {
    key: "update",
    icon: "download",
    label: "settingsUpdatesAbout",
    hint: "settingPaneHintAuto",
    manual: false,
    keywords: ["update", "updates", "version", "about", "license", "diagnostics", "更新", "版本", "关于", "诊断"],
  },
];

const sheetEl = ref<HTMLElement | null>(null);
const discardEl = ref<HTMLElement | null>(null);
const aiRef = ref<InstanceType<typeof SettingsAi> | null>(null);
const notifyRef = ref<InstanceType<typeof SettingsNotify> | null>(null);
const connRef = ref<InstanceType<typeof SettingsConnections> | null>(null);

const initialSection = SECTIONS.find((item) => item.key === state.settingsSection)?.key ?? "general";
const active = ref<Section>(initialSection);
const search = ref("");
const discardPending = ref(false);

const aiHasKey = ref(false);
const aiFeatureEnabled = ref(false);
const notifySecretCount = ref(0);
const initialAiView = ref<AiConfigView | null>(null);
const initialNotifyView = ref<NotifyView | null>(null);

const totalSecretCount = computed(() => (aiHasKey.value ? 1 : 0) + notifySecretCount.value);

const activeSection = computed(() => SECTIONS.find((item) => item.key === active.value) ?? SECTIONS[0]);

const searchNeedle = computed(() => search.value.trim().toLowerCase());

const visibleSections = computed(() => {
  const needle = searchNeedle.value;
  if (!needle) return SECTIONS;
  return SECTIONS.filter(
    (section) =>
      t(section.label).toLowerCase().includes(needle) ||
      section.keywords.some((kw) => kw.toLowerCase().includes(needle)),
  );
});

function jumpToFirstMatch(): void {
  const first = visibleSections.value[0];
  if (first) active.value = first.key;
}

const activeLabel = computed(() => activeSection.value.label);
const paneHint = computed(() => t(activeSection.value.hint));
const connSection = computed<"data" | "agents" | "update">(() =>
  active.value === "agents" || active.value === "update" ? active.value : "data",
);

const settingsOpen = computed({
  get: () => state.settingsOpen,
  set: (open: boolean) => {
    if (!open) state.settingsOpen = false;
  },
});

const childDirty = ref({ data: false, notify: false, ai: false });
const childBusy = ref({ data: false, notify: false, ai: false });
const notifyDirty = computed(() => childDirty.value.notify);
const aiDirty = computed(() => childDirty.value.ai);
const connDirty = computed(() => childDirty.value.data);
const settingsDirty = computed(() => notifyDirty.value || aiDirty.value || connDirty.value);
function sectionDirty(key: Section): boolean {
  if (key === "notify") return notifyDirty.value;
  if (key === "ai") return aiDirty.value;
  if (key === "data") return connDirty.value;
  return false;
}
const paneDirty = computed(() =>
  active.value === "notify" ? notifyDirty.value : active.value === "ai" ? aiDirty.value : false,
);
const saveBusy = computed(() =>
  Boolean(childBusy.value.notify || childBusy.value.ai || childBusy.value.data),
);
const saveLabel = computed(() => (active.value === "notify" ? t("settingNotifySave") : t("settingAiSave")));

function pick(section: Section): void {
  active.value = section;
}

function goPatrol(): void {
  state.surface = "patrol";
  state.settingsOpen = false;
}

function onAiMeta(payload: { hasKey: boolean; featureEnabled: boolean }): void {
  aiHasKey.value = payload.hasKey;
  aiFeatureEnabled.value = payload.featureEnabled;
}

function onNotifyMeta(payload: { secretCount: number }): void {
  notifySecretCount.value = payload.secretCount;
}

function onAiSaved(view: AiConfigView): void {
  initialAiView.value = view;
}

function onNotifySaved(view: NotifyView): void {
  initialNotifyView.value = view;
}

onMounted(() => {
  void aiConfigGet()
    .then((view) => {
      initialAiView.value = view;
      aiConfig.value = view;
      aiHasKey.value = Boolean(view.has_key);
      aiFeatureEnabled.value = Boolean(view.feature_enabled);
    })
    .catch(() => undefined);
  void notifyConfigGet()
    .then((view) => {
      initialNotifyView.value = view;
      let count = view.smtp?.has_password ? 1 : 0;
      count += (view.webhooks ?? []).filter((item) => item.url_masked).length;
      notifySecretCount.value = count;
    })
    .catch(() => undefined);
});

function saveActivePane(): void {
  if (active.value === "notify") {
    void notifyRef.value?.save();
    return;
  }
  if (active.value === "ai") {
    void aiRef.value?.save();
  }
}

function requestClose(): void {
  if (saveBusy.value) return;
  if (settingsDirty.value) {
    discardPending.value = true;
    return;
  }
  state.settingsSection = "";
  state.settingsOpen = false;
}

function discardAndClose(): void {
  discardPending.value = false;
  state.settingsSection = "";
  state.settingsOpen = false;
}

const settingsModal = useModal({
  open: settingsOpen,
  container: sheetEl,
  busy: saveBusy,
  dirty: () => settingsDirty.value,
  confirmDiscard: () => {
    discardPending.value = true;
    return false;
  },
  onClose: () => requestClose(),
});

const discardModal = useModal({
  open: discardPending,
  container: discardEl,
  onClose: () => {
    discardPending.value = false;
  },
});
</script>

<template>
  <div class="backdrop settings-backdrop" @click.self="settingsModal.closeFromOverlay()">
    <div ref="sheetEl" class="modal-sheet settings-sheet" role="dialog" aria-modal="true" :aria-label="t('settings')">
      <div class="modal-head">
        <div class="modal-title">{{ t("settingsTitle") }}</div>
        <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="settingsModal.close()">
          <Icon name="close" :size="15" />
        </button>
      </div>
      <div class="modal-body">
        <div class="settings-layout">
          <div class="settings-rail">
            <div class="tree-search-wrap">
              <span class="tree-search-icon"><Icon name="search" :size="12" /></span>
              <input
                v-model="search"
                class="tree-search-input"
                type="text"
                :placeholder="t('settingsSearch')"
                :aria-label="t('settingsSearch')"
                @keydown.enter.prevent="jumpToFirstMatch()"
              />
              <button
                v-if="search"
                type="button"
                class="tree-search-clear"
                :aria-label="t('treeClearSearch')"
                @click="search = ''"
              >
                <Icon name="close" :size="11" />
              </button>
            </div>
            <button
              v-for="section in visibleSections"
              :key="section.key"
              class="settings-nav-btn"
              :class="{ active: active === section.key, 'is-match': Boolean(searchNeedle) }"
              @click="pick(section.key)"
            >
              <span class="settings-nav-ico"><Icon :name="section.icon" :size="14" /></span>
              <span>{{ t(section.label) }}</span>
              <span v-if="sectionDirty(section.key)" class="badge warn" :title="t('settingUnsavedMark')">•</span>
            </button>
            <p v-if="!visibleSections.length" class="settings-search-empty">{{ t("settingsSearchEmpty") }}</p>
          </div>

          <div class="settings-pane" :class="{ 'settings-pane-fixed': activeSection.manual }">
            <div class="settings-pane-scroll">
              <div class="settings-pane-head">
                <div class="settings-pane-title">{{ t(activeLabel) }}</div>
                <div class="section-note">{{ paneHint }}</div>
              </div>

              <KeepAlive>
                <SettingsGeneral v-if="active === 'general'" />
                <SettingsConnections
                  v-else-if="active === 'data' || active === 'agents' || active === 'update'"
                  ref="connRef"
                  :section="connSection"
                  :secret-count="totalSecretCount"
                  :ai-feature-enabled="aiFeatureEnabled"
                  @dirty-change="(v) => (childDirty.data = v)"
                  @busy-change="(v) => (childBusy.data = v)"
                />
                <SettingsNotify
                  v-else-if="active === 'notify'"
                  ref="notifyRef"
                  :initial-view="initialNotifyView"
                  @meta="onNotifyMeta"
                  @saved="onNotifySaved"
                  @go-patrol="goPatrol"
                  @dirty-change="(v) => (childDirty.notify = v)"
                  @busy-change="(v) => (childBusy.notify = v)"
                />
                <SettingsAi
                  v-else-if="active === 'ai'"
                  ref="aiRef"
                  :initial-view="initialAiView"
                  @meta="onAiMeta"
                  @saved="onAiSaved"
                  @dirty-change="(v) => (childDirty.ai = v)"
                  @busy-change="(v) => (childBusy.ai = v)"
                />
                <StorageMountModal v-else-if="active === 'storage'" />
              </KeepAlive>
            </div>

            <div v-if="activeSection.manual" class="settings-save-bar">
              <span class="settings-save-state" :class="{ dirty: paneDirty }" role="status">
                <Icon :name="paneDirty ? 'alert' : 'check'" :size="12" />
                <span>{{ paneDirty ? t("settingUnsavedMark") : t("settingUnsavedNone") }}</span>
              </span>
              <button class="btn btn-primary" :disabled="saveBusy || !paneDirty" @click="saveActivePane()">{{ saveLabel }}</button>
            </div>
          </div>
        </div>
      </div>
    </div>

    <div v-if="discardPending" class="backdrop setting-confirm-backdrop" @click.self="discardModal.closeFromOverlay()">
      <div
        ref="discardEl"
        class="modal-sheet setting-confirm-sheet"
        role="alertdialog"
        aria-modal="true"
        aria-describedby="settings-discard-body"
        :aria-label="t('settingUnsavedMark')"
      >
        <div class="modal-head">
          <div class="modal-title">{{ t("settingUnsavedMark") }}</div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="discardModal.close()">
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p id="settings-discard-body">{{ t("settingDiscardBody") }}</p>
        </div>
        <div class="modal-foot">
          <button class="btn" @click="discardModal.close()">{{ t("cancel") }}</button>
          <button class="btn btn-danger" @click="discardAndClose()">{{ t("settingDiscardConfirm") }}</button>
        </div>
      </div>
    </div>
  </div>
</template>
