<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import changelogRaw from "../../../../../CHANGELOG.md?raw";
import GovSwitch from "../GovSwitch.vue";
import Icon from "../Icon.vue";
import SegmentedTabs from "../SegmentedTabs.vue";
import VimViewer from "../VimViewer.vue";
import { tryCopyText } from "../clipboard";
import { useModal } from "../useModal";
import { updateFlow } from "../UpdateNotice.vue";
import {
  AUTO_UPDATE_INTERVALS,
  appVersion,
  checkUpdate as runUpdateCheck,
  installUpdate,
  restartApp,
  type UpdateCheck as UpdateCheckView,
} from "../../lib/update";
import { connectionSave, openPath, pathCheck, runLogTail, type PathCheckView, type RunLogView } from "../../api";
import {
  agentConfig,
  agentEnv,
  openUrl,
  patrolConfigGet,
  patrolConfigSave,
  type AgentConfigView,
  type AgentEnvView,
  type PatrolView,
} from "../api";
import { CONNECTION_COLOR_SWATCH } from "../connUrl";
import {
  AUTO_SCAN_INTERVALS,
  activeConnection,
  connectionMeta,
  connections,
  lineageEnabled,
  prefs,
  projectRoot,
  refreshConnections,
  resolvedTheme,
  savePrefs,
  scanStatus,
  selectConnection,
  state,
  t,
  toast,
  showToast,
} from "../state";
import { formatDate, formatStamp } from "../time";

const props = defineProps<{
  section: "data" | "agents" | "update";
  secretCount: number;
  aiFeatureEnabled: boolean;
}>();

const emit = defineEmits<{
  dirtyChange: [value: boolean];
  busyChange: [value: boolean];
}>();

let agentSeq = 0;

type TabItem = { value: string; label: string; disabled?: boolean };

const aboutTab = ref<"updates" | "about">("updates");
const version = ref("");
const versionTarget = ref("");
const updateState = ref<"idle" | "latest" | "checking" | "found" | "installing" | "installed">("idle");
const updateInfo = ref<UpdateCheckView | null>(null);
const updateError = ref("");

const cachePending = ref(false);
const cacheEl = ref<HTMLElement | null>(null);
const dataConfirmEl = ref<HTMLElement | null>(null);

const AGENT_TARGETS = ["claude", "cursor", "codex", "windsurf", "antigravity"];
const agentTarget = ref("claude");
const agentReadonly = ref(false);
const agentEnvView = ref<AgentEnvView | null>(null);
const agentConfigView = ref<AgentConfigView | null>(null);
const agentBusy = ref(false);
const agentError = ref("");

type ChangelogSection = { heading: string; items: string[] };
type ChangelogEntry = { id: string; version: string; date: string; sections: ChangelogSection[] };

function stripInlineMd(line: string): string {
  return line
    .replace(/\*\*([^*]+)\*\*/g, "$1")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .trim();
}

function parseChangelog(raw: string): ChangelogEntry[] {
  const entries: ChangelogEntry[] = [];
  let current: ChangelogEntry | null = null;
  let section: ChangelogSection | null = null;
  for (const rawLine of raw.split(/\r?\n/)) {
    const line = rawLine.trimEnd();
    const versionMatch = line.match(/^##\s+\[([^\]]+)\](?:\s*-\s*(.+))?$/);
    if (versionMatch) {
      current = {
        id: `${versionMatch[1]}-${entries.length}`,
        version: versionMatch[1].trim(),
        date: (versionMatch[2] ?? "").trim(),
        sections: [],
      };
      entries.push(current);
      section = null;
      continue;
    }
    if (!current) continue;
    const sectionMatch = line.match(/^###\s+(.+)$/);
    if (sectionMatch) {
      section = { heading: sectionMatch[1].trim(), items: [] };
      current.sections.push(section);
      continue;
    }
    const bulletMatch = line.match(/^\s*-\s+(.+)$/);
    if (bulletMatch && section) {
      const cleaned = stripInlineMd(bulletMatch[1]);
      if (cleaned) section.items.push(cleaned);
    }
  }
  return entries.filter((entry) => entry.sections.some((sec) => sec.items.length > 0));
}

const changelogEntries = computed(() => parseChangelog(changelogRaw));
const changelogMode = ref<"structured" | "raw">("structured");
const changelogOpen = ref<Record<string, boolean>>({});

watch(
  changelogEntries,
  (list) => {
    if (!list.length) return;
    if (Object.keys(changelogOpen.value).length === 0) {
      changelogOpen.value = { [list[0].id]: true };
    }
  },
  { immediate: true },
);

function toggleChangelogEntry(id: string): void {
  changelogOpen.value = { ...changelogOpen.value, [id]: !changelogOpen.value[id] };
}

function setAllChangelog(open: boolean): void {
  const next: Record<string, boolean> = {};
  for (const entry of changelogEntries.value) next[entry.id] = open;
  changelogOpen.value = next;
}

const ABOUT_LINKS = [
  { key: "github", label: "aboutGithub", url: "https://github.com/xueyue1113/dbcanon" },
  { key: "site", label: "aboutSite", url: "https://xueyue.zckj.store" },
  { key: "releases", label: "aboutReleases", url: "https://github.com/xueyue1113/dbcanon/releases" },
];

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
const connFilter = ref("");

const filteredConnections = computed(() => {
  const needle = connFilter.value.trim().toLowerCase();
  if (!needle) return connections.value;
  return connections.value.filter((item) => {
    const hay = `${item.name} ${item.type_key} ${item.host ?? ""} ${item.database ?? ""} ${connectionMeta.value[item.id]?.group ?? ""}`.toLowerCase();
    return hay.includes(needle);
  });
});

function connColorKey(id: string): string {
  return connectionMeta.value[id]?.color ?? "";
}

function connColorSwatch(id: string): string {
  return CONNECTION_COLOR_SWATCH[connColorKey(id)] ?? "var(--dc-text-3)";
}

function connEndpoint(item: (typeof connections.value)[number]): string {
  if (item.sqlite_path) {
    const parts = item.sqlite_path.split(/[\\/]/);
    return parts[parts.length - 1] || item.sqlite_path;
  }
  const hostPort = [item.host, item.port].filter(Boolean).join(":");
  if (hostPort && item.database) return `${hostPort}/${item.database}`;
  return hostPort || item.database || "—";
}

async function copySanitizedConnectionsMd(): Promise<void> {
  const rows = filteredConnections.value.length ? filteredConnections.value : connections.value;
  if (!rows.length) return;
  const header = [
    "| Name | Driver | Host | Port | Database | Color |",
    "| --- | --- | --- | --- | --- | --- |",
  ];
  const body = rows.map((item) => {
    const color = connColorKey(item.id) || "default";
    const host = item.host || (item.sqlite_path ? "local-file" : "—");
    const port = item.port || "—";
    const db = item.database || "—";
    return `| ${item.name} | ${item.type_key} | ${host} | ${port} | ${db} | ${color} |`;
  });
  try {
    if (!(await tryCopyText([...header, ...body].join("\n")))) { showToast(t("copyFailed"), { tone: "error" }); return; }
    toast(t("settingConnCopiedMarkdown"));
  } catch (reason) {
    showToast(String(reason), { tone: "error" });
  }
}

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

const keychainReady = computed(() =>
  Boolean(window.__TAURI_INTERNALS__ ?? window.__DBCANON_INVOKE__ ?? window.__GOV_INVOKE__),
);

const keychainStatus = computed(() => {
  if (!keychainReady.value) return t("settingSecretUnavailable");
  const count = props.secretCount;
  return `${t("settingSecretReady")} · ${count ? t("settingSecretCount", count) : t("settingSecretNone")}`;
});

async function loadAgent(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    ++agentSeq;
    agentBusy.value = false;
    agentEnvView.value = null;
    agentConfigView.value = null;
    return;
  }
  const seq = ++agentSeq;
  agentBusy.value = true;
  agentError.value = "";
  try {
    const envView = await agentEnv({
      project_root: root,
      target: agentTarget.value,
      allow_readonly_query: agentReadonly.value,
    });
    if (seq !== agentSeq) return;
    const cfgView = await agentConfig({
      project_root: root,
      target: agentTarget.value,
      allow_readonly_query: agentReadonly.value,
    });
    if (seq !== agentSeq) return;
    agentEnvView.value = envView;
    agentConfigView.value = cfgView;
  } catch (reason) {
    if (seq !== agentSeq) return;
    agentError.value = String(reason);
  } finally {
    if (seq === agentSeq) agentBusy.value = false;
  }
}

function quoteShellArg(raw: string): string {
  if (!raw) return '""';
  if (!/[\s"'$`\\]/.test(raw)) return raw;
  const escaped = raw.replace(/"/g, '\\"').replace(/\\+$/, (m) => m + m);
  return `"${escaped}"`;
}

const cliExamples = computed(() => {
  const binRaw = agentEnvView.value?.cli_path || "dbcanon";
  const bin = /[\s"'$`]/.test(binRaw) ? quoteShellArg(binRaw) : binRaw;
  const rootArg = projectRoot.value ? ` --project ${quoteShellArg(projectRoot.value)}` : "";
  const roFlag = agentReadonly.value ? " --allow-readonly-query" : "";
  return [
    { key: "settingAgentCliScan", cmd: `${bin} scan${rootArg}` },
    { key: "settingAgentCliPatrol", cmd: `${bin} patrol${rootArg}` },
    { key: "settingAgentCliReport", cmd: `${bin} report${rootArg}` },
    { key: "settingAgentCliMcp", cmd: `${bin} mcp${rootArg}${roFlag}` },
  ];
});

async function copySnippet(text: string): Promise<void> {
  if (!text) return;
  try {
    if (!(await tryCopyText(text))) { showToast(t("copyFailed"), { tone: "error" }); return; }
    toast(t("settingAgentCommandCopied"));
  } catch (reason) {
    showToast(String(reason), { tone: "error" });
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
    if (!(await tryCopyText(config.content))) { showToast(t("copyFailed"), { tone: "error" }); return; }
    toast(t("settingAgentCopied"));
  } catch {
    agentError.value = String(t("copyFailed"));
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

async function openAboutLink(url: string): Promise<void> {
  try {
    await openUrl(url);
  } catch (reason) {
    showToast(String(reason), { tone: "error" });
  }
}

async function copyAboutLink(url: string): Promise<void> {
  if (!(await tryCopyText(url))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("toastCopied"));
}

let pathSeq = 0;

async function loadPathSettings(): Promise<void> {
  const seq = ++pathSeq;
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
    if (seq !== pathSeq) return;
    patrolDraft.value = view;
    archiveDraft.value = view.archive_dir;
  } catch (reason) {
    if (seq !== pathSeq) return;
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

async function copyDiagnostics(): Promise<void> {
  const features: string[] = [];
  if (props.aiFeatureEnabled) features.push(t("settingsAi"));
  if (lineageEnabled.value) features.push(t("navLineage"));
  const logPath = logView.value?.path ?? "";
  const lines = [
    `dbcanon ${version.value}`,
    t("aboutDiagOs", versionTarget.value || "—", resolvedTheme.value, state.lang),
    t("aboutDiagFeatures", features.length ? features.join(t("listSep")) : t("aboutDiagNone")),
    t("aboutDiagDriver", activeConnection.value?.type_key ?? t("aboutDiagNone")),
    t("aboutDiagLog", logPath ? maskHome(logPath) : t("aboutDiagNone")),
  ];
  if (!(await tryCopyText(lines.join("\n")))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("toastCopied"));
}

function applyScanInterval(value: string): void {
  const item = AUTO_SCAN_INTERVALS.find((option) => option.value === value);
  if (item) savePrefs({ autoScanInterval: item.value });
}

function applyUpdateInterval(value: string): void {
  const item = AUTO_UPDATE_INTERVALS.find((option) => option.value === value);
  if (item) savePrefs({ autoUpdateInterval: item.value });
}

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

const cacheModal = useModal({
  open: cachePending,
  container: cacheEl,
  onClose: () => {
    cachePending.value = false;
  },
});

const busy = computed(() => updateFlow.installing.value || dataPathBusy.value || archivePathBusy.value);

onMounted(async () => {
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

const dirty = computed(
  () =>
    Boolean(projectRoot.value) &&
    (dataRootDraft.value.trim() !== projectRoot.value.trim() ||
      (patrolDraft.value !== null && archiveDraft.value.trim() !== patrolDraft.value.archive_dir.trim())),
);

watch(projectRoot, () => {
  void loadAgent();
  void loadPathSettings();
});

watch(dirty, (val) => emit("dirtyChange", val), { immediate: true });
watch(busy, (val) => emit("busyChange", val), { immediate: true });

defineExpose({
  busy,
  dirty,
});
</script>

<template>
  <template v-if="section === 'data'">
    <div v-if="connections.length" class="settings-group">
      <div class="conn-summary-head">
        <div>
          <h3 class="settings-group-title">{{ t("settingConnSummaryTitle") }}</h3>
          <div class="setting-help">{{ t("settingConnSummaryHint") }}</div>
        </div>
        <button type="button" class="btn btn-sm" @click="copySanitizedConnectionsMd()">
          <Icon name="copy" :size="12" />
          <span>{{ t("settingConnCopyMarkdown") }}</span>
        </button>
      </div>
      <div v-if="connections.length >= 2" class="conn-summary-search-wrap">
        <Icon name="search" :size="12" class="conn-summary-search-icon" />
        <input
          v-model="connFilter"
          type="text"
          class="input conn-summary-search-input"
          :placeholder="t('settingConnSearchPlaceholder')"
          :aria-label="t('settingConnSearchPlaceholder')"
        />
        <button
          v-if="connFilter"
          type="button"
          class="conn-summary-search-clear"
          :aria-label="t('treeClearSearch')"
          @click="connFilter = ''"
        >
          <Icon name="close" :size="11" />
        </button>
      </div>
      <div class="conn-summary-list">
        <div v-for="item in filteredConnections" :key="item.id" class="conn-summary-row">
          <div class="conn-summary-main">
            <span class="conn-dot" :style="{ background: connColorSwatch(item.id) }"></span>
            <span class="mono conn-summary-name">{{ item.name }}</span>
            <span class="kind-mini">{{ item.type_key }}</span>
          </div>
          <span class="mono conn-summary-endpoint">{{ connEndpoint(item) }}</span>
        </div>
        <p v-if="!filteredConnections.length" class="section-note">{{ t("settingConnEmpty") }}</p>
      </div>
    </div>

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

  <template v-else-if="section === 'agents'">
    <div class="settings-group">
      <h3 class="settings-group-title">{{ t("settingAgentClient") }}</h3>
      <div class="setting-row">
        <span class="setting-label">{{ t("settingAgentCli") }}</span>
        <div class="agent-val-row">
          <span class="mono section-note agent-val-text">{{ agentEnvView?.cli_path ?? t("settingAgentCliMissing") }}</span>
          <button
            v-if="agentEnvView?.cli_path"
            type="button"
            class="btn btn-sm"
            @click="copySnippet(agentEnvView.cli_path)"
          >
            <Icon name="copy" :size="12" />
            <span>{{ t("settingAgentCopyPath") }}</span>
          </button>
        </div>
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
      <h3 class="settings-group-title">{{ t("settingAgentCliGuide") }}</h3>
      <p class="section-note">{{ t("settingAgentCliGuideHint") }}</p>
      <div v-for="item in cliExamples" :key="item.key" class="setting-row">
        <span class="setting-label">{{ t(item.key) }}</span>
        <div class="agent-val-row">
          <code class="mono section-note agent-cmd-code">{{ item.cmd }}</code>
          <button type="button" class="btn btn-sm" @click="copySnippet(item.cmd)">
            <Icon name="copy" :size="12" />
            <span>{{ t("settingAgentCopyCmd") }}</span>
          </button>
        </div>
      </div>
    </div>
    <div class="settings-group">
      <h3 class="settings-group-title">{{ t("settingAgentMcp") }}</h3>
      <div class="agent-steps">
        <div class="section-note">{{ t("settingAgentMcpStep1") }}</div>
        <div class="section-note">{{ t("settingAgentMcpStep2") }}</div>
        <div class="section-note">{{ t("settingAgentMcpStep3") }}</div>
      </div>
      <div class="setting-row">
        <span class="setting-label">{{ t("settingAgentFile") }}</span>
        <div class="agent-val-row">
          <span class="mono section-note agent-val-text">{{ agentConfigView?.suggested_path ?? "—" }}</span>
          <button
            v-if="agentConfigView?.suggested_path"
            type="button"
            class="btn btn-sm"
            @click="copySnippet(agentConfigView.suggested_path)"
          >
            <Icon name="copy" :size="12" />
            <span>{{ t("settingAgentCopyPath") }}</span>
          </button>
        </div>
      </div>
      <div class="setting-row">
        <span class="setting-label">{{ t("settingAgentCommand") }}</span>
        <div class="agent-val-row">
          <span class="mono section-note agent-val-text">{{ agentConfigView?.command ?? "—" }}</span>
          <button
            v-if="agentConfigView?.command"
            type="button"
            class="btn btn-sm"
            @click="copySnippet(agentConfigView.command)"
          >
            <Icon name="copy" :size="12" />
            <span>{{ t("settingAgentCopyCmd") }}</span>
          </button>
        </div>
      </div>
      <div class="setting-row">
        <span class="setting-label">{{ t("settingAgentTools") }}</span>
        <span class="section-note">{{ t("settingAgentToolsHint") }}</span>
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
        <button class="btn btn-sm" :disabled="agentBusy" @click="loadAgent()">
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

      <div class="settings-group changelog-group">
        <div class="changelog-head">
          <div>
            <h3 class="settings-group-title">{{ t("settingChangelogTitle") }}</h3>
            <p class="setting-help">{{ t("settingChangelogHint") }}</p>
          </div>
          <div class="changelog-actions">
            <button
              v-if="changelogMode === 'structured' && changelogEntries.length > 1"
              type="button"
              class="btn btn-sm btn-ghost"
              @click="setAllChangelog(!changelogEntries.every((item) => changelogOpen[item.id]))"
            >
              {{
                changelogEntries.every((item) => changelogOpen[item.id])
                  ? t("settingChangelogCollapseAll")
                  : t("settingChangelogExpandAll")
              }}
            </button>
            <button
              type="button"
              class="btn btn-sm"
              @click="changelogMode = changelogMode === 'structured' ? 'raw' : 'structured'"
            >
              {{ changelogMode === "structured" ? t("settingChangelogRaw") : t("settingChangelogStructured") }}
            </button>
            <button type="button" class="btn btn-sm" @click="copySnippet(changelogRaw)">
              <Icon name="copy" :size="12" />
              <span>{{ t("settingChangelogCopy") }}</span>
            </button>
            <button
              type="button"
              class="btn btn-sm"
              @click="openAboutLink('https://github.com/xueyue1113/dbcanon/releases')"
            >
              <span>{{ t("settingChangelogReleases") }}</span>
            </button>
          </div>
        </div>
        <div v-if="changelogMode === 'raw'" class="changelog-raw">
          <VimViewer :text="changelogRaw" filename="CHANGELOG.md" max-height="360px" />
        </div>
        <div v-else-if="changelogEntries.length" class="changelog-list">
          <article v-for="entry in changelogEntries" :key="entry.id" class="changelog-entry">
            <button
              type="button"
              class="changelog-entry-head"
              :aria-expanded="Boolean(changelogOpen[entry.id])"
              @click="toggleChangelogEntry(entry.id)"
            >
              <span class="changelog-entry-meta">
                <span class="badge mono changelog-ver">
                  {{ entry.version.toLowerCase() === "unreleased" ? t("settingChangelogUnreleased") : entry.version }}
                </span>
                <span v-if="entry.date" class="mono changelog-date">{{ entry.date }}</span>
              </span>
              <span class="changelog-chevron">{{ changelogOpen[entry.id] ? "−" : "+" }}</span>
            </button>
            <div v-if="changelogOpen[entry.id]" class="changelog-entry-body">
              <section v-for="sec in entry.sections" :key="sec.heading" class="changelog-section">
                <h4 class="changelog-section-title">{{ sec.heading }}</h4>
                <ul class="changelog-items">
                  <li v-for="(item, idx) in sec.items" :key="idx">{{ item }}</li>
                </ul>
              </section>
            </div>
          </article>
        </div>
        <p v-else class="section-note">{{ t("settingChangelogEmpty") }}</p>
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
</template>

<style scoped>
.ai-status {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  margin: 4px 0;
  font-size: var(--dc-fs-xs);
}
.ai-status > span {
  min-width: 0;
  overflow-wrap: anywhere;
}
.agent-val-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: flex-end;
  gap: 8px;
  min-width: 0;
  max-width: 100%;
}
.agent-val-text,
.agent-cmd-code {
  min-width: 0;
  max-width: 100%;
  overflow-wrap: anywhere;
  text-align: right;
}
.agent-cmd-code {
  padding: 2px 6px;
  border-radius: var(--dc-r-sm);
  background: var(--dc-inset);
}
.agent-steps {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 8px 10px;
  margin: 4px 0 8px;
  border-radius: var(--dc-r-md);
  background: var(--dc-inset);
}
.ai-status-warn {
  color: var(--dc-warn);
}
</style>
