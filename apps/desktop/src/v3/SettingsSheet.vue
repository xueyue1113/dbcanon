<script setup lang="ts">
import { computed, nextTick, onMounted, reactive, ref, watch } from "vue";
import Icon from "./Icon.vue";
import VimViewer from "./VimViewer.vue";
import {
  AUTO_UPDATE_INTERVALS,
  appVersion,
  checkUpdate as runUpdateCheck,
  installUpdate,
  restartApp,
  type UpdateCheck as UpdateCheckView,
} from "../lib/update";
import { copyText } from "./clipboard";
import { hasKey } from "./i18n";
import { connectionSave, openPath, pathCheck, runLogTail, type PathCheckView, type RunLogView } from "../api";
import { projectRoot as currentProjectRoot } from "./state";
import {
  agentConfig,
  agentEnv,
  aiConfigGet,
  aiConfigSave,
  aiModels,
  aiProbeDraft,
  notifyConfigGet,
  parseAiError,
  patrolConfigGet,
  patrolConfigSave,
  type PatrolView,
  notifyConfigSave,
  notifySendTest,
  openUrl,
  type AgentConfigView,
  type AgentEnvView,
  type AiConfigView,
  type AiModelsView,
  type AiProbeView,
  type ChannelView,
  type NotifyView,
} from "./api";
import {
  AUTO_SCAN_INTERVALS,
  activeConnection,
  aiConfig,
  prefs,
  projectRoot,
  refreshConnections,
  resolvedTheme,
  savePrefs,
  scanStatus,
  selectConnection,
  setLang,
  setTheme,
  state,
  t,
  toast,
} from "./state";
import { formatDate, formatStamp } from "./time";

type Section =
  | "language"
  | "appearance"
  | "editor"
  | "navigation"
  | "data"
  | "notifications"
  | "ai"
  | "agents"
  | "updates"
  | "about";

const SECTIONS: { key: Section; label: string }[] = [
  { key: "language", label: "settingsLanguage" },
  { key: "appearance", label: "settingsAppearance" },
  { key: "editor", label: "settingsEditor" },
  { key: "navigation", label: "settingsNavigation" },
  { key: "data", label: "settingsData" },
  { key: "notifications", label: "settingsNotifications" },
  { key: "ai", label: "settingsAi" },
  { key: "agents", label: "settingsAgents" },
  { key: "updates", label: "settingsUpdates" },
  { key: "about", label: "settingsAbout" },
];

const active = ref<Section>("language");
const search = ref("");
const version = ref("");
const updateState = ref<"idle" | "latest" | "checking" | "found" | "installing" | "installed">("idle");
const updateInfo = ref<UpdateCheckView | null>(null);
const updateError = ref("");

const visibleSections = computed(() => {
  const needle = search.value.trim().toLowerCase();
  return SECTIONS.filter((section) => !needle || t(section.label).toLowerCase().includes(needle));
});

const activeLabel = computed(
  () => SECTIONS.find((section) => section.key === active.value)?.label ?? "settings",
);

const AGENT_TARGETS = ["claude", "cursor", "codex", "windsurf", "antigravity"];
const agentTarget = ref("claude");
const agentReadonly = ref(false);
const agentEnvView = ref<AgentEnvView | null>(null);
const agentConfigView = ref<AgentConfigView | null>(null);
const agentBusy = ref(false);
const agentError = ref("");

async function loadAgent(): Promise<void> {
  const root = currentProjectRoot.value;
  if (!root) return;
  agentBusy.value = true;
  agentError.value = "";
  try {
    agentEnvView.value = await agentEnv({
      project_root: root,
      target: agentTarget.value,
      allow_readonly_query: agentReadonly.value,
    });
    agentConfigView.value = await agentConfig({
      project_root: root,
      target: agentTarget.value,
      allow_readonly_query: agentReadonly.value,
    });
  } catch (reason) {
    agentError.value = String(reason);
  } finally {
    agentBusy.value = false;
  }
}

async function writeAgent(): Promise<void> {
  const config = agentConfigView.value;
  if (!config) return;
  if (config.written_path) {
    toast(t("settingAgentWritten", config.written_path));
  }
  try {
    await copyText(config.content);
  } catch {
    agentError.value = String(t("exportCopy"));
  }
}

async function copyAgent(): Promise<void> {
  if (!agentConfigView.value) return;
  await copyText(agentConfigView.value.content);
  toast(t("settingAgentCopied"));
}

const AI_FORMATS = ["disabled", "openai_compatible", "anthropic", "ollama"];

const AI_BASE_DEFAULTS: Record<string, string> = {
  anthropic: "https://api.anthropic.com",
  ollama: "http://127.0.0.1:11434",
};

const AI_MODEL_PLACEHOLDERS: Record<string, string> = {
  anthropic: "claude-sonnet-4-5",
  openai_compatible: "gpt-4o-mini / deepseek-chat",
  ollama: "qwen2.5",
};

const aiForm = reactive({
  kind: "disabled",
  base_url: "",
  model: "",
  api_key: "",
  lineage_enabled: false,
});

const aiBasePlaceholder = computed(
  () => AI_BASE_DEFAULTS[aiForm.kind] ?? "https://api.example.com/v1",
);
const aiModelPlaceholder = computed(() => AI_MODEL_PLACEHOLDERS[aiForm.kind] ?? "model");
const aiView = ref<AiConfigView | null>(null);
const aiModelOptions = ref<string[]>([]);
const aiModelsView = ref<AiModelsView | null>(null);
const aiModelsError = ref("");
const aiProbeResult = ref<AiProbeView | null>(null);
const aiBusy = ref(false);
const aiError = ref("");
const aiKeyClearPending = ref(false);
const aiKeyClearCancel = ref<HTMLButtonElement | null>(null);
const aiKeyClearButton = ref<HTMLButtonElement | null>(null);
const aiKeyOrphanPrompt = ref(false);
const aiKeyOrphanKeep = ref<HTMLButtonElement | null>(null);

function aiInsecureHttp(url: string): boolean {
  const match = /^http:\/\/([^/?#]+)/i.exec(url.trim());
  if (!match) return false;
  const host = match[1]
    .replace(/^[^@]*@/, "")
    .replace(/:\d+$/, "")
    .replace(/^\[|\]$/g, "")
    .toLowerCase();
  return !(host === "localhost" || host.endsWith(".localhost") || host === "127.0.0.1" || host === "::1");
}

const aiBaseUrlInsecure = computed(() => {
  const draft = aiForm.base_url.trim();
  const url = draft || aiView.value?.base_url || AI_BASE_DEFAULTS[aiForm.kind] || "";
  return aiInsecureHttp(url);
});

function aiFailureText(reason: unknown): string {
  const payload = parseAiError(reason);
  if (payload) {
    const message = payload.message.trim();
    const hint = payload.hint_key && hasKey(payload.hint_key) ? t(payload.hint_key) : "";
    if (message && hint) return `${message} · ${hint}`;
    return message || hint || t("settingAiFailed");
  }
  const text = reason === null || reason === undefined ? "" : String(reason).trim();
  return text || t("settingAiFailed");
}

function aiFormatLabel(kind: string): string {
  return t(`aiFormat_${kind}`);
}

const notify = ref<NotifyView | null>(null);
const notifyBusy = ref(false);
const notifyError = ref("");
const notifyResults = ref<ChannelView[]>([]);
const smtpForm = reactive({
  host: "",
  port: "",
  security: "starttls",
  username: "",
  from: "",
  to: "",
  password: "",
});
const smtpError = ref("");
const smtpHostInput = ref<HTMLInputElement | null>(null);
const smtpClearPending = ref(false);
const smtpClearCancel = ref<HTMLButtonElement | null>(null);
const smtpClearButton = ref<HTMLButtonElement | null>(null);
type WebhookRow = { id: string | null; kind: string; name: string; url: string; masked: string; remove: boolean };
const webhookForm = ref<WebhookRow[]>([]);
const visibleWebhooks = computed(() => webhookForm.value.filter((item) => !item.remove));
const WEBHOOK_KINDS = ["feishu", "dingtalk", "wecom", "slack", "generic"];

function applySmtpForm(view: NotifyView): void {
  smtpForm.host = view.smtp?.host ?? "";
  smtpForm.port = view.smtp?.port ? String(view.smtp.port) : "";
  smtpForm.security = view.smtp?.security ?? "starttls";
  smtpForm.username = view.smtp?.username ?? "";
  smtpForm.from = view.smtp?.from ?? "";
  smtpForm.to = (view.smtp?.to ?? []).join(", ");
  smtpForm.password = "";
}

function applyNotify(view: NotifyView): void {
  notify.value = view;
  applySmtpForm(view);
  smtpError.value = "";
  webhookForm.value = view.webhooks.map((item) => ({
    id: item.id ?? null,
    kind: item.kind,
    name: item.name ?? "",
    url: "",
    masked: item.url_masked,
    remove: false,
  }));
}

watch(
  () => [smtpForm.host, smtpForm.port, smtpForm.username, smtpForm.from, smtpForm.to, smtpForm.password],
  () => {
    if (smtpForm.host.trim() !== "" || !smtpPartialFilled()) smtpError.value = "";
  },
);

async function loadNotify(): Promise<void> {
  try {
    applyNotify(await notifyConfigGet());
  } catch (reason) {
    notifyError.value = String(reason);
  }
}

function smtpPayload() {
  const host = smtpForm.host.trim();
  if (!host) return null;
  return {
    host,
    port: smtpForm.port.trim() ? Number(smtpForm.port) : null,
    security: smtpForm.security,
    username: smtpForm.username.trim() || null,
    from: smtpForm.from.trim(),
    to: smtpForm.to.split(",").map((item) => item.trim()).filter(Boolean),
    password: smtpForm.password.trim() || null,
    clear: false,
  };
}

function smtpPartialFilled(): boolean {
  return [smtpForm.port, smtpForm.username, smtpForm.from, smtpForm.to, smtpForm.password].some(
    (value) => value.trim() !== "",
  );
}

function validateSmtpForm(): boolean {
  smtpError.value = "";
  if (smtpForm.host.trim() || !smtpPartialFilled()) return true;
  smtpError.value = t("settingSmtpHostRequired");
  smtpHostInput.value?.focus();
  return false;
}

function webhookPayload() {
  return webhookForm.value
    .filter((item) => !item.remove || item.id !== null)
    .map((item) => ({
      id: item.id,
      kind: item.kind,
      name: item.name.trim() || null,
      url: item.remove ? null : item.url.trim() || null,
      remove: item.remove,
    }));
}

async function saveNotify(): Promise<void> {
  if (!validateSmtpForm()) return;
  notifyBusy.value = true;
  notifyError.value = "";
  notifyResults.value = [];
  try {
    const view = await notifyConfigSave({
      smtp: smtpPayload(),
      webhooks: webhookPayload(),
      policy: notify.value?.policy ?? null,
    });
    applyNotify(view);
    toast(t("settingNotifySaved"));
  } catch (reason) {
    notifyError.value = String(reason);
  } finally {
    notifyBusy.value = false;
  }
}

async function sendNotifyTest(): Promise<void> {
  notifyBusy.value = true;
  notifyError.value = "";
  notifyResults.value = [];
  try {
    const report = await notifySendTest(state.lang);
    notifyResults.value = report.results;
    toast(report.all_ok ? t("settingNotifyTestDone") : t("connTestFail"));
  } catch (reason) {
    notifyError.value = String(reason);
  } finally {
    notifyBusy.value = false;
  }
}

function addWebhook(): void {
  webhookForm.value.push({ id: null, kind: "feishu", name: "", url: "", masked: "", remove: false });
}

function removeWebhook(hook: WebhookRow): void {
  hook.remove = true;
}

function focusSmtpClearButton(): void {
  const trigger = smtpClearButton.value;
  if (trigger && !trigger.disabled) trigger.focus();
}

function dismissSmtpClear(): void {
  smtpClearPending.value = false;
  void nextTick(() => focusSmtpClearButton());
}

async function requestSmtpClear(): Promise<void> {
  if (!notify.value?.smtp || notifyBusy.value) return;
  smtpError.value = "";
  notifyError.value = "";
  smtpClearPending.value = true;
  await nextTick();
  smtpClearCancel.value?.focus();
}

async function confirmSmtpClear(): Promise<void> {
  if (notifyBusy.value) return;
  smtpClearPending.value = false;
  notifyBusy.value = true;
  notifyError.value = "";
  notifyResults.value = [];
  try {
    const view = await notifyConfigSave({
      smtp: { host: "", port: null, security: "starttls", username: null, from: "", to: [], password: null, clear: true },
      webhooks: (notify.value?.webhooks ?? []).map((item) => ({
        id: item.id,
        kind: item.kind,
        name: item.name,
        url: null,
        remove: false,
      })),
      policy: notify.value?.policy ?? null,
    });
    notify.value = view;
    applySmtpForm(view);
    toast(t("settingSmtpCleared"));
  } catch (reason) {
    notifyError.value = String(reason);
  } finally {
    notifyBusy.value = false;
    void nextTick(() => focusSmtpClearButton());
  }
}

async function loadAi(): Promise<void> {
  try {
    const view = await aiConfigGet();
    aiView.value = view;
    aiConfig.value = view;
    aiForm.kind = AI_FORMATS.includes(view.kind)
      ? view.kind
      : view.kind === "openai" || view.kind === "deepseek"
        ? "openai_compatible"
        : "disabled";
    aiForm.base_url = view.base_url ?? "";
    aiForm.model = view.model ?? "";
    aiForm.api_key = "";
    aiForm.lineage_enabled = view.lineage_enabled === true;
    aiError.value = "";
    aiModelsError.value = "";
    aiProbeResult.value = null;
    aiKeyOrphanPrompt.value = false;
  } catch (reason) {
    aiError.value = aiFailureText(reason);
  }
}

function dismissAiKeyOrphan(): void {
  aiKeyOrphanPrompt.value = false;
}

async function saveAi(clearKey = false): Promise<void> {
  aiError.value = "";
  if (aiForm.lineage_enabled && aiForm.kind === "disabled") {
    aiError.value = t("settingLineageNeedsAi");
    return;
  }
  if (!clearKey && aiForm.kind === "disabled" && aiView.value?.has_key && !aiKeyOrphanPrompt.value) {
    aiKeyOrphanPrompt.value = true;
    await nextTick();
    aiKeyOrphanKeep.value?.focus();
    return;
  }
  aiBusy.value = true;
  try {
    const view = await aiConfigSave({
      kind: aiForm.kind,
      base_url: aiForm.base_url.trim() || null,
      model: aiForm.model.trim() || null,
      api_key: clearKey ? "" : aiForm.api_key.trim() ? aiForm.api_key : null,
      lineage_enabled: aiForm.lineage_enabled,
    });
    aiView.value = view;
    aiConfig.value = view;
    aiForm.api_key = "";
    aiKeyOrphanPrompt.value = false;
    aiProbeResult.value = null;
    toast(t(clearKey ? "settingAiKeyCleared" : "settingAiSaved"));
  } catch (reason) {
    aiError.value = aiFailureText(reason);
  } finally {
    aiBusy.value = false;
  }
}

async function probeAi(): Promise<void> {
  aiBusy.value = true;
  aiError.value = "";
  aiModelsError.value = "";
  aiProbeResult.value = null;
  try {
    try {
      const models = await aiModels();
      aiModelsView.value = models;
      aiModelOptions.value = models.models;
      if (!aiForm.model.trim() && aiModelOptions.value.length) {
        aiForm.model = aiModelOptions.value[0];
      }
    } catch (reason) {
      aiModelsView.value = null;
      aiModelOptions.value = [];
      aiModelsError.value = aiFailureText(reason);
    }
    if (!aiForm.model.trim()) {
      aiError.value = t("settingAiNeedModel");
      return;
    }
    aiProbeResult.value = await aiProbeDraft({
      kind: aiForm.kind,
      base_url: aiForm.base_url.trim() || null,
      model: aiForm.model.trim(),
      api_key: aiForm.api_key.trim() || null,
    });
  } catch (reason) {
    aiError.value = aiFailureText(reason);
  } finally {
    aiBusy.value = false;
  }
}

function focusAiKeyClearButton(): void {
  const trigger = aiKeyClearButton.value;
  if (trigger && !trigger.disabled) trigger.focus();
}

function dismissAiKeyClear(): void {
  aiKeyClearPending.value = false;
  void nextTick(() => focusAiKeyClearButton());
}

async function requestAiKeyClear(): Promise<void> {
  if (!aiView.value?.has_key || aiBusy.value) return;
  aiError.value = "";
  aiKeyClearPending.value = true;
  await nextTick();
  aiKeyClearCancel.value?.focus();
}

async function confirmAiKeyClear(): Promise<void> {
  const saved = aiView.value;
  if (!saved || aiBusy.value) return;
  aiKeyClearPending.value = false;
  aiBusy.value = true;
  aiError.value = "";
  aiModelsError.value = "";
  aiProbeResult.value = null;
  try {
    const view = await aiConfigSave({
      kind: saved.kind,
      base_url: saved.base_url ?? null,
      model: saved.model ?? null,
      api_key: "",
      lineage_enabled: saved.lineage_enabled === true,
    });
    aiView.value = view;
    aiConfig.value = view;
    aiForm.api_key = "";
    aiModelsView.value = null;
    aiModelOptions.value = [];
    toast(t("settingAiKeyCleared"));
  } catch (reason) {
    aiError.value = aiFailureText(reason);
  } finally {
    aiBusy.value = false;
    void nextTick(() => focusAiKeyClearButton());
  }
}

function pick(section: Section): void {
  active.value = section;
}

async function onCheckUpdate(): Promise<void> {
  if (updateState.value === "checking" || updateState.value === "installing") return;
  updateState.value = "checking";
  updateError.value = "";
  updateInfo.value = null;
  try {
    const result = await runUpdateCheck();
    updateInfo.value = result;
    if (result.available) {
      updateState.value = "found";
      return;
    }
    updateState.value = "latest";
    toast(t("settingUpdateLatest"));
  } catch (reason) {
    updateState.value = "idle";
    updateError.value = `${t("settingUpdateFailed")}: ${String(reason)}`;
  }
}

async function onInstallUpdate(): Promise<void> {
  if (updateState.value === "installing") return;
  updateState.value = "installing";
  updateError.value = "";
  try {
    await installUpdate();
    updateState.value = "installed";
  } catch (reason) {
    updateState.value = "found";
    updateError.value = String(reason);
  }
}

const ABOUT_LINKS = [
  { key: "github", label: "aboutGithub", url: "https://github.com/xueyue1113/dbcanon" },
  { key: "site", label: "aboutSite", url: "https://xueyue.zckj.store" },
  { key: "releases", label: "aboutReleases", url: "https://github.com/xueyue1113/dbcanon/releases" },
];

async function openAboutLink(url: string): Promise<void> {
  try {
    await openUrl(url);
  } catch (reason) {
    toast(String(reason));
  }
}

async function copyAboutLink(url: string): Promise<void> {
  await copyText(url);
  toast(t("toastCopied"));
}

const dataRootDraft = ref("");
const dataPathBusy = ref(false);
const dataPathError = ref("");
const archiveDraft = ref("");
const archivePathBusy = ref(false);
const archivePathError = ref("");
const patrolDraft = ref<PatrolView | null>(null);
const pendingRoot = ref<{ from: string; to: string; info: PathCheckView } | null>(null);
const logView = ref<RunLogView | null>(null);
const logBusy = ref(false);
const logError = ref("");

async function loadPathSettings(): Promise<void> {
  dataPathError.value = "";
  archivePathError.value = "";
  dataRootDraft.value = projectRoot.value;
  const root = projectRoot.value;
  if (!root) {
    patrolDraft.value = null;
    archiveDraft.value = "";
    return;
  }
  try {
    const view = await patrolConfigGet(root);
    patrolDraft.value = view;
    archiveDraft.value = view.archive_dir;
  } catch (reason) {
    archivePathError.value = String(reason);
  }
}

async function saveDataRoot(): Promise<void> {
  const connection = activeConnection.value;
  const next = dataRootDraft.value.trim();
  if (!connection) {
    dataPathError.value = t("settingPathNoConnection");
    return;
  }
  if (!next) {
    dataPathError.value = t("settingPathEmpty");
    return;
  }
  if (next === connection.project_root) return;
  dataPathBusy.value = true;
  dataPathError.value = "";
  try {
    const info = await pathCheck(next);
    if (info.exists && !info.is_dir) {
      dataPathError.value = t("settingPathNotDir");
      return;
    }
    if (info.exists && !info.writable) {
      dataPathError.value = t("settingPathNotWritable");
      return;
    }
    pendingRoot.value = { from: connection.project_root, to: next, info };
  } catch (reason) {
    dataPathError.value = String(reason);
  } finally {
    dataPathBusy.value = false;
  }
}

async function confirmDataRoot(): Promise<void> {
  const pending = pendingRoot.value;
  const connection = activeConnection.value;
  if (!pending || !connection) return;
  dataPathBusy.value = true;
  dataPathError.value = "";
  try {
    await connectionSave(
      {
        project_root: pending.to,
        driver: connection.type_key,
        sqlite_path: connection.sqlite_path ?? "",
        host: connection.host ?? "",
        port: connection.port ?? "",
        database: connection.database ?? "",
        username: connection.username ?? "",
        sql_directory: connection.sql_directory ?? "",
        with_profile: false,
      },
      connection.name,
      connection.id,
      null,
    );
    pendingRoot.value = null;
    await refreshConnections();
    selectConnection(connection.id);
    await loadPathSettings();
    toast(t("settingPathSaved", pending.to));
  } catch (reason) {
    dataPathError.value = String(reason);
  } finally {
    dataPathBusy.value = false;
  }
}

async function loadLogs(): Promise<void> {
  logBusy.value = true;
  logError.value = "";
  try {
    logView.value = await runLogTail(300);
  } catch (reason) {
    logError.value = String(reason);
  } finally {
    logBusy.value = false;
  }
}

function toggleLogs(): void {
  if (logView.value) {
    logView.value = null;
    return;
  }
  void loadLogs();
}

async function openLogFolder(): Promise<void> {
  try {
    if (!logView.value) await loadLogs();
    const dir = logView.value?.dir;
    if (dir) await openPath(dir);
  } catch (reason) {
    logError.value = String(reason);
  }
}

async function openDataRoot(): Promise<void> {
  const target = dataRootDraft.value.trim() || projectRoot.value;
  if (!target) return;
  try {
    await openPath(target);
  } catch (reason) {
    dataPathError.value = String(reason);
  }
}

async function saveArchiveDir(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  archivePathBusy.value = true;
  archivePathError.value = "";
  try {
    const current = patrolDraft.value ?? (await patrolConfigGet(root));
    const saved = await patrolConfigSave({
      project_root: root,
      enabled: current.enabled,
      interval_hours: current.interval_hours,
      retain: current.retain,
      archive_dir: archiveDraft.value.trim() || null,
      git_commit: current.git_commit,
      git_template: current.git_template,
      policy: current.policy,
    });
    patrolDraft.value = saved;
    archiveDraft.value = saved.archive_dir;
    toast(t("settingArchivePathSaved"));
  } catch (reason) {
    archivePathError.value = String(reason);
  } finally {
    archivePathBusy.value = false;
  }
}

function resetLayout(): void {
  savePrefs({ railWidth: 236, triageLeft: 520, drawerWidth: 540, semanticLeft: 440 });
  document.documentElement.style.setProperty("--rail-w", "236px");
  toast(t("settingLayoutResetDone"));
}

function clearCache(): void {
  localStorage.removeItem("dbcanon.v3.cache");
  toast(t("settingCacheDone"));
}

async function copyDiagnostics(): Promise<void> {
  await copyText(`dbcanon ${version.value} · ${resolvedTheme.value} · ${state.lang}`);
  toast(t("toastCopied"));
}

onMounted(async () => {
  void loadAi();
  void loadNotify();
  void loadAgent();
  void loadPathSettings();
  try {
    version.value = (await appVersion()).version;
  } catch {
    version.value = "—";
  }
});
</script>

<template>
  <div class="backdrop" @click.self="state.settingsOpen = false">
    <div class="modal-sheet settings-sheet" role="dialog" aria-modal="true" :aria-label="t('settings')">
      <div class="modal-head">
        <div class="modal-title">{{ t("settingsTitle") }}</div>
        <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="state.settingsOpen = false"><Icon name="close" :size="15" /></button>
      </div>
      <div class="modal-body" style="padding: 0">
        <div class="settings-layout">
          <div class="settings-rail">
            <div class="tree-search-wrap" style="margin-bottom: 8px">
              <span class="tree-search-icon"><Icon name="search" :size="12" /></span>
              <input v-model="search" class="tree-search-input" type="text" :placeholder="t('settingsSearch')" />
            </div>
            <button
              v-for="section in visibleSections"
              :key="section.key"
              class="settings-nav-btn"
              :class="{ active: active === section.key }"
              @click="pick(section.key)"
            >
              {{ t(section.label) }}
            </button>
          </div>

          <div class="settings-pane">
            <div class="settings-pane-head">
              <div class="settings-pane-title">{{ t(activeLabel) }}</div>
              <div class="section-note">{{ t("settingPaneHint") }}</div>
            </div>
            <template v-if="active === 'language'">
              <div class="setting-row">
                <span class="setting-label">{{ t("settingLangUi") }}</span>
                <select class="select" :value="state.lang" @change="setLang(($event.target as HTMLSelectElement).value as 'zh' | 'en')">
                  <option value="zh">{{ t("settingLangZh") }}</option>
                  <option value="en">{{ t("settingLangEn") }}</option>
                </select>
              </div>
            </template>

            <template v-else-if="active === 'appearance'">
              <div class="setting-row">
                <span class="setting-label">{{ t("settingTheme") }}</span>
                <div class="seg-tabs" style="padding: 2px">
                  <button class="seg-tab" :class="{ active: state.theme === 'light' }" style="padding: 4px 9px; font-size: 11.5px" @click="setTheme('light')">{{ t("settingThemeLight") }}</button>
                  <button class="seg-tab" :class="{ active: state.theme === 'dark' }" style="padding: 4px 9px; font-size: 11.5px" @click="setTheme('dark')">{{ t("settingThemeDark") }}</button>
                  <button class="seg-tab" :class="{ active: state.theme === 'system' }" style="padding: 4px 9px; font-size: 11.5px" @click="setTheme('system')">{{ t("settingThemeSystem") }}</button>
                </div>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingDensity") }}</span>
                <div class="seg-tabs" style="padding: 2px">
                  <button class="seg-tab" :class="{ active: state.density === 'comfort' }" style="padding: 4px 9px; font-size: 11.5px" @click="state.density = 'comfort'">{{ t("settingDensityComfort") }}</button>
                  <button class="seg-tab" :class="{ active: state.density === 'compact' }" style="padding: 4px 9px; font-size: 11.5px" @click="state.density = 'compact'">{{ t("settingDensityCompact") }}</button>
                </div>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingNullBars") }}</span>
                <button class="gov-switch" :class="{ active: prefs.nullBars }" @click="savePrefs({ nullBars: !prefs.nullBars })">
                  <span class="switch-track" :class="{ on: prefs.nullBars }"><span class="switch-thumb"></span></span>
                </button>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingConfidence") }}</span>
                <button class="gov-switch" :class="{ active: prefs.confidence }" @click="savePrefs({ confidence: !prefs.confidence })">
                  <span class="switch-track" :class="{ on: prefs.confidence }"><span class="switch-thumb"></span></span>
                </button>
              </div>
              <div class="setting-row">
                <div>
                  <div class="setting-label">{{ t("settingLayoutAdjust") }}</div>
                  <div class="setting-help">{{ t("settingLayoutAdjustHint") }}</div>
                </div>
                <button class="btn btn-sm" @click="resetLayout()">{{ t("settingLayoutReset") }}</button>
              </div>
            </template>

            <template v-else-if="active === 'editor'">
              <div class="setting-row">
                <span class="setting-label">{{ t("settingEditorSize") }}</span>
                <input class="input" type="number" step="0.5" :value="prefs.editorSize" @change="savePrefs({ editorSize: Number(($event.target as HTMLInputElement).value) || 12.5 })" />
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingEditorLimit") }}</span>
                <input class="input" type="number" :value="prefs.defaultLimit" @change="savePrefs({ defaultLimit: Number(($event.target as HTMLInputElement).value) || 200 })" />
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingEditorTimeout") }}</span>
                <input class="input" type="number" :value="prefs.defaultTimeout" @change="savePrefs({ defaultTimeout: Number(($event.target as HTMLInputElement).value) || 30 })" />
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingEditorValidate") }}</span>
                <button class="gov-switch" :class="{ active: prefs.validate }" @click="savePrefs({ validate: !prefs.validate })">
                  <span class="switch-track" :class="{ on: prefs.validate }"><span class="switch-thumb"></span></span>
                </button>
              </div>
            </template>

            <template v-else-if="active === 'navigation'">
              <div class="setting-row">
                <span class="setting-label">{{ t("settingNavGroup") }}</span>
                <select class="select" :value="prefs.navGroup" @change="savePrefs({ navGroup: ($event.target as HTMLSelectElement).value as 'prefix' | 'kind' | 'schema' })">
                  <option value="prefix">{{ t("treePrefix") }}</option>
                  <option value="kind">{{ t("treeKind") }}</option>
                  <option value="schema">{{ t("treeSchema") }}</option>
                </select>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingNavTemp") }}</span>
                <button class="gov-switch" :class="{ active: prefs.showTemp }" @click="savePrefs({ showTemp: !prefs.showTemp })">
                  <span class="switch-track" :class="{ on: prefs.showTemp }"><span class="switch-thumb"></span></span>
                </button>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingNavKeys") }}</span>
                <span class="mono section-note">Ctrl+K · Alt+← · Alt+→ · j / k / Enter</span>
              </div>
            </template>

            <template v-else-if="active === 'data'">
              <div class="setting-row setting-row-path">
                <div>
                  <div class="setting-label">{{ t("settingDataDir") }}</div>
                  <div class="setting-help">{{ t("settingPathHint") }}</div>
                </div>
                <div class="setting-path-edit">
                  <input
                    v-model="dataRootDraft"
                    class="input mono"
                    type="text"
                    :placeholder="t('settingPathPlaceholder')"
                    :disabled="!activeConnection"
                  />
                  <button class="btn btn-sm btn-teal" :disabled="dataPathBusy || !activeConnection" @click="saveDataRoot()">
                    {{ t("settingPathSave") }}
                  </button>
                  <button class="btn btn-sm" :disabled="!projectRoot" @click="openDataRoot()">
                    {{ t("settingPathOpen") }}
                  </button>
                </div>
              </div>
              <p v-if="dataPathError" class="section-note setting-path-error">{{ dataPathError }}</p>
              <div class="setting-row setting-row-path">
                <div>
                  <div class="setting-label">{{ t("settingArchivePath") }}</div>
                  <div class="setting-help">{{ t("settingArchivePathHint") }}</div>
                </div>
                <div class="setting-path-edit">
                  <input v-model="archiveDraft" class="input mono" type="text" :disabled="!projectRoot" />
                  <button class="btn btn-sm btn-teal" :disabled="archivePathBusy || !projectRoot" @click="saveArchiveDir()">
                    {{ t("settingPathSave") }}
                  </button>
                </div>
              </div>
              <p v-if="archivePathError" class="section-note setting-path-error">{{ archivePathError }}</p>
              <div class="setting-row">
                <div>
                  <div class="setting-label">{{ t("settingAutoScan") }}</div>
                  <div class="setting-help">
                    {{ prefs.autoScan ? t("settingAutoScanHint") : t("settingAutoScanOffHint") }}
                  </div>
                </div>
                <button
                  class="gov-switch"
                  :class="{ active: prefs.autoScan }"
                  :aria-pressed="prefs.autoScan"
                  :aria-label="t('settingAutoScan')"
                  @click="savePrefs({ autoScan: !prefs.autoScan })"
                >
                  <span class="switch-track" :class="{ on: prefs.autoScan }"><span class="switch-thumb"></span></span>
                </button>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingAutoScanInterval") }}</span>
                <div class="seg-tabs setting-scan-intervals" style="padding: 2px; flex-wrap: wrap">
                  <button
                    v-for="item in AUTO_SCAN_INTERVALS"
                    :key="item.value"
                    class="seg-tab"
                    :class="{ active: prefs.autoScanInterval === item.value }"
                    :disabled="!prefs.autoScan"
                    style="padding: 4px 9px; font-size: 11.5px"
                    @click="savePrefs({ autoScanInterval: item.value })"
                  >
                    {{ t(item.labelKey) }}
                  </button>
                </div>
              </div>
              <div class="setting-row">
                <div>
                  <div class="setting-label">{{ t("settingLastScan") }}</div>
                  <div class="setting-help">
                    <template v-if="scanStatus.lastScanAt">
                      {{ formatStamp(scanStatus.lastScanAt, state.lang) }} ·
                      {{ scanStatus.lastScanTrigger === "auto" ? t("scanTriggerAuto") : t("scanTriggerManual") }}
                    </template>
                    <template v-else>{{ t("settingScanNever") }}</template>
                  </div>
                </div>
                <span
                  v-if="scanStatus.lastScanAt"
                  class="status-mark"
                  :class="scanStatus.lastScanOk ? 'confirmed' : 'issue'"
                >
                  {{ scanStatus.lastScanOk ? t("settingScanOk") : t("settingScanFailed") }}
                </span>
              </div>
              <p v-if="scanStatus.lastScanAt && !scanStatus.lastScanOk && scanStatus.lastScanError" class="section-note setting-path-error">
                {{ scanStatus.lastScanError }}
              </p>
              <div v-if="prefs.autoScan" class="setting-row">
                <div>
                  <div class="setting-label">{{ t("settingNextAutoScan") }}</div>
                  <div class="setting-help">
                    {{ scanStatus.nextAutoScanAt ? formatStamp(scanStatus.nextAutoScanAt, state.lang) : "—" }}
                  </div>
                </div>
              </div>
              <div class="setting-row">
                <div>
                  <div class="setting-label">{{ t("settingRunLog") }}</div>
                  <div class="setting-help">{{ t("settingRunLogHint") }}</div>
                </div>
                <div class="setting-log-actions">
                  <button class="btn btn-sm" :disabled="logBusy" @click="toggleLogs()">
                    {{ logView ? t("settingRunLogHide") : logBusy ? t("loading") : t("settingRunLogShow") }}
                  </button>
                  <button class="btn btn-sm" @click="openLogFolder()">{{ t("settingRunLogOpenDir") }}</button>
                </div>
              </div>
              <p v-if="logError" class="section-note setting-path-error">{{ logError }}</p>
              <div v-if="logView" class="well setting-log-view">
                <div class="setting-log-head">
                  <span class="mono section-note">{{ logView.path }}</span>
                  <span class="section-note">{{ t("settingRunLogLines", logView.lines) }}</span>
                </div>
                <pre v-if="logView.text" class="setting-log-text">{{ logView.text }}</pre>
                <p v-else class="section-note">{{ t("settingRunLogEmpty") }}</p>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingSecret") }}</span>
                <span class="section-note">{{ t("settingSecretOn") }}</span>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingCache") }}</span>
                <button class="btn btn-sm" @click="clearCache()">{{ t("settingCache") }}</button>
              </div>
            </template>

            <template v-else-if="active === 'notifications'">
              <div class="setting-row">
                <span class="setting-label">{{ t("settingSmtpHost") }}</span>
                <input
                  ref="smtpHostInput"
                  v-model="smtpForm.host"
                  class="input mono"
                  type="text"
                  placeholder="smtp.example.com"
                  :aria-invalid="smtpError ? 'true' : undefined"
                  :aria-describedby="smtpError ? 'smtp-host-error' : undefined"
                />
              </div>
              <p v-if="smtpError" id="smtp-host-error" class="section-note setting-path-error" role="alert">{{ smtpError }}</p>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingSmtpPort") }}</span>
                <div style="display: flex; gap: 8px">
                  <input v-model="smtpForm.port" class="input mono" type="number" style="width: 110px" placeholder="587" />
                  <select v-model="smtpForm.security" class="select" style="width: 140px">
                    <option value="starttls">STARTTLS</option>
                    <option value="tls">TLS</option>
                    <option value="plain">PLAIN</option>
                  </select>
                </div>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingSmtpUser") }}</span>
                <input v-model="smtpForm.username" class="input mono" type="text" />
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingSmtpPassword") }}</span>
                <input v-model="smtpForm.password" class="input" type="password" autocomplete="off" :placeholder="notify?.smtp?.has_password ? t('settingAiKeySaved') : t('settingAiKeyAbsent')" />
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingSender") }}</span>
                <input v-model="smtpForm.from" class="input mono" type="text" placeholder="dbcanon@example.com" />
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingMailTo") }}</span>
                <input v-model="smtpForm.to" class="input mono" type="text" placeholder="dba@example.com, owner@example.com" />
              </div>
              <div class="setting-row">
                <div>
                  <div class="setting-label">{{ t("settingSmtpStoredLabel") }}</div>
                  <div class="setting-help">{{ t("settingSmtpClearHint") }}</div>
                </div>
                <button
                  ref="smtpClearButton"
                  class="btn btn-sm btn-danger"
                  :disabled="notifyBusy || !notify?.smtp"
                  @click="requestSmtpClear()"
                >
                  {{ t("settingSmtpClear") }}
                </button>
              </div>

              <div class="section-head" style="margin-top: 14px">
                <h2 class="section-title">{{ t("settingWebhook") }}</h2>
                <button class="btn btn-sm" @click="addWebhook()">{{ t("settingWebhookAdd") }}</button>
              </div>
              <div v-for="(hook, index) in visibleWebhooks" :key="hook.id ?? `new-${index}`" class="setting-row">
                <span class="setting-label">{{ t("settingWebhookKind") }}</span>
                <div style="display: flex; gap: 6px; flex-wrap: wrap; flex: 1">
                  <select v-model="hook.kind" class="select" style="width: 120px">
                    <option v-for="kind in WEBHOOK_KINDS" :key="kind" :value="kind">{{ kind }}</option>
                  </select>
                  <input v-model="hook.name" class="input" style="width: 120px" type="text" :placeholder="t('settingWebhookName')" />
                  <input v-model="hook.url" class="input mono" style="flex: 1; min-width: 180px" type="text" :placeholder="hook.masked || t('settingWebhookUrl')" />
                  <button class="btn btn-sm" @click="removeWebhook(hook)">{{ t("settingWebhookRemove") }}</button>
                </div>
              </div>
              <p v-if="!visibleWebhooks.length" class="section-note">{{ t("settingNotifyEmpty") }}</p>
              <p class="section-note" style="margin: 8px 0">{{ t("settingNotifySecretHint") }}</p>

              <div class="setting-row">
                <span class="setting-label">{{ t("settingNotifyPolicy") }}</span>
                <span class="section-note">
                  {{ notify?.policy.send_on_new_issues ? t("patrolPolicyNew") : "—" }} ·
                  {{ notify?.policy.send_on_structural_changes ? t("patrolPolicyStructural") : "—" }}
                </span>
              </div>

              <div class="setting-row">
                <span class="setting-label">{{ t("settingTestMail") }}</span>
                <div style="display: flex; gap: 8px">
                  <button class="btn btn-sm" :disabled="notifyBusy" @click="saveNotify()">{{ t("settingNotifySave") }}</button>
                  <button class="btn btn-sm btn-teal" :disabled="notifyBusy" @click="sendNotifyTest()">{{ t("settingTestMail") }}</button>
                </div>
              </div>
              <div v-for="result in notifyResults" :key="result.channel" class="section-note" :style="{ color: result.ok ? 'var(--teal)' : 'var(--issue)' }">
                {{ result.message }}
              </div>
              <p v-if="notifyError" class="section-note" style="color: var(--issue)">{{ notifyError }}</p>
            </template>

            <template v-else-if="active === 'ai'">
              <div v-if="aiView && !aiView.feature_enabled" class="gov-banner">
                {{ t("settingAiFeatureOff") }}
              </div>
              <div class="settings-group">
                <h3 class="settings-group-title">{{ t("settingGroupLineage") }}</h3>
                <div class="setting-row">
                  <span class="setting-label">{{ t("settingLineageToggle") }}</span>
                  <button
                    type="button"
                    class="gov-switch"
                    role="switch"
                    :aria-checked="aiForm.lineage_enabled"
                    :aria-label="t('settingLineageToggle')"
                    :class="{ active: aiForm.lineage_enabled }"
                    :disabled="aiBusy"
                    @click="aiForm.lineage_enabled = !aiForm.lineage_enabled"
                  >
                    <span class="switch-track" :class="{ on: aiForm.lineage_enabled }"><span class="switch-thumb"></span></span>
                  </button>
                </div>
                <p class="section-note">{{ t("settingLineageToggleHint") }}</p>
              </div>
              <div class="settings-group">
                <h3 class="settings-group-title">{{ t("settingGroupAiProvider") }}</h3>
                <div class="setting-row">
                  <span class="setting-label">{{ t("settingAiBaseUrl") }}</span>
                  <input v-model="aiForm.base_url" class="input mono" type="text" :placeholder="aiBasePlaceholder" />
                </div>
                <p v-if="aiBaseUrlInsecure" class="ai-status ai-status-warn" role="status">
                  <Icon name="alert" :size="13" />
                  <span>{{ t("settingAiInsecureHttp") }}</span>
                </p>
                <div class="setting-row">
                  <span class="setting-label">{{ aiForm.kind === "anthropic" ? t("settingAiKeyRequired") : t("settingAiKey") }}</span>
                  <div class="ai-key-field">
                    <div class="ai-key-input">
                      <input
                        v-model="aiForm.api_key"
                        class="input"
                        type="password"
                        autocomplete="off"
                        :placeholder="t('settingAiKeyPlaceholder')"
                      />
                      <button
                        v-if="aiView?.has_key"
                        ref="aiKeyClearButton"
                        class="btn btn-sm btn-danger"
                        :disabled="aiBusy"
                        @click="requestAiKeyClear()"
                      >
                        {{ t("settingAiKeyClear") }}
                      </button>
                    </div>
                    <span v-if="aiView?.key_hint" class="section-note">{{ t("settingAiKeyHint", aiView.key_hint) }}</span>
                    <span v-else class="section-note">{{ t("settingAiKeyAbsent") }}</span>
                  </div>
                </div>
                <div class="setting-row">
                  <span class="setting-label">{{ t("settingAiFormat") }}</span>
                  <div class="setting-model-control">
                    <select v-model="aiForm.kind" class="select">
                      <option v-for="kind in AI_FORMATS" :key="kind" :value="kind">{{ aiFormatLabel(kind) }}</option>
                    </select>
                    <span class="section-note">{{ t("settingAiFormatHint") }}</span>
                  </div>
                </div>
                <div class="setting-row">
                  <span class="setting-label">{{ t("settingAiModel") }}</span>
                  <div class="setting-model-control">
                    <input
                      v-model="aiForm.model"
                      class="input mono"
                      type="text"
                      list="ai-model-options"
                      autocomplete="off"
                      :placeholder="aiModelPlaceholder"
                    />
                    <datalist id="ai-model-options">
                      <option v-for="model in aiModelOptions" :key="model" :value="model"></option>
                    </datalist>
                    <span v-if="aiModelsView" class="section-note">
                      {{ aiModelOptions.length ? t("settingAiModelsReady", aiModelOptions.length) : t("settingAiModelsManual") }}
                    </span>
                  </div>
                </div>
                <p v-if="aiModelsError" class="ai-status ai-status-warn" role="status">
                  <Icon name="alert" :size="13" />
                  <span>{{ t("settingAiModelsFailed", aiModelsError) }}</span>
                </p>
              <p class="section-note" style="margin: 4px 0 10px">{{ t("settingAiPrivacy") }}</p>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingAiTest") }}</span>
                <div style="display: flex; gap: 8px">
                  <button class="btn btn-sm" :disabled="aiBusy" @click="saveAi()">{{ t("settingAiSave") }}</button>
                  <button class="btn btn-sm btn-teal" :disabled="aiBusy" @click="probeAi()">{{ t("settingAiTest") }}</button>
                </div>
              </div>
              <p class="section-note">{{ t("settingAiTestHint") }}</p>
              <div
                v-if="aiKeyOrphanPrompt"
                class="ai-orphan"
                role="alertdialog"
                :aria-label="t('settingAiKeyOrphanBody')"
                @keydown.esc.stop.prevent="dismissAiKeyOrphan()"
              >
                <span class="ai-orphan-text">
                  <Icon name="alert" :size="14" />
                  <span>{{ t("settingAiKeyOrphanBody") }}</span>
                </span>
                <span class="ai-orphan-actions">
                  <button ref="aiKeyOrphanKeep" class="btn btn-sm" :disabled="aiBusy" @click="saveAi()">
                    {{ t("settingAiKeyOrphanKeep") }}
                  </button>
                  <button class="btn btn-sm btn-danger" :disabled="aiBusy" @click="saveAi(true)">
                    {{ t("settingAiKeyOrphanClear") }}
                  </button>
                </span>
              </div>
              <p v-if="aiProbeResult" class="ai-status ai-status-ok" role="status">
                <Icon name="check" :size="13" />
                <span>{{ t("aiProbeOk", aiProbeResult.latency_ms, aiProbeResult.model) }}</span>
              </p>
              <p v-if="aiError" class="ai-status ai-status-issue" role="alert">
                <Icon name="alert" :size="13" />
                <span>{{ aiError }}</span>
              </p>
              </div>
            </template>

            <template v-else-if="active === 'agents'">
              <div class="setting-row">
                <span class="setting-label">{{ t("settingAgentCli") }}</span>
                <span class="mono section-note">{{ agentEnvView?.cli_path ?? t("settingAgentCliMissing") }}</span>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingAgentTarget") }}</span>
                <select v-model="agentTarget" class="select" @change="loadAgent()">
                  <option v-for="item in AGENT_TARGETS" :key="item" :value="item">{{ item }}</option>
                </select>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingAgentReadonly") }}</span>
                <button class="gov-switch" :class="{ active: agentReadonly }" @click="agentReadonly = !agentReadonly; loadAgent()">
                  <span class="switch-track" :class="{ on: agentReadonly }"><span class="switch-thumb"></span></span>
                </button>
              </div>
              <p class="section-note" style="margin: 2px 0 10px">{{ t("settingAgentReadonlyHint") }}</p>
              <p v-if="agentEnvView" class="section-note" style="margin-bottom: 10px">{{ agentEnvView.hint }}</p>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingAgentFile") }}</span>
                <span class="mono section-note">{{ agentConfigView?.written_path ?? agentConfigView?.suggested_path ?? "—" }}</span>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingAgentCommand") }}</span>
                <span class="mono section-note">{{ agentConfigView?.command ?? "—" }}</span>
              </div>
              <p v-if="agentConfigView" class="section-note" style="margin: 6px 0">{{ agentConfigView.note }}</p>
              <VimViewer
                v-if="agentConfigView"
                :text="agentConfigView.content"
                :filename="agentConfigView.suggested_path"
                max-height="220px"
              />
              <div style="display: flex; gap: 8px; margin-top: 10px">
                <button class="btn btn-sm btn-teal" :disabled="agentBusy || !agentConfigView" @click="writeAgent()">{{ t("settingAgentWrite") }}</button>
                <button class="btn btn-sm" :disabled="!agentConfigView" @click="copyAgent()">{{ t("settingAgentCopyJson") }}</button>
              </div>
              <p v-if="agentError" class="section-note" style="color: var(--issue)">{{ agentError }}</p>
            </template>

            <template v-else-if="active === 'updates'">
              <div class="setting-row">
                <span class="setting-label">{{ t("settingVersion") }}</span>
                <span class="mono">{{ version }}</span>
              </div>
              <div class="setting-row">
                <div>
                  <div class="setting-label">{{ t("settingAutoUpdate") }}</div>
                  <div class="setting-help">
                    {{ prefs.autoUpdateCheck ? t("settingAutoUpdateHint") : t("settingAutoUpdateOffHint") }}
                  </div>
                </div>
                <button
                  class="gov-switch"
                  :class="{ active: prefs.autoUpdateCheck }"
                  :aria-pressed="prefs.autoUpdateCheck"
                  :aria-label="t('settingAutoUpdate')"
                  @click="savePrefs({ autoUpdateCheck: !prefs.autoUpdateCheck })"
                >
                  <span class="switch-track" :class="{ on: prefs.autoUpdateCheck }"><span class="switch-thumb"></span></span>
                </button>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingAutoUpdateInterval") }}</span>
                <div class="seg-tabs" style="padding: 2px">
                  <button
                    v-for="item in AUTO_UPDATE_INTERVALS"
                    :key="item.value"
                    class="seg-tab"
                    :class="{ active: prefs.autoUpdateInterval === item.value }"
                    :disabled="!prefs.autoUpdateCheck"
                    style="padding: 4px 9px; font-size: 11.5px"
                    @click="savePrefs({ autoUpdateInterval: item.value })"
                  >
                    {{ t(item.labelKey) }}
                  </button>
                </div>
              </div>
              <div class="setting-row">
                <span class="setting-label">{{ t("settingCheckUpdate") }}</span>
                <div style="display: flex; gap: 8px; flex-wrap: wrap">
                  <button
                    class="btn btn-sm"
                    :disabled="updateState === 'checking' || updateState === 'installing'"
                    @click="onCheckUpdate()"
                  >
                    {{
                      updateState === "checking"
                        ? t("loading")
                        : updateState === "latest"
                          ? t("settingUpdateLatest")
                          : t("settingCheckUpdate")
                    }}
                  </button>
                  <button
                    v-if="updateState === 'found' || updateState === 'installing'"
                    class="btn btn-sm btn-teal"
                    :disabled="updateState === 'installing'"
                    @click="onInstallUpdate()"
                  >
                    {{ updateState === "installing" ? t("settingUpdateInstalling") : t("settingUpdateInstall") }}
                  </button>
                  <button
                    v-if="updateState === 'installed'"
                    class="btn btn-sm btn-teal"
                    @click="restartApp()"
                  >
                    {{ t("updateRestartNow") }}
                  </button>
                </div>
              </div>
              <div v-if="updateInfo?.available" class="well" style="padding: 12px; margin-top: 4px">
                <p style="margin: 0 0 4px; font-size: 13px">
                  <strong>{{ t("settingUpdateFound", updateInfo.latest ?? "—") }}</strong>
                </p>
                <p v-if="updateInfo.published" class="mono section-note" style="margin: 0 0 4px">
                  {{ t("settingUpdatePublished", formatDate(updateInfo.published, state.lang)) }}
                </p>
                <p v-if="updateInfo.notes" class="section-note" style="margin: 0; white-space: pre-wrap">
                  {{ updateInfo.notes }}
                </p>
              </div>
              <p v-if="updateState === 'installed'" class="section-note">
                {{ t("updateInstalledHint") }}
              </p>
              <p v-else-if="updateState === 'installing'" class="section-note">
                {{ t("settingUpdateInstallingHint") }}
              </p>
              <p v-if="updateError" class="section-note" style="color: var(--issue)">{{ updateError }}</p>
            </template>

            <template v-else>
              <div class="about-head">
                <div class="about-title-row">
                  <h2 class="section-title">{{ t("aboutTitle") }}</h2>
                  <span class="badge mono">v{{ version || "—" }}</span>
                </div>
                <p class="section-note">{{ t("aboutPosition") }}</p>
              </div>
              <p class="section-note">{{ t("aboutPromise") }}</p>
              <div class="about-links">
                <div class="about-row">
                  <span class="about-label">{{ t("aboutAuthor") }}</span>
                  <span class="about-value">{{ t("aboutAuthorName") }}</span>
                </div>
                <div v-for="link in ABOUT_LINKS" :key="link.key" class="about-row">
                  <span class="about-label">{{ t(link.label) }}</span>
                  <span class="about-value mono">{{ link.url }}</span>
                  <span class="about-actions">
                    <button class="btn btn-sm" @click="copyAboutLink(link.url)">
                      {{ t("aboutCopyLink") }}
                    </button>
                    <button class="btn btn-sm btn-teal" @click="openAboutLink(link.url)">
                      {{ t("aboutOpenLink") }}
                    </button>
                  </span>
                </div>
              </div>
              <div class="about-meta">
                <p class="mono section-note">{{ t("aboutStack") }} · {{ t("aboutLicense") }}</p>
                <button class="btn btn-sm" @click="copyDiagnostics()">
                  {{ t("aboutCopyDiagnostics") }}
                </button>
              </div>
            </template>
          </div>
        </div>
      </div>
    </div>
    <div v-if="pendingRoot" class="backdrop setting-confirm-backdrop" @click.self="pendingRoot = null">
      <div class="modal-sheet setting-confirm-sheet" role="dialog" aria-modal="true">
        <div class="modal-head">
          <div class="modal-title">{{ t("settingPathConfirmTitle") }}</div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" :disabled="dataPathBusy" @click="pendingRoot = null">
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p style="font-size: 13px; margin: 0 0 8px">{{ t("settingPathConfirmBody", pendingRoot.from, pendingRoot.to) }}</p>
          <p v-if="!pendingRoot.info.exists" class="section-note" style="color: var(--warn, var(--issue))">
            {{ t("settingPathConfirmMissing") }}
          </p>
          <p v-if="dataPathError" class="section-note setting-path-error">{{ dataPathError }}</p>
        </div>
        <div class="modal-foot">
          <button class="btn" :disabled="dataPathBusy" @click="pendingRoot = null">{{ t("cancel") }}</button>
          <button class="btn btn-teal" :disabled="dataPathBusy" @click="confirmDataRoot()">
            {{ t("settingPathConfirmApply") }}
          </button>
        </div>
      </div>
    </div>
    <div
      v-if="smtpClearPending"
      class="backdrop setting-confirm-backdrop"
      @click.self="dismissSmtpClear()"
      @keydown.esc.stop.prevent="dismissSmtpClear()"
    >
      <div
        class="modal-sheet setting-confirm-sheet"
        role="alertdialog"
        aria-modal="true"
        aria-describedby="smtp-clear-body"
        :aria-label="t('settingSmtpClearTitle')"
      >
        <div class="modal-head">
          <div class="modal-title">{{ t("settingSmtpClearTitle") }}</div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="dismissSmtpClear()"><Icon name="close" :size="15" /></button>
        </div>
        <div class="modal-body">
          <p id="smtp-clear-body">{{ t("settingSmtpClearBody") }}</p>
        </div>
        <div class="modal-foot">
          <button ref="smtpClearCancel" class="btn" @click="dismissSmtpClear()">{{ t("cancel") }}</button>
          <button class="btn btn-danger" @click="confirmSmtpClear()">{{ t("settingSmtpClearConfirm") }}</button>
        </div>
      </div>
    </div>
    <div
      v-if="aiKeyClearPending"
      class="backdrop setting-confirm-backdrop"
      @click.self="dismissAiKeyClear()"
      @keydown.esc.stop.prevent="dismissAiKeyClear()"
    >
      <div
        class="modal-sheet setting-confirm-sheet"
        role="alertdialog"
        aria-modal="true"
        aria-describedby="ai-key-clear-body"
        :aria-label="t('settingAiKeyClearTitle')"
      >
        <div class="modal-head">
          <div class="modal-title">{{ t("settingAiKeyClearTitle") }}</div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="dismissAiKeyClear()">
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p id="ai-key-clear-body">{{ t("settingAiKeyClearBody") }}</p>
        </div>
        <div class="modal-foot">
          <button ref="aiKeyClearCancel" class="btn" @click="dismissAiKeyClear()">{{ t("cancel") }}</button>
          <button class="btn btn-danger" :disabled="aiBusy" @click="confirmAiKeyClear()">
            {{ t("settingAiKeyClearConfirm") }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>


<style scoped>
.ai-key-field {
  display: flex;
  flex-direction: column;
  gap: 4px;
  flex: 1;
  min-width: 0;
}
.ai-key-input {
  display: flex;
  align-items: center;
  gap: 8px;
}
.ai-key-input .input {
  flex: 1;
  min-width: 0;
}
.ai-status {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 4px 0;
  font-size: var(--fs-xs);
}
.ai-status-ok {
  color: var(--teal);
}
.ai-status-warn {
  color: var(--warn);
}
.ai-status-issue {
  color: var(--issue);
}
.ai-orphan {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin: 4px 0 10px;
  padding: 10px 12px;
  border: 1px solid var(--warn-line);
  border-radius: var(--r-sm);
  background: var(--warn-wash);
  font-size: var(--fs-xs);
  color: var(--ink-1);
}
.ai-orphan-text {
  display: flex;
  align-items: center;
  gap: 6px;
}
.ai-orphan-actions {
  display: flex;
  gap: 8px;
}
</style>