<script setup lang="ts">
import { computed, nextTick, onMounted, reactive, ref, watch, type Ref } from "vue";
import Icon from "./Icon.vue";
import VimViewer from "./VimViewer.vue";
import GovSwitch from "./GovSwitch.vue";
import SegmentedTabs from "./SegmentedTabs.vue";
import { useModal } from "./useModal";
import { updateFlow } from "./UpdateNotice.vue";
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
import {
  agentConfig,
  agentEnv,
  aiConfigGet,
  aiConfigSave,
  aiModels,
  aiModelsDraft,
  aiProbeDraft,
  notifyConfigGet,
  notifyConfigSave,
  notifySendTest,
  openUrl,
  patrolConfigGet,
  patrolConfigSave,
  parseAiError,
  type AgentConfigView,
  type AgentEnvView,
  type AiConfigView,
  type AiModelsView,
  type AiProbeView,
  type ChannelView,
  type NotifyView,
  type PatrolView,
} from "./api";
import {
  AUTO_SCAN_INTERVALS,
  activeConnection,
  aiConfig,
  lineageEnabled,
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
  type ThemeChoice,
  go,
} from "./state";
import { formatDate, formatStamp } from "./time";

type Section = "general" | "data" | "notify" | "ai" | "agents" | "update";
type TabItem = { value: string; label: string; disabled?: boolean };
type WebhookRow = {
  id: string | null;
  kind: string;
  name: string;
  savedName: string;
  url: string;
  masked: string;
  remove: boolean;
};

const SECTIONS: { key: Section; icon: string; label: string; hint: string; manual: boolean }[] = [
  { key: "general", icon: "settings", label: "settingsGeneral", hint: "settingPaneHintAuto", manual: false },
  { key: "data", icon: "scan", label: "settingsDataScan", hint: "settingPaneHintAuto", manual: false },
  { key: "notify", icon: "alert", label: "settingsNotifications", hint: "settingPaneHintManual", manual: true },
  { key: "ai", icon: "sparkles", label: "settingsAi", hint: "settingPaneHintManual", manual: true },
  { key: "agents", icon: "terminal", label: "settingsAgents", hint: "settingPaneHintAuto", manual: false },
  { key: "update", icon: "download", label: "settingsUpdatesAbout", hint: "settingPaneHintAuto", manual: false },
];

const LAYOUT_DEFAULTS = { railWidth: 236, triageLeft: 520, drawerWidth: 540, semanticLeft: 440 };

const sheetEl = ref<HTMLElement | null>(null);
const dataConfirmEl = ref<HTMLElement | null>(null);
const smtpClearEl = ref<HTMLElement | null>(null);
const aiKeyClearEl = ref<HTMLElement | null>(null);
const cacheEl = ref<HTMLElement | null>(null);
const discardEl = ref<HTMLElement | null>(null);

const active = ref<Section>("general");
const aboutTab = ref<"updates" | "about">("updates");
const search = ref("");
const version = ref("");
const versionTarget = ref("");
const updateState = ref<"idle" | "latest" | "checking" | "found" | "installing" | "installed">("idle");
const updateInfo = ref<UpdateCheckView | null>(null);
const updateError = ref("");

const cachePending = ref(false);
const discardPending = ref(false);

const activeSection = computed(() => SECTIONS.find((item) => item.key === active.value) ?? SECTIONS[0]);

const visibleSections = computed(() => {
  const needle = search.value.trim().toLowerCase();
  return SECTIONS.filter((section) => !needle || t(section.label).toLowerCase().includes(needle));
});

const activeLabel = computed(() => activeSection.value.label);

const paneHint = computed(() => t(activeSection.value.hint));

const settingsOpen = computed({
  get: () => state.settingsOpen,
  set: (open: boolean) => {
    if (!open) state.settingsOpen = false;
  },
});

function pick(section: Section): void {
  active.value = section;
}

function goPatrol(): void {
  state.surface = "patrol";
  state.settingsOpen = false;
}

const AGENT_TARGETS = ["claude", "cursor", "codex", "windsurf", "antigravity"];
const agentTarget = ref("claude");
const agentReadonly = ref(false);
const agentEnvView = ref<AgentEnvView | null>(null);
const agentConfigView = ref<AgentConfigView | null>(null);
const agentBusy = ref(false);
const agentError = ref("");

async function loadAgent(): Promise<void> {
  const root = projectRoot.value;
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

async function toggleAgentReadonly(): Promise<void> {
  agentReadonly.value = !agentReadonly.value;
  await loadAgent();
}

async function copyAgentConfig(): Promise<void> {
  const config = agentConfigView.value;
  if (!config) return;
  try {
    await copyText(config.content);
    toast(t("settingAgentCopied"));
  } catch {
    agentError.value = String(t("exportCopy"));
  }
}

const ACCENT_PRESETS = [
  { id: "default", hex: "", label: "Default" },
  { id: "blue", hex: "#007aff", label: "Apple Blue" },
  { id: "indigo", hex: "#5e6ad2", label: "Linear Indigo" },
  { id: "teal", hex: "#0d9488", label: "Teal" },
  { id: "emerald", hex: "#10b981", label: "Emerald" },
  { id: "amber", hex: "#d97706", label: "Amber" },
  { id: "rose", hex: "#e11d48", label: "Rose" },
  { id: "graphite", hex: "#64748b", label: "Graphite" },
];

function applyAccentColor(hex: string): void {
  savePrefs({ accentColor: hex });
}

const AI_PRESETS = [
  { id: "openai", label: "OpenAI", kind: "openai_compatible", base_url: "https://api.openai.com/v1", model: "gpt-4o-mini" },
  { id: "deepseek", label: "DeepSeek", kind: "openai_compatible", base_url: "https://api.deepseek.com/v1", model: "deepseek-chat" },
  { id: "anthropic", label: "Claude", kind: "anthropic", base_url: "https://api.anthropic.com", model: "claude-sonnet-4-5" },
  { id: "gemini", label: "Gemini", kind: "openai_compatible", base_url: "https://generativelanguage.googleapis.com/v1beta/openai", model: "gemini-2.5-flash" },
  { id: "qwen", label: "Qwen / 通义", kind: "openai_compatible", base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1", model: "qwen-plus" },
  { id: "openrouter", label: "OpenRouter", kind: "openai_compatible", base_url: "https://openrouter.ai/api/v1", model: "openai/gpt-4o-mini" },
  { id: "ollama", label: "Ollama", kind: "ollama", base_url: "http://127.0.0.1:11434", model: "qwen2.5" },
  { id: "disabled", label: "Off / 关闭", kind: "disabled", base_url: "", model: "" },
];

const aiKeyVisible = ref(false);

function applyAiPreset(preset: (typeof AI_PRESETS)[number]): void {
  aiForm.kind = preset.kind;
  aiForm.base_url = preset.base_url;
  aiForm.model = preset.model;
  aiError.value = "";
  aiProbeResult.value = null;
}

function isAiPresetActive(preset: (typeof AI_PRESETS)[number]): boolean {
  if (preset.kind === "disabled") return aiForm.kind === "disabled";
  if (aiForm.kind !== preset.kind) return false;
  if (!preset.base_url) return false;
  return aiForm.base_url.trim().toLowerCase().startsWith(preset.base_url.toLowerCase());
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
const aiModelFilter = ref("");
const filteredAiModelOptions = computed(() => {
  const q = aiModelFilter.value.trim().toLowerCase();
  if (!q) return aiModelOptions.value;
  return aiModelOptions.value.filter((model) => model.toLowerCase().includes(q));
});
const aiModelsView = ref<AiModelsView | null>(null);
const aiModelsError = ref("");
const aiModelsBusy = ref(false);
const aiProbeResult = ref<AiProbeView | null>(null);
const aiBusy = ref(false);
const aiError = ref("");
const aiKeyClearPending = ref(false);
const aiKeyClearCancel = ref<HTMLButtonElement | null>(null);
const aiKeyClearButton = ref<HTMLButtonElement | null>(null);
const aiKeyOrphanPrompt = ref(false);
const aiKeyOrphanKeep = ref<HTMLButtonElement | null>(null);

function normalizeAiKind(kind: string): string {
  if (AI_FORMATS.includes(kind)) return kind;
  if (kind === "openai" || kind === "deepseek") return "openai_compatible";
  return "disabled";
}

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
    savedName: item.name ?? "",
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
  if (!validateSmtpForm() || notifyBusy.value) return;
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
  if (notifyBusy.value) return;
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
  webhookForm.value.push({ id: null, kind: "feishu", name: "", savedName: "", url: "", masked: "", remove: false });
}

function removeWebhook(hook: WebhookRow): void {
  hook.remove = true;
}

function focusAfterClear(button: Ref<HTMLButtonElement | null>): void {
  void nextTick(() => {
    void nextTick(() => {
      const trigger = button.value;
      if (trigger && !trigger.disabled) trigger.focus();
    });
  });
}

function dismissSmtpClear(): void {
  smtpClearPending.value = false;
  focusAfterClear(smtpClearButton);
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
    focusAfterClear(smtpClearButton);
  }
}

async function loadAi(): Promise<void> {
  try {
    const view = await aiConfigGet();
    aiView.value = view;
    aiConfig.value = view;
    aiForm.kind = normalizeAiKind(view.kind);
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
  if (aiBusy.value) return;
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

async function fetchAiModels(): Promise<void> {
  if (aiBusy.value || aiModelsBusy.value) return;
  aiModelsBusy.value = true;
  aiModelsError.value = "";
  try {
    const models = await aiModelsDraft({
      kind: aiForm.kind,
      base_url: aiForm.base_url.trim() || null,
      model: null,
      api_key: aiForm.api_key.trim() || null,
    });
    aiModelsView.value = models;
    aiModelFilter.value = "";
    aiModelOptions.value = models.models;
    if (!aiForm.model.trim() && aiModelOptions.value.length) {
      aiForm.model = aiModelOptions.value[0];
    }
  } catch (reason) {
    aiModelsView.value = null;
    aiModelOptions.value = [];
    aiModelsError.value = aiFailureText(reason);
  } finally {
    aiModelsBusy.value = false;
  }
}

async function probeAi(): Promise<void> {
  if (aiBusy.value) return;
  aiBusy.value = true;
  aiError.value = "";
  aiModelsError.value = "";
  aiProbeResult.value = null;
  try {
    try {
      const models = await aiModelsDraft({
        kind: aiForm.kind,
        base_url: aiForm.base_url.trim() || null,
        model: null,
        api_key: aiForm.api_key.trim() || null,
      });
      aiModelsView.value = models;
      aiModelFilter.value = "";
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

function dismissAiKeyClear(): void {
  aiKeyClearPending.value = false;
  focusAfterClear(aiKeyClearButton);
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
    focusAfterClear(aiKeyClearButton);
  }
}

async function onCheckUpdate(): Promise<void> {
  if (updateState.value === "checking" || updateState.value === "installing" || updateFlow.installing.value) return;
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
  if (updateState.value === "installing" || updateFlow.installing.value) return;
  updateFlow.installing.value = true;
  updateState.value = "installing";
  updateError.value = "";
  try {
    await installUpdate();
    updateFlow.installed.value = true;
    updateState.value = "installed";
  } catch (reason) {
    updateState.value = "found";
    updateError.value = String(reason);
  } finally {
    updateFlow.installing.value = false;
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
  savePrefs({ ...LAYOUT_DEFAULTS });
  toast(t("settingLayoutResetDone"));
}

function requestClearCache(): void {
  cachePending.value = true;
}

function confirmClearCache(): void {
  cachePending.value = false;
  localStorage.removeItem("dbcanon.v3.cache");
  toast(t("settingCacheDone"));
}

function maskHome(path: string): string {
  return path
    .replace(/^[A-Za-z]:[\\/]Users[\\/][^\\/]+/i, "~")
    .replace(/^\/home\/[^/]+/, "~")
    .replace(/^\/Users\/[^/]+/, "~");
}

const keychainReady = computed(() =>
  Boolean(window.__TAURI_INTERNALS__ ?? window.__DBCANON_INVOKE__ ?? window.__GOV_INVOKE__),
);

const secretCount = computed(() => {
  let count = 0;
  if (aiView.value?.has_key) count += 1;
  if (notify.value?.smtp?.has_password) count += 1;
  count += (notify.value?.webhooks ?? []).filter((item) => item.url_masked).length;
  return count;
});

const keychainStatus = computed(() => {
  if (!keychainReady.value) return t("settingSecretUnavailable");
  const count = secretCount.value;
  return `${t("settingSecretReady")} · ${count ? t("settingSecretCount", count) : t("settingSecretNone")}`;
});

async function copyDiagnostics(): Promise<void> {
  const features: string[] = [];
  if (aiView.value?.feature_enabled) features.push(t("settingsAi"));
  if (lineageEnabled.value) features.push(t("navLineage"));
  const logPath = logView.value?.path ?? "";
  const lines = [
    `dbcanon ${version.value}`,
    t("aboutDiagOs", versionTarget.value || "—", resolvedTheme.value, state.lang),
    t("aboutDiagFeatures", features.length ? features.join(t("listSep")) : t("aboutDiagNone")),
    t("aboutDiagDriver", activeConnection.value?.type_key ?? t("aboutDiagNone")),
    t("aboutDiagLog", logPath ? maskHome(logPath) : t("aboutDiagNone")),
  ];
  await copyText(lines.join("\n"));
  toast(t("toastCopied"));
}

const notifyDirty = computed(() => {
  const view = notify.value;
  if (!view) return false;
  const smtp = view.smtp;
  const savedTo = (smtp?.to ?? []).join(", ");
  const smtpDirty =
    smtpForm.host !== (smtp?.host ?? "") ||
    smtpForm.port.trim() !== (smtp?.port ? String(smtp.port) : "") ||
    smtpForm.security !== (smtp?.security ?? "starttls") ||
    smtpForm.username !== (smtp?.username ?? "") ||
    smtpForm.from !== (smtp?.from ?? "") ||
    smtpForm.to !== savedTo ||
    smtpForm.password.trim() !== "";
  const webhookDirty = webhookForm.value.some(
    (item) => item.id === null || item.remove || item.url.trim() !== "" || item.name !== item.savedName,
  );
  return smtpDirty || webhookDirty;
});

const aiDirty = computed(() => {
  const view = aiView.value;
  if (!view) return false;
  return (
    aiForm.kind !== normalizeAiKind(view.kind) ||
    aiForm.base_url !== (view.base_url ?? "") ||
    aiForm.model !== (view.model ?? "") ||
    aiForm.api_key.trim() !== "" ||
    aiForm.lineage_enabled !== (view.lineage_enabled === true)
  );
});

const settingsDirty = computed(() => notifyDirty.value || aiDirty.value);

const paneDirty = computed(() => (active.value === "notify" ? notifyDirty.value : active.value === "ai" ? aiDirty.value : false));

const saveBusy = computed(() => notifyBusy.value || aiBusy.value || updateFlow.installing.value || dataPathBusy.value);

const saveLabel = computed(() => (active.value === "notify" ? t("settingNotifySave") : t("settingAiSave")));

function saveActivePane(): void {
  if (active.value === "notify") {
    void saveNotify();
    return;
  }
  if (active.value === "ai") void saveAi();
}

function requestClose(): void {
  if (saveBusy.value) return;
  if (settingsDirty.value) {
    discardPending.value = true;
    return;
  }
  state.settingsOpen = false;
}

function discardAndClose(): void {
  discardPending.value = false;
  state.settingsOpen = false;
}

const settingsModal = useModal({
  open: settingsOpen,
  container: sheetEl,
  busy: saveBusy,
  dirty: () => settingsDirty.value,
  confirmDiscard: () => false,
  onClose: () => requestClose(),
});

const dataConfirmModal = useModal({
  open: computed({
    get: () => pendingRoot.value !== null,
    set: (open: boolean) => {
      if (!open) pendingRoot.value = null;
    },
  }),
  container: dataConfirmEl,
  busy: dataPathBusy,
  onClose: () => {
    pendingRoot.value = null;
  },
});

const smtpClearModal = useModal({
  open: smtpClearPending,
  container: smtpClearEl,
  busy: notifyBusy,
  onClose: () => dismissSmtpClear(),
});

const aiKeyClearModal = useModal({
  open: aiKeyClearPending,
  container: aiKeyClearEl,
  busy: aiBusy,
  onClose: () => dismissAiKeyClear(),
});

const cacheModal = useModal({
  open: cachePending,
  container: cacheEl,
  onClose: () => {
    cachePending.value = false;
  },
});

const discardModal = useModal({
  open: discardPending,
  container: discardEl,
  onClose: () => {
    discardPending.value = false;
  },
});

const THEME_ITEMS = computed<TabItem[]>(() => [
  { value: "light", label: t("settingThemeLight") },
  { value: "dark", label: t("settingThemeDark") },
  { value: "system", label: t("settingThemeSystem") },
]);

const DENSITY_ITEMS = computed<TabItem[]>(() => [
  { value: "comfort", label: t("settingDensityComfort") },
  { value: "compact", label: t("settingDensityCompact") },
]);

const SCAN_INTERVAL_ITEMS = computed<TabItem[]>(() =>
  AUTO_SCAN_INTERVALS.map((item) => ({
    value: item.value,
    label: t(item.labelKey),
    disabled: !prefs.autoScan,
  })),
);

const UPDATE_INTERVAL_ITEMS = computed<TabItem[]>(() =>
  AUTO_UPDATE_INTERVALS.map((item) => ({
    value: item.value,
    label: t(item.labelKey),
    disabled: !prefs.autoUpdateCheck,
  })),
);

const ABOUT_TABS = computed<TabItem[]>(() => [
  { value: "updates", label: t("settingsUpdates") },
  { value: "about", label: t("settingsAbout") },
]);

function applyThemeChoice(value: string): void {
  setTheme(value as ThemeChoice);
}

function applyDensity(value: string): void {
  state.density = value === "compact" ? "compact" : "comfort";
}

function applyScanInterval(value: string): void {
  const item = AUTO_SCAN_INTERVALS.find((option) => option.value === value);
  if (item) savePrefs({ autoScanInterval: item.value });
}

function applyUpdateInterval(value: string): void {
  const item = AUTO_UPDATE_INTERVALS.find((option) => option.value === value);
  if (item) savePrefs({ autoUpdateInterval: item.value });
}

onMounted(async () => {
  void loadAi();
  void loadNotify();
  void loadAgent();
  void loadPathSettings();
  try {
    const info = await appVersion();
    version.value = info.version;
    versionTarget.value = info.target;
  } catch {
    version.value = "—";
    versionTarget.value = "";
  }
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
              <input v-model="search" class="tree-search-input" type="text" :placeholder="t('settingsSearch')" />
            </div>
            <button
              v-for="section in visibleSections"
              :key="section.key"
              class="settings-nav-btn"
              :class="{ active: active === section.key }"
              @click="pick(section.key)"
            >
              <span class="settings-nav-ico"><Icon :name="section.icon" :size="14" /></span>
              <span>{{ t(section.label) }}</span>
            </button>
          </div>

          <div class="settings-pane" :class="{ 'settings-pane-fixed': activeSection.manual }">
            <div class="settings-pane-scroll">
              <div class="settings-pane-head">
                <div class="settings-pane-title">{{ t(activeLabel) }}</div>
                <div class="section-note">{{ paneHint }}</div>
              </div>

              <template v-if="active === 'general'">
                <div class="settings-group">
                  <h3 class="settings-group-title">{{ t("settingsLanguage") }}</h3>
                  <div class="setting-row">
                    <span class="setting-label">{{ t("settingLangUi") }}</span>
                    <select class="select" :value="state.lang" @change="setLang(($event.target as HTMLSelectElement).value as 'zh' | 'en')">
                      <option value="zh">{{ t("settingLangZh") }}</option>
                      <option value="en">{{ t("settingLangEn") }}</option>
                    </select>
                  </div>
                </div>
                <div class="settings-group">
                  <h3 class="settings-group-title">{{ t("settingsAppearance") }}</h3>
                  <div class="setting-row">
                    <span class="setting-label">{{ t("settingTheme") }}</span>
                    <SegmentedTabs
                      :model-value="state.theme"
                      :items="THEME_ITEMS"
                      size="sm"
                      :aria-label="t('settingTheme')"
                      @update:model-value="applyThemeChoice"
                    />
                  </div>
                  <div class="setting-row">
                    <div>
                      <div class="setting-label">{{ t("settingAccentColor") }}</div>
                      <div class="setting-help">{{ t("settingAccentColorHint") }}</div>
                    </div>
                    <div class="accent-picker">
                      <button
                        v-for="swatch in ACCENT_PRESETS"
                        :key="swatch.id"
                        type="button"
                        class="accent-dot"
                        :class="{ active: (prefs.accentColor || '').toLowerCase() === swatch.hex, default: !swatch.hex }"
                        :style="swatch.hex ? { '--swatch': swatch.hex } : undefined"
                        :title="swatch.hex ? swatch.label : t('settingAccentDefault')"
                        :aria-label="swatch.hex ? swatch.label : t('settingAccentDefault')"
                        @click="applyAccentColor(swatch.hex)"
                      ></button>
                      <label class="accent-custom" :title="t('settingAccentCustom')">
                        <input
                          type="color"
                          :value="prefs.accentColor || (resolvedTheme === 'dark' ? '#5e6ad2' : '#007aff')"
                          :aria-label="t('settingAccentCustom')"
                          @input="applyAccentColor(($event.target as HTMLInputElement).value)"
                        />
                        <span class="mono">{{ prefs.accentColor || t("settingAccentDefault") }}</span>
                      </label>
                    </div>
                  </div>
                  <div class="setting-row">
                    <span class="setting-label">{{ t("settingDensity") }}</span>
                    <SegmentedTabs
                      :model-value="state.density"
                      :items="DENSITY_ITEMS"
                      size="sm"
                      :aria-label="t('settingDensity')"
                      @update:model-value="applyDensity"
                    />
                  </div>
                  <div class="setting-row">
                    <span class="setting-label">{{ t("settingNullBars") }}</span>
                    <GovSwitch
                      :model-value="prefs.nullBars"
                      label=""
                      :aria-label="t('settingNullBars')"
                      @update:model-value="savePrefs({ nullBars: !prefs.nullBars })"
                    />
                  </div>
                  <div class="setting-row">
                    <span class="setting-label">{{ t("settingConfidence") }}</span>
                    <GovSwitch
                      :model-value="prefs.confidence"
                      label=""
                      :aria-label="t('settingConfidence')"
                      @update:model-value="savePrefs({ confidence: !prefs.confidence })"
                    />
                  </div>
                  <div class="setting-row">
                    <div>
                      <div class="setting-label">{{ t("settingLayoutAdjust") }}</div>
                      <div class="setting-help">{{ t("settingLayoutAdjustHint") }}</div>
                    </div>
                    <button class="btn btn-sm" @click="resetLayout()">{{ t("settingLayoutReset") }}</button>
                  </div>
                </div>
                <div class="settings-group">
                  <h3 class="settings-group-title">{{ t("settingsEditor") }}</h3>
                  <div class="setting-row">
                    <span class="setting-label">{{ t("settingEditorSize") }}</span>
                    <input
                      class="input"
                      type="number"
                      step="0.5"
                      :value="prefs.editorSize"
                      @change="savePrefs({ editorSize: Number(($event.target as HTMLInputElement).value) || 12.5 })"
                    />
                  </div>
                  <div class="setting-row">
                    <span class="setting-label">{{ t("settingEditorLimit") }}</span>
                    <input
                      class="input"
                      type="number"
                      :value="prefs.defaultLimit"
                      @change="savePrefs({ defaultLimit: Number(($event.target as HTMLInputElement).value) || 200 })"
                    />
                  </div>
                  <div class="setting-row">
                    <span class="setting-label">{{ t("settingEditorTimeout") }}</span>
                    <input
                      class="input"
                      type="number"
                      :value="prefs.defaultTimeout"
                      @change="savePrefs({ defaultTimeout: Number(($event.target as HTMLInputElement).value) || 30 })"
                    />
                  </div>
                  <div class="setting-row">
                    <span class="setting-label">{{ t("settingEditorValidate") }}</span>
                    <GovSwitch
                      :model-value="prefs.validate"
                      label=""
                      :aria-label="t('settingEditorValidate')"
                      @update:model-value="savePrefs({ validate: !prefs.validate })"
                    />
                  </div>
                </div>
                <div class="settings-group">
                  <h3 class="settings-group-title">{{ t("settingsNavigation") }}</h3>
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
                    <GovSwitch
                      :model-value="prefs.showTemp"
                      label=""
                      :aria-label="t('settingNavTemp')"
                      @update:model-value="savePrefs({ showTemp: !prefs.showTemp })"
                    />
                  </div>
                  <div class="setting-row">
                    <span class="setting-label">{{ t("settingNavKeys") }}</span>
                    <span class="mono setting-shortcut-value">{{ t("settingNavKeysValue") }}</span>
                  </div>
                </div>
              </template>

              <template v-else-if="active === 'data'">
                <div class="settings-group">
                  <h3 class="settings-group-title">{{ t("settingsData") }}</h3>
                  <div class="setting-row setting-row-path">
                    <div>
                      <div class="setting-label">{{ t("settingDataDir") }}</div>
                      <div class="setting-help">{{ t("settingPathHint") }}</div>
                      <div class="setting-help">{{ t("settingPathMigrateNote") }}</div>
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
                  <p v-if="dataPathError" class="setting-inline-error" role="alert">
                    <Icon name="alert" :size="12" />
                    <span>{{ dataPathError }}</span>
                  </p>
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
                  <p v-if="archivePathError" class="setting-inline-error" role="alert">
                    <Icon name="alert" :size="12" />
                    <span>{{ archivePathError }}</span>
                  </p>
                </div>

                <div class="settings-group">
                  <h3 class="settings-group-title">{{ t("settingAutoScan") }}</h3>
                  <div class="setting-row">
                    <div>
                      <div class="setting-label">{{ t("settingAutoScan") }}</div>
                      <div class="setting-help">
                        {{ prefs.autoScan ? t("settingAutoScanHint") : t("settingAutoScanOffHint") }}
                      </div>
                    </div>
                    <GovSwitch
                      :model-value="prefs.autoScan"
                      label=""
                      :aria-label="t('settingAutoScan')"
                      @update:model-value="savePrefs({ autoScan: !prefs.autoScan })"
                    />
                  </div>
                  <div class="setting-row">
                    <span class="setting-label">{{ t("settingAutoScanInterval") }}</span>
                    <SegmentedTabs
                      :model-value="prefs.autoScanInterval"
                      :items="SCAN_INTERVAL_ITEMS"
                      size="sm"
                      class="wrap"
                      :aria-label="t('settingAutoScanInterval')"
                      @update:model-value="applyScanInterval"
                    />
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
                      class="setting-status"
                      :class="scanStatus.lastScanOk ? 'ok' : 'issue'"
                      role="status"
                    >
                      <Icon :name="scanStatus.lastScanOk ? 'check' : 'alert'" :size="12" />
                      <span>{{ scanStatus.lastScanOk ? t("settingScanOk") : t("settingScanFailed") }}</span>
                    </span>
                  </div>
                  <p v-if="scanStatus.lastScanAt && !scanStatus.lastScanOk && scanStatus.lastScanError" class="setting-inline-error" role="alert">
                    <Icon name="alert" :size="12" />
                    <span>{{ scanStatus.lastScanError }}</span>
                  </p>
                  <div v-if="prefs.autoScan" class="setting-row">
                    <div>
                      <div class="setting-label">{{ t("settingNextAutoScan") }}</div>
                      <div class="setting-help">
                        {{ scanStatus.nextAutoScanAt ? formatStamp(scanStatus.nextAutoScanAt, state.lang) : "—" }}
                      </div>
                    </div>
                  </div>
                </div>

                <div class="settings-group">
                  <h3 class="settings-group-title">{{ t("settingRunLog") }}</h3>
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
                  <p v-if="logError" class="setting-inline-error" role="alert">
                    <Icon name="alert" :size="12" />
                    <span>{{ logError }}</span>
                  </p>
                  <div v-if="logView" class="well setting-log-view">
                    <div class="setting-log-head">
                      <span class="mono section-note">{{ maskHome(logView.path) }}</span>
                      <span class="section-note">{{ t("settingRunLogLines", logView.lines) }}</span>
                    </div>
                    <pre v-if="logView.text" class="setting-log-text">{{ logView.text }}</pre>
                    <p v-else class="section-note">{{ t("settingRunLogEmpty") }}</p>
                  </div>
                </div>

                <div class="settings-group">
                  <h3 class="settings-group-title">{{ t("settingSecret") }}</h3>
                  <div class="setting-row">
                    <div>
                      <div class="setting-label">{{ t("settingSecret") }}</div>
                      <div class="setting-help">{{ t("settingSecretOn") }}</div>
                    </div>
                    <span class="setting-status" :class="keychainReady ? 'ok' : 'warn'" role="status">
                      <Icon :name="keychainReady ? 'lock' : 'alert'" :size="12" />
                      <span>{{ keychainStatus }}</span>
                    </span>
                  </div>
                  <div class="setting-row">
                    <div>
                      <div class="setting-label">{{ t("settingCache") }}</div>
                      <div class="setting-help">{{ t("settingCacheClearBody") }}</div>
                    </div>
                    <button class="btn btn-sm" @click="requestClearCache()">{{ t("settingCache") }}</button>
                  </div>
                </div>
              </template>

              <template v-else-if="active === 'notify'">
                <div class="settings-group">
                  <h3 class="settings-group-title">{{ t("settingSmtpHost") }}</h3>
                  <div class="setting-row">
                    <label class="setting-label" for="smtp-host">{{ t("settingSmtpHost") }}</label>
                    <input
                      id="smtp-host"
                      ref="smtpHostInput"
                      v-model="smtpForm.host"
                      class="input mono"
                      type="text"
                      autocomplete="off"
                      placeholder="smtp.example.com"
                      :aria-invalid="smtpError ? 'true' : undefined"
                      :aria-describedby="smtpError ? 'smtp-host-error' : undefined"
                    />
                  </div>
                  <p v-if="smtpError" id="smtp-host-error" class="setting-inline-error" role="alert">
                    <Icon name="alert" :size="12" />
                    <span>{{ smtpError }}</span>
                  </p>
                  <div class="setting-row">
                    <label class="setting-label" for="smtp-port">{{ t("settingSmtpSecurity") }}</label>
                    <div class="setting-field-row">
                      <input
                        id="smtp-port"
                        v-model="smtpForm.port"
                        class="input mono setting-port-input"
                        type="text"
                        inputmode="numeric"
                        autocomplete="off"
                        placeholder="587"
                        :aria-label="t('settingSmtpPort')"
                      />
                      <select v-model="smtpForm.security" class="select setting-security-select" :aria-label="t('settingSmtpSecurity')">
                        <option value="starttls">STARTTLS</option>
                        <option value="tls">TLS</option>
                        <option value="plain">PLAIN</option>
                      </select>
                    </div>
                  </div>
                  <p v-if="smtpForm.security === 'plain'" class="cw-warn" role="status">
                    <Icon name="alert" :size="12" />
                    <span>{{ t("settingSmtpPlainWarn") }}</span>
                  </p>
                  <div class="setting-row">
                    <label class="setting-label" for="smtp-user">{{ t("settingSmtpUser") }}</label>
                    <input id="smtp-user" v-model="smtpForm.username" class="input mono" type="text" autocomplete="off" />
                  </div>
                  <div class="setting-row">
                    <label class="setting-label" for="smtp-password">{{ t("settingSmtpPassword") }}</label>
                    <input
                      id="smtp-password"
                      v-model="smtpForm.password"
                      class="input"
                      type="password"
                      autocomplete="off"
                      :placeholder="notify?.smtp?.has_password ? t('settingSecretSaved') : t('settingSecretAbsent')"
                    />
                  </div>
                  <div class="setting-row">
                    <label class="setting-label" for="smtp-from">{{ t("settingSender") }}</label>
                    <input id="smtp-from" v-model="smtpForm.from" class="input mono" type="text" autocomplete="off" placeholder="dbcanon@example.com" />
                  </div>
                  <div class="setting-row">
                    <label class="setting-label" for="smtp-to">{{ t("settingMailTo") }}</label>
                    <input id="smtp-to" v-model="smtpForm.to" class="input mono" type="text" autocomplete="off" placeholder="dba@example.com, owner@example.com" />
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
                </div>

                <div class="settings-group">
                  <h3 class="settings-group-title">{{ t("settingWebhook") }}</h3>
                  <div class="setting-row">
                    <div>
                      <div class="setting-label">{{ t("settingWebhook") }}</div>
                      <div class="setting-help">{{ t("settingNotifySecretHint") }}</div>
                    </div>
                    <button class="btn btn-sm" @click="addWebhook()">{{ t("settingWebhookAdd") }}</button>
                  </div>
                  <div v-for="(hook, index) in visibleWebhooks" :key="hook.id ?? `new-${index}`" class="setting-row">
                    <span class="setting-label">{{ t("settingWebhookKind") }}</span>
                    <div class="setting-webhook-row">
                      <select v-model="hook.kind" class="select setting-webhook-kind" :aria-label="t('settingWebhookKind')">
                        <option v-for="kind in WEBHOOK_KINDS" :key="kind" :value="kind">{{ kind }}</option>
                      </select>
                      <input v-model="hook.name" class="input setting-webhook-name" type="text" autocomplete="off" :placeholder="t('settingWebhookName')" />
                      <input
                        v-model="hook.url"
                        class="input mono setting-webhook-url"
                        type="text"
                        autocomplete="off"
                        :placeholder="hook.masked || t('settingWebhookUrl')"
                      />
                      <button class="btn btn-sm" @click="removeWebhook(hook)">{{ t("settingWebhookRemove") }}</button>
                    </div>
                  </div>
                  <p v-if="!visibleWebhooks.length" class="section-note">{{ t("settingNotifyEmpty") }}</p>
                </div>

                <div class="settings-group">
                  <h3 class="settings-group-title">{{ t("settingNotifyPolicy") }}</h3>
                  <div class="setting-row">
                    <div>
                      <div class="setting-label">{{ t("settingNotifyPolicy") }}</div>
                      <div class="setting-help">
                        {{ notify?.policy.send_on_new_issues ? t("patrolPolicyNew") : "—" }} ·
                        {{ notify?.policy.send_on_structural_changes ? t("patrolPolicyStructural") : "—" }}
                      </div>
                    </div>
                    <button class="btn btn-sm" @click="goPatrol()">{{ t("settingNotifyPolicyGo") }}</button>
                  </div>
                </div>

                <div class="settings-group">
                  <h3 class="settings-group-title">{{ t("settingTestMail") }}</h3>
                  <div class="setting-row">
                    <div>
                      <div class="setting-label">{{ t("settingTestMail") }}</div>
                      <div class="setting-help">{{ t("settingTestMailHint") }}</div>
                    </div>
                    <button class="btn btn-sm btn-teal" :disabled="notifyBusy" @click="sendNotifyTest()">
                      {{ t("settingTestMail") }}
                    </button>
                  </div>
                  <div v-for="result in notifyResults" :key="result.channel" class="setting-status" :class="result.ok ? 'ok' : 'issue'" role="status">
                    <Icon :name="result.ok ? 'check' : 'alert'" :size="12" />
                    <span>{{ result.message }}</span>
                  </div>
                  <p v-if="notifyError" class="setting-inline-error" role="alert">
                    <Icon name="alert" :size="12" />
                    <span>{{ notifyError }}</span>
                  </p>
                </div>
              </template>

              <template v-else-if="active === 'ai'">
                <div v-if="aiView && !aiView.feature_enabled" class="gov-banner">
                  {{ t("settingAiFeatureOff") }}
                </div>
                <div class="settings-group">
                  <div class="settings-group-head">
                    <h3 class="settings-group-title">{{ t("settingGroupAiProvider") }}</h3>
                    <span class="ai-state-pill" :class="{ on: aiForm.kind !== 'disabled' }">
                      {{ aiForm.kind !== "disabled" ? t("settingAiStateOn") : t("settingAiStateOff") }}
                    </span>
                  </div>
                  <div class="setting-row setting-row-stack">
                    <div>
                      <div class="setting-label">{{ t("settingAiPresets") }}</div>
                      <div class="setting-help">{{ t("settingAiPresetsHint") }}</div>
                    </div>
                    <div class="ai-preset-grid">
                      <button
                        v-for="preset in AI_PRESETS"
                        :key="preset.id"
                        type="button"
                        class="ai-preset-pill"
                        :class="{ active: isAiPresetActive(preset) }"
                        @click="applyAiPreset(preset)"
                      >
                        {{ preset.label }}
                      </button>
                    </div>
                  </div>
                  <div class="setting-row">
                    <span class="setting-label">{{ t("settingAiFormat") }}</span>
                    <div class="setting-model-control ai-wide-control">
                      <select v-model="aiForm.kind" class="select" :aria-label="t('settingAiFormat')">
                        <option v-for="kind in AI_FORMATS" :key="kind" :value="kind">{{ aiFormatLabel(kind) }}</option>
                      </select>
                      <span class="section-note">{{ t("settingAiFormatHint") }}</span>
                    </div>
                  </div>
                  <div class="setting-row">
                    <span class="setting-label">{{ t("settingAiBaseUrl") }}</span>
                    <input v-model="aiForm.base_url" class="input mono ai-wide-input" type="text" autocomplete="off" :placeholder="aiBasePlaceholder" />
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
                          :type="aiKeyVisible ? 'text' : 'password'"
                          autocomplete="off"
                          :placeholder="t('settingAiKeyPlaceholder')"
                        />
                        <button
                          type="button"
                          class="btn btn-sm"
                          @click="aiKeyVisible = !aiKeyVisible"
                        >
                          {{ aiKeyVisible ? t("settingAiKeyHide") : t("settingAiKeyShow") }}
                        </button>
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
                    <span class="setting-label">{{ t("settingAiModel") }}</span>
                    <div class="setting-model-control ai-wide-control">
                      <div class="ai-model-row">
                        <input
                          v-model="aiForm.model"
                          class="input mono"
                          type="text"
                          list="ai-model-options"
                          autocomplete="off"
                          :placeholder="aiModelPlaceholder"
                        />
                        <button
                          type="button"
                          class="btn btn-sm"
                          :disabled="aiBusy || aiModelsBusy || aiForm.kind === 'disabled'"
                          @click="fetchAiModels()"
                        >
                          {{ aiModelsBusy ? t("settingAiFetchingModels") : t("settingAiFetchModels") }}
                        </button>
                      </div>
                      <datalist id="ai-model-options">
                        <option v-for="model in aiModelOptions" :key="model" :value="model"></option>
                      </datalist>
                      <input
                        v-if="aiModelOptions.length > 8"
                        v-model="aiModelFilter"
                        class="input input-sm"
                        type="text"
                        :placeholder="t('settingAiModelSearchPlaceholder')"
                      />
                      <select
                        v-if="aiModelOptions.length"
                        v-model="aiForm.model"
                        class="select mono ai-model-select"
                        :aria-label="t('settingAiModelSelectPlaceholder')"
                      >
                        <option value="" disabled>{{ t("settingAiModelSelectPlaceholder") }}</option>
                        <option v-for="model in filteredAiModelOptions" :key="model" :value="model">{{ model }}</option>
                      </select>
                      <span v-if="aiModelsView" class="section-note">
                        {{ aiModelOptions.length ? t("settingAiModelsReady", aiModelOptions.length) : t("settingAiModelsManual") }}
                      </span>
                    </div>
                  </div>
                  <p v-if="aiModelsError" class="ai-status ai-status-warn" role="status">
                    <Icon name="alert" :size="13" />
                    <span>{{ t("settingAiModelsFailed", aiModelsError) }}</span>
                  </p>
                  <div class="setting-row">
                    <div>
                      <div class="setting-label">{{ t("settingAiTest") }}</div>
                      <div class="setting-help">{{ t("settingAiTestHint") }}</div>
                    </div>
                    <button class="btn btn-sm btn-teal" :disabled="aiBusy" @click="probeAi()">{{ t("settingAiTest") }}</button>
                  </div>
                  <p class="section-note">{{ t("settingAiPrivacy") }}</p>
                  <div
                    v-if="aiKeyOrphanPrompt"
                    class="ai-orphan"
                    role="alertdialog"
                    :aria-label="t('settingAiKeyOrphanBody')"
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
                    <button
                      v-if="aiForm.kind !== 'disabled' && aiForm.lineage_enabled"
                      type="button"
                      class="btn btn-sm btn-quiet"
                      @click="state.settingsOpen = false; go('lineage')"
                    >
                      {{ t("settingAiOpenLineage") }}
                    </button>
                  </p>
                  <p v-if="aiProbeResult && aiForm.kind !== 'disabled' && !aiForm.lineage_enabled" class="ai-status ai-status-warn" role="status">
                    <Icon name="alert" :size="13" />
                    <span>{{ t("settingAiLineageOffHint") }}</span>
                  </p>
                  <p v-if="aiError" class="ai-status ai-status-issue" role="alert">
                    <Icon name="alert" :size="13" />
                    <span>{{ aiError }}</span>
                  </p>
                </div>
                <div class="settings-group">
                  <h3 class="settings-group-title">{{ t("settingGroupLineage") }}</h3>
                  <div class="setting-row">
                    <span class="setting-label">{{ t("settingLineageToggle") }}</span>
                    <GovSwitch
                      :model-value="aiForm.lineage_enabled"
                      label=""
                      :aria-label="t('settingLineageToggle')"
                      :disabled="aiBusy"
                      @update:model-value="aiForm.lineage_enabled = !aiForm.lineage_enabled"
                    />
                  </div>
                  <p class="section-note">{{ t("settingLineageToggleHint") }}</p>
                </div>
              </template>

              <template v-else-if="active === 'agents'">
                <div class="settings-group">
                  <h3 class="settings-group-title">{{ t("settingAgentClient") }}</h3>
                  <div class="setting-row">
                    <span class="setting-label">{{ t("settingAgentCli") }}</span>
                    <span class="mono section-note">{{ agentEnvView?.cli_path ?? t("settingAgentCliMissing") }}</span>
                  </div>
                  <div class="setting-row">
                    <label class="setting-label" for="agent-target">{{ t("settingAgentTarget") }}</label>
                    <select id="agent-target" v-model="agentTarget" class="select" @change="loadAgent()">
                      <option v-for="item in AGENT_TARGETS" :key="item" :value="item">{{ item }}</option>
                    </select>
                  </div>
                  <div class="setting-row">
                    <div>
                      <div class="setting-label">{{ t("settingAgentReadonly") }}</div>
                      <div class="setting-help">{{ t("settingAgentReadonlyHint") }}</div>
                    </div>
                    <GovSwitch
                      :model-value="agentReadonly"
                      label=""
                      :aria-label="t('settingAgentReadonly')"
                      @update:model-value="toggleAgentReadonly()"
                    />
                  </div>
                  <p v-if="agentEnvView" class="section-note">{{ agentEnvView.hint }}</p>
                </div>
                <div class="settings-group">
                  <h3 class="settings-group-title">{{ t("settingAgentMcp") }}</h3>
                  <div class="setting-row">
                    <span class="setting-label">{{ t("settingAgentFile") }}</span>
                    <span class="mono section-note">{{ agentConfigView?.suggested_path ?? "—" }}</span>
                  </div>
                  <div class="setting-row">
                    <span class="setting-label">{{ t("settingAgentCommand") }}</span>
                    <span class="mono section-note">{{ agentConfigView?.command ?? "—" }}</span>
                  </div>
                  <p v-if="agentConfigView" class="section-note">{{ agentConfigView.note }}</p>
                  <VimViewer
                    v-if="agentConfigView"
                    :text="agentConfigView.content"
                    :filename="agentConfigView.suggested_path"
                    max-height="220px"
                  />
                  <div class="patrol-detail-actions">
                    <button class="btn btn-sm btn-teal" :disabled="agentBusy || !agentConfigView" @click="copyAgentConfig()">
                      {{ t("settingAgentCopyConfig") }}
                    </button>
                    <button class="btn btn-sm" :disabled="agentBusy || !agentConfigView" @click="loadAgent()">
                      {{ t("retry") }}
                    </button>
                  </div>
                  <p v-if="agentError" class="setting-inline-error" role="alert">
                    <Icon name="alert" :size="12" />
                    <span>{{ agentError }}</span>
                  </p>
                </div>
              </template>

              <template v-else>
                <SegmentedTabs
                  v-model="aboutTab"
                  :items="ABOUT_TABS"
                  size="sm"
                  class="setting-sub-tabs"
                  :aria-label="t('settingsUpdatesAbout')"
                />

                <template v-if="aboutTab === 'updates'">
                  <div class="settings-group">
                    <h3 class="settings-group-title">{{ t("settingsUpdates") }}</h3>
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
                      <GovSwitch
                        :model-value="prefs.autoUpdateCheck"
                        label=""
                        :aria-label="t('settingAutoUpdate')"
                        @update:model-value="savePrefs({ autoUpdateCheck: !prefs.autoUpdateCheck })"
                      />
                    </div>
                    <div class="setting-row">
                      <span class="setting-label">{{ t("settingAutoUpdateInterval") }}</span>
                      <SegmentedTabs
                        :model-value="prefs.autoUpdateInterval"
                        :items="UPDATE_INTERVAL_ITEMS"
                        size="sm"
                        class="wrap"
                        :aria-label="t('settingAutoUpdateInterval')"
                        @update:model-value="applyUpdateInterval"
                      />
                    </div>
                    <div class="setting-row">
                      <span class="setting-label">{{ t("settingCheckUpdate") }}</span>
                      <div class="setting-field-row">
                        <button
                          class="btn btn-sm"
                          :disabled="updateState === 'checking' || updateState === 'installing' || updateFlow.installing.value"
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
                          :disabled="updateState === 'installing' || updateFlow.installing.value"
                          @click="onInstallUpdate()"
                        >
                          {{ updateState === "installing" ? t("settingUpdateInstalling") : t("settingUpdateInstall") }}
                        </button>
                        <button
                          v-if="updateState === 'installed' || updateFlow.installed.value"
                          class="btn btn-sm btn-teal"
                          @click="restartApp()"
                        >
                          {{ t("updateRestartNow") }}
                        </button>
                      </div>
                    </div>
                    <div v-if="updateInfo?.available" class="well setting-update-well">
                      <p class="setting-update-title">
                        <strong>{{ t("settingUpdateFound", updateInfo.latest ?? "—") }}</strong>
                      </p>
                      <p v-if="updateInfo.published" class="mono section-note setting-update-note">
                        {{ t("settingUpdatePublished", formatDate(updateInfo.published, state.lang)) }}
                      </p>
                      <p v-if="updateInfo.notes" class="section-note setting-update-notes">
                        {{ updateInfo.notes }}
                      </p>
                    </div>
                    <p v-if="updateState === 'installed'" class="section-note" role="status">
                      <Icon name="check" :size="12" />
                      <span>{{ t("updateInstalledHint") }}</span>
                    </p>
                    <p v-else-if="updateState === 'installing'" class="section-note" role="status">
                      <Icon name="scan" :size="12" />
                      <span>{{ t("settingUpdateInstallingHint") }}</span>
                    </p>
                    <p v-if="updateError" class="section-note setting-inline-error" role="alert">
                      <Icon name="alert" :size="12" />
                      <span>{{ updateError }}</span>
                    </p>
                  </div>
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
              </template>
            </div>

            <div v-if="activeSection.manual" class="settings-save-bar">
              <span class="settings-save-state" :class="{ dirty: paneDirty }" role="status">
                <Icon :name="paneDirty ? 'alert' : 'check'" :size="12" />
                <span>{{ paneDirty ? t("settingUnsavedMark") : t("settingUnsavedNone") }}</span>
              </span>
              <button class="btn btn-teal" :disabled="saveBusy" @click="saveActivePane()">{{ saveLabel }}</button>
            </div>
          </div>
        </div>
      </div>
    </div>

    <div v-if="pendingRoot" class="backdrop setting-confirm-backdrop" @click.self="dataConfirmModal.closeFromOverlay()">
      <div
        ref="dataConfirmEl"
        class="modal-sheet setting-confirm-sheet"
        role="dialog"
        aria-modal="true"
        aria-labelledby="data-root-confirm-title"
      >
        <div class="modal-head">
          <div id="data-root-confirm-title" class="modal-title">{{ t("settingPathConfirmTitle") }}</div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" :disabled="dataPathBusy" @click="dataConfirmModal.close()">
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p class="setting-update-title">{{ t("settingPathConfirmBody", pendingRoot.from, pendingRoot.to) }}</p>
          <p v-if="!pendingRoot.info.exists" class="ai-status ai-status-warn" role="status">
            <Icon name="alert" :size="13" />
            <span>{{ t("settingPathConfirmMissing") }}</span>
          </p>
          <p v-if="dataPathError" class="setting-inline-error" role="alert">
            <Icon name="alert" :size="12" />
            <span>{{ dataPathError }}</span>
          </p>
        </div>
        <div class="modal-foot">
          <button class="btn" :disabled="dataPathBusy" @click="dataConfirmModal.close()">{{ t("cancel") }}</button>
          <button class="btn btn-teal" :disabled="dataPathBusy" @click="confirmDataRoot()">
            {{ t("settingPathConfirmApply") }}
          </button>
        </div>
      </div>
    </div>

    <div v-if="smtpClearPending" class="backdrop setting-confirm-backdrop" @click.self="smtpClearModal.closeFromOverlay()">
      <div
        ref="smtpClearEl"
        class="modal-sheet setting-confirm-sheet"
        role="alertdialog"
        aria-modal="true"
        aria-describedby="smtp-clear-body"
        :aria-label="t('settingSmtpClearTitle')"
      >
        <div class="modal-head">
          <div class="modal-title">{{ t("settingSmtpClearTitle") }}</div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="smtpClearModal.close()">
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p id="smtp-clear-body">{{ t("settingSmtpClearBody") }}</p>
        </div>
        <div class="modal-foot">
          <button ref="smtpClearCancel" class="btn" @click="smtpClearModal.close()">{{ t("cancel") }}</button>
          <button class="btn btn-danger" :disabled="notifyBusy" @click="confirmSmtpClear()">
            {{ t("settingSmtpClearConfirm") }}
          </button>
        </div>
      </div>
    </div>

    <div v-if="aiKeyClearPending" class="backdrop setting-confirm-backdrop" @click.self="aiKeyClearModal.closeFromOverlay()">
      <div
        ref="aiKeyClearEl"
        class="modal-sheet setting-confirm-sheet"
        role="alertdialog"
        aria-modal="true"
        aria-describedby="ai-key-clear-body"
        :aria-label="t('settingAiKeyClearTitle')"
      >
        <div class="modal-head">
          <div class="modal-title">{{ t("settingAiKeyClearTitle") }}</div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="aiKeyClearModal.close()">
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p id="ai-key-clear-body">{{ t("settingAiKeyClearBody") }}</p>
        </div>
        <div class="modal-foot">
          <button ref="aiKeyClearCancel" class="btn" @click="aiKeyClearModal.close()">{{ t("cancel") }}</button>
          <button class="btn btn-danger" :disabled="aiBusy" @click="confirmAiKeyClear()">
            {{ t("settingAiKeyClearConfirm") }}
          </button>
        </div>
      </div>
    </div>

    <div v-if="cachePending" class="backdrop setting-confirm-backdrop" @click.self="cacheModal.closeFromOverlay()">
      <div
        ref="cacheEl"
        class="modal-sheet setting-confirm-sheet"
        role="alertdialog"
        aria-modal="true"
        aria-describedby="cache-clear-body"
        :aria-label="t('settingCacheClearTitle')"
      >
        <div class="modal-head">
          <div class="modal-title">{{ t("settingCacheClearTitle") }}</div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="cacheModal.close()">
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p id="cache-clear-body">{{ t("settingCacheClearBody") }}</p>
        </div>
        <div class="modal-foot">
          <button class="btn" @click="cacheModal.close()">{{ t("cancel") }}</button>
          <button class="btn btn-teal" @click="confirmClearCache()">{{ t("settingCacheClearConfirm") }}</button>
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
