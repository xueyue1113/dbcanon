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
  agentInstallCliPath,
  agentVerifyMcp,
  openUrl,
  patrolConfigGet,
  patrolConfigSave,
  type AgentConfigView,
  type AgentEnvView,
  type AgentVerifyMcpView,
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

const AGENT_TARGETS = ["claude", "codex", "workbuddy", "antigravity", "cursor", "windsurf"] as const;
const agentTarget = ref<string>("claude");
const agentReadonly = ref(false);
const agentEnvView = ref<AgentEnvView | null>(null);
const agentConfigView = ref<AgentConfigView | null>(null);
const agentBusy = ref(false);
const agentMergeBusy = ref(false);
const agentVerifyBusy = ref(false);
const agentVerifyView = ref<AgentVerifyMcpView | null>(null);
const agentMergeMessage = ref("");
const installingCliPath = ref(false);
const agentError = ref("");
const cliGuideExpanded = ref(true);

const isBundledCli = computed(() => agentEnvView.value?.cli_source === "bundled");
const cliInPath = computed(() => Boolean(agentEnvView.value?.cli_in_path));
const cliVersionMismatch = computed(() => {
  const env = agentEnvView.value;
  if (!env?.cli_path || env.cli_source === "bundled") return false;
  const appVer = env.app_version?.trim();
  const cliVer = env.cli_version?.trim();
  if (!appVer || !cliVer) return false;
  return !cliVer.includes(appVer);
});

function aText(zh: string, en: string): string {
  return state.lang === "zh" ? zh : en;
}

const CLI_RELEASE_URL = "https://github.com/xueyue1113/dbcanon/releases/latest";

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
      write: false,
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

async function writeAndMergeAgentConfig(): Promise<void> {
  const root = projectRoot.value;
  if (!root || agentMergeBusy.value) return;
  agentMergeBusy.value = true;
  agentError.value = "";
  agentMergeMessage.value = "";
  try {
    const cfgView = await agentConfig({
      project_root: root,
      target: agentTarget.value,
      allow_readonly_query: agentReadonly.value,
      write: true,
    });
    agentConfigView.value = cfgView;
    const dest = cfgView.written_path || cfgView.suggested_path;
    const msg = cfgView.merged
      ? aText(`已安全合并到 ${dest}，保留其他 MCP 服务`, `Safely merged into ${dest}, preserving other MCP servers`)
      : aText(`已写入配置文件：${dest}`, `Config written to ${dest}`);
    agentMergeMessage.value = msg;
    showToast(msg, { tone: "success" });
  } catch (reason) {
    agentError.value = String(reason);
  } finally {
    agentMergeBusy.value = false;
  }
}

async function verifyAgentMcp(): Promise<void> {
  const root = projectRoot.value;
  if (!root || agentVerifyBusy.value) return;
  agentVerifyBusy.value = true;
  agentError.value = "";
  try {
    agentVerifyView.value = await agentVerifyMcp({
      project_root: root,
      target: agentTarget.value,
      allow_readonly_query: agentReadonly.value,
    });
  } catch (reason) {
    agentVerifyView.value = null;
    agentError.value = String(reason);
  } finally {
    agentVerifyBusy.value = false;
  }
}

function quoteShellArg(raw: string): string {
  if (!raw) return '""';
  if (!/[\s\x22\x27$\x60\\]/.test(raw)) return raw;
  const escaped = raw.replace(/"/g, '\\"').replace(/\\+$/, (m) => m + m);
  return `"${escaped}"`;
}

watch(
  () => agentEnvView.value?.cli_path,
  (val) => {
    cliGuideExpanded.value = !val;
  },
  { immediate: true },
);

const cliDownloads = computed(() => [
  {
    os: "Windows",
    file: "dbcanon-x86_64-pc-windows-msvc.zip",
    tip: aText("解压得到 dbcanon.exe", "Extract dbcanon.exe"),
  },
  {
    os: "macOS (M1/M2/M3/M4)",
    file: "dbcanon-aarch64-apple-darwin.tar.gz",
    tip: aText("Apple Silicon", "Apple Silicon"),
  },
  {
    os: "macOS (Intel)",
    file: "dbcanon-x86_64-apple-darwin.tar.gz",
    tip: aText("Intel 芯片", "Intel Mac"),
  },
  {
    os: "Linux",
    file: "dbcanon-x86_64-unknown-linux-gnu.tar.gz",
    tip: aText("x86_64", "x86_64"),
  },
]);

type AgentMetaItem = {
  id: string;
  label: string;
  shortLabel: string;
  format: "json" | "toml";
  suggestedPath: string;
  entryZh: string;
  entryEn: string;
  quickAdd?: "claude" | "codex";
};

const AGENT_META: AgentMetaItem[] = [
  {
    id: "claude",
    label: "Claude Code",
    shortLabel: "Claude Code",
    format: "json",
    suggestedPath: ".mcp.json",
    entryZh: "方式一：终端执行下方 claude mcp add 命令；方式二：写入项目根目录 .mcp.json 或 ~/.claude.json 后重启会话。",
    entryEn: "Option 1: run the claude mcp add command below. Option 2: save to project .mcp.json or ~/.claude.json and restart.",
    quickAdd: "claude",
  },
  {
    id: "codex",
    label: "Codex CLI",
    shortLabel: "Codex CLI",
    format: "toml",
    suggestedPath: "~/.codex/config.toml",
    entryZh: "方式一：终端执行下方 codex mcp add 命令；方式二：写入 ~/.codex/config.toml（Windows 为 %USERPROFILE%\\.codex\\config.toml）后重启 Codex。",
    entryEn: "Option 1: run the codex mcp add command below. Option 2: save to ~/.codex/config.toml (Windows: %USERPROFILE%\\.codex\\config.toml) and restart Codex.",
    quickAdd: "codex",
  },
  {
    id: "workbuddy",
    label: "WorkBuddy",
    shortLabel: "WorkBuddy",
    format: "json",
    suggestedPath: "~/.workbuddy/mcp.json",
    entryZh: "在 WorkBuddy「设置 → MCP 服务器 → 导入/编辑 JSON」中粘贴以下配置并保存即可生效。",
    entryEn: "Open WorkBuddy Settings -> MCP Servers -> Import/Edit JSON, paste the config below, and save.",
  },
  {
    id: "antigravity",
    label: "Antigravity（反重力）",
    shortLabel: "Antigravity",
    format: "json",
    suggestedPath: "~/.gemini/antigravity/mcp_config.json",
    entryZh: "打开反重力（Antigravity）右上角「MCP Servers → Manage MCP Servers → View raw config」，粘贴保存后点 Refresh 即可。",
    entryEn: "Open Antigravity top-right MCP Servers -> Manage MCP Servers -> View raw config, paste, save, and click Refresh.",
  },
  {
    id: "cursor",
    label: "Cursor",
    shortLabel: "Cursor",
    format: "json",
    suggestedPath: ".cursor/mcp.json",
    entryZh: "写入项目 .cursor/mcp.json（或全局 ~/.cursor/mcp.json），在 Cursor 设置 → MCP 中点击刷新即可。",
    entryEn: "Save to project .cursor/mcp.json (or global ~/.cursor/mcp.json), then refresh in Cursor Settings -> MCP.",
  },
  {
    id: "windsurf",
    label: "Windsurf",
    shortLabel: "Windsurf",
    format: "json",
    suggestedPath: "~/.codeium/windsurf/mcp_config.json",
    entryZh: "写入 Windsurf 的 mcp_config.json（或在 Cascade MCP 面板点击 View raw config），保存后刷新即可。",
    entryEn: "Save to Windsurf mcp_config.json (or click View raw config in Cascade MCP panel) and refresh.",
  },
];

const selectedAgentMeta = computed<AgentMetaItem>(
  () => AGENT_META.find((item) => item.id === agentTarget.value) ?? AGENT_META[0],
);

function escapeJsonString(raw: string): string {
  return raw.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
}

function escapeTomlString(raw: string): string {
  return raw.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
}

const resolvedCliBin = computed(() => agentEnvView.value?.cli_path || "dbcanon");

const resolvedProjectRoot = computed(
  () => projectRoot.value || aText("<你的项目目录>", "<your-project-root>"),
);

function needsShellQuote(raw: string): boolean {
  return /[\s\x22\x27$\x60]/.test(raw);
}

const verifyCliCommand = computed(() => {
  const binRaw = resolvedCliBin.value;
  const bin = needsShellQuote(binRaw) ? quoteShellArg(binRaw) : binRaw;
  return `${bin} --version`;
});

const effectiveAgentConfig = computed(() => {
  const meta = selectedAgentMeta.value;
  const cli = resolvedCliBin.value;
  const root = resolvedProjectRoot.value;
  const args = ["mcp", root];
  if (agentReadonly.value) args.push("--allow-readonly-query");

  const binShell = needsShellQuote(cli) ? quoteShellArg(cli) : cli;
  const rootShell = needsShellQuote(root) ? quoteShellArg(root) : root;
  const roFlag = agentReadonly.value ? " --allow-readonly-query" : "";
  const fallbackLaunchCommand = `${binShell} mcp ${rootShell}${roFlag}`;
  const backend = agentConfigView.value && agentConfigView.value.target === meta.id ? agentConfigView.value : null;
  const launchCommand = backend?.command || fallbackLaunchCommand;
  const quickAddCommand =
    meta.quickAdd === "claude"
      ? `claude mcp add dbcanon -- ${launchCommand}`
      : meta.quickAdd === "codex"
        ? `codex mcp add dbcanon -- ${launchCommand}`
        : "";

  const fallbackContent =
    meta.format === "toml"
      ? `[mcp_servers.dbcanon]\ncommand = "${escapeTomlString(cli)}"\nargs = [${args.map((item) => `"${escapeTomlString(item)}"`).join(", ")}]\n`
      : `{\n  "mcpServers": {\n    "dbcanon": {\n      "command": "${escapeJsonString(cli)}",\n      "args": [${args.map((item) => `"${escapeJsonString(item)}"`).join(", ")}]\n    }\n  }\n}\n`;

  return {
    target: meta.id,
    format: backend?.format || meta.format,
    suggestedPath: backend?.suggested_path || meta.suggestedPath,
    note: backend?.note || aText(meta.entryZh, meta.entryEn),
    content: backend?.content || fallbackContent,
    launchCommand,
    quickAddCommand,
    writable: backend?.writable ?? false,
  };
});

const agentPrompts = computed(() => [
  {
    id: "dict",
    label: aText("查字段与口径", "Lookup fields & definitions"),
    text: aText(
      "请用 dbcanon MCP 查一下当前库里订单相关表有哪些字段，以及各自的业务口径",
      "Use dbcanon MCP to list columns and business definitions for order-related tables in the current database.",
    ),
  },
  {
    id: "conflict",
    label: aText("排查口径冲突", "Find definition conflicts"),
    text: aText(
      "请用 dbcanon MCP 找出当前数仓里所有字段口径冲突，按影响表数量排序给我治理建议",
      "Use dbcanon MCP to find all field definition conflicts sorted by affected table count and suggest fixes.",
    ),
  },
  {
    id: "lineage",
    label: aText("血缘与敏感分级", "Lineage & PII check"),
    text: aText(
      "请用 dbcanon MCP 分析 dwd_order_detail 的上下游血缘影响，并检查有没有 L3/L4 敏感字段",
      "Use dbcanon MCP to analyze upstream/downstream lineage for dwd_order_detail and check for L3/L4 sensitive columns.",
    ),
  },
  {
    id: "assets",
    label: aText("调用全部应用资产", "Use all workspace assets"),
    text: aText(
      "请先调用 dbcanon MCP 的 get_project_assets 和 assemble_task_context，结合我在 dbcanon 里维护的表注释、血缘图、已保存 SQL 和巡检变更，帮我写一条安全只读分析 SQL",
      "Use dbcanon MCP get_project_assets and assemble_task_context to combine my table notes, lineage graphs, saved SQL, and patrol diffs into a safe read-only analysis SQL.",
    ),
  },
]);

function selectAgentTarget(id: string): void {
  if (agentTarget.value === id) return;
  agentTarget.value = id;
  void loadAgent();
}

const agentCliStatusLabel = computed(() => {
  const ver = agentEnvView.value?.cli_version?.trim();
  if (isBundledCli.value) {
    return aText(`已内置 · ${ver || "自动同步"}`, `Built-in · ${ver || "Auto-sync"}`);
  }
  if (!agentEnvView.value?.cli_path) {
    return aText("未检测到内置 CLI", "CLI not found");
  }
  return ver
    ? aText(`已就绪 (${ver})`, `Ready (${ver})`)
    : aText("已就绪", "Ready");
});

const cliExamples = computed(() => {
  const binRaw = resolvedCliBin.value;
  const bin = needsShellQuote(binRaw) ? quoteShellArg(binRaw) : binRaw;
  const rootArg = projectRoot.value ? ` --project ${quoteShellArg(projectRoot.value)}` : "";
  const rootPos = projectRoot.value ? ` ${quoteShellArg(projectRoot.value)}` : " .";
  const roFlag = agentReadonly.value ? " --allow-readonly-query" : "";
  return [
    { key: "settingAgentCliScan", cmd: `${bin} scan${rootArg}` },
    { key: "settingAgentCliPatrol", cmd: `${bin} patrol${rootArg}` },
    { key: "settingAgentCliReport", cmd: `${bin} assets inventory --project-dir${rootPos}` },
    { key: "settingAgentCliMcp", cmd: `${bin} mcp${rootPos} --list-tools${roFlag}` },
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

async function installCliToPath(): Promise<void> {
  if (installingCliPath.value || agentBusy.value) return;
  installingCliPath.value = true;
  agentError.value = "";
  try {
    const res = await agentInstallCliPath();
    toast(res.message);
    await loadAgent();
  } catch (reason) {
    const msg = String(reason);
    agentError.value = msg;
    showToast(msg, { tone: "error" });
  } finally {
    installingCliPath.value = false;
  }
}

async function copyAgentConfig(): Promise<void> {
  const content = effectiveAgentConfig.value.content;
  if (!content) return;
  try {
    if (!(await tryCopyText(content))) { showToast(t("copyFailed"), { tone: "error" }); return; }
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
          <button class="btn btn-sm btn-primary" :disabled="dataPathBusy || !activeConnection" @click="saveDataRoot()">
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
          <button class="btn btn-sm btn-primary" :disabled="archivePathBusy || !projectRoot" @click="saveArchiveDir()">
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
      <div class="agent-card-head">
        <div class="agent-card-title-row">
          <h3 class="settings-group-title agent-card-title">
            {{
              isBundledCli
                ? aText("内置 CLI / MCP 引擎（随版本自动升级）", "Built-in CLI / MCP Engine (Auto-upgrades with app)")
                : aText("第一步：CLI / MCP 引擎状态", "Step 1: CLI / MCP Engine")
            }}
          </h3>
          <span
            class="agent-status-badge"
            :class="agentEnvView?.cli_path ? 'is-ready' : 'is-missing'"
          >
            <Icon :name="agentEnvView?.cli_path ? 'check' : 'alert'" :size="12" />
            <span>{{ agentCliStatusLabel }}</span>
          </span>
        </div>
        <div class="agent-card-actions">
          <button type="button" class="btn btn-sm" :disabled="agentBusy" @click="loadAgent()">
            {{ aText("重新检测", "Re-detect") }}
          </button>
          <button
            v-if="agentEnvView?.cli_path"
            type="button"
            class="btn btn-sm"
            @click="cliGuideExpanded = !cliGuideExpanded"
          >
            {{ cliGuideExpanded ? aText("收起独立下载指引", "Hide standalone guide") : aText("独立下载其他平台 CLI", "Standalone CLI download") }}
          </button>
        </div>
      </div>

      <p v-if="isBundledCli" class="section-note agent-bundled-note">
        {{
          aText(
            "已随桌面端内置，无需单独下载。每次升级桌面版时 CLI 与 MCP 自动同步升级，并支持实时热加载表注释、血缘图、已保存 SQL、巡检历史等 53 项工具与原生 MCP Resources / Prompts。",
            "Built into the desktop app with lockstep auto-upgrades. MCP live-reloads table notes, lineage graphs, saved SQL, patrol diffs, and exposes 53 tools plus native MCP Resources & Prompts.",
          )
        }}
      </p>

      <div v-if="agentEnvView?.cli_path" class="setting-row">
        <span class="setting-label">{{ t("settingAgentCli") }}</span>
        <div class="agent-val-row">
          <span class="mono section-note agent-val-text">{{ agentEnvView.cli_path }}</span>
          <span v-if="cliInPath" class="agent-path-pill">
            <Icon name="check" :size="11" />
            <span>{{ aText("终端可用", "In PATH") }}</span>
          </span>
          <button
            v-else
            type="button"
            class="btn btn-sm"
            :disabled="installingCliPath || agentBusy"
            :title="aText('MCP 接入已可直接使用，无需配置 PATH；加入 PATH 后可在任意终端直接运行 dbcanon 命令', 'MCP already works without PATH. Adding it lets you run dbcanon from any terminal.')"
            @click="installCliToPath()"
          >
            {{ installingCliPath ? aText("正在加入…", "Adding…") : aText("加入终端 PATH", "Add to PATH") }}
          </button>
          <button
            type="button"
            class="btn btn-sm"
            @click="copySnippet(agentEnvView.cli_path)"
          >
            <Icon name="copy" :size="12" />
            <span>{{ t("settingAgentCopyPath") }}</span>
          </button>
        </div>
      </div>

      <p v-if="cliVersionMismatch" class="setting-inline-warn" role="status">
        <Icon name="alert" :size="12" />
        <span>
          {{
            aText(
              `检测到外部 CLI（${agentEnvView?.cli_version}）与桌面端版本（v${agentEnvView?.app_version}）不一致，建议升级或移除旧的 PATH 版本，以使用桌面端内置 CLI。`,
              `External CLI (${agentEnvView?.cli_version}) differs from desktop app (v${agentEnvView?.app_version}). Upgrade or remove the old PATH binary to use the built-in CLI.`,
            )
          }}
        </span>
      </p>

      <div v-if="cliGuideExpanded || !agentEnvView?.cli_path" class="agent-guide-steps">
        <div class="agent-step-card">
          <div class="agent-step-head">
            <span class="agent-step-num">1</span>
            <span class="agent-step-title">{{ aText("下载对应系统的 CLI 压缩包", "Download the CLI archive for your OS") }}</span>
          </div>
          <div class="agent-step-body">
            <button type="button" class="btn btn-sm btn-primary" @click="openAboutLink(CLI_RELEASE_URL)">
              <Icon name="download" :size="13" />
              <span>{{ aText("打开官方下载页 (Releases)", "Open Releases Page") }}</span>
            </button>
            <div class="agent-dl-grid">
              <div v-for="dl in cliDownloads" :key="dl.os" class="agent-dl-row">
                <span class="agent-dl-os">{{ dl.os }}</span>
                <code class="mono agent-cmd-code">{{ dl.file }}</code>
                <span class="section-note">{{ dl.tip }}</span>
              </div>
            </div>
          </div>
        </div>

        <div class="agent-step-card">
          <div class="agent-step-head">
            <span class="agent-step-num">2</span>
            <span class="agent-step-title">{{ aText("放置位置（最简单免配环境变量做法）", "Where to put it (no PATH setup needed)") }}</span>
          </div>
          <div class="agent-step-body">
            <p class="section-note">
              {{
                aText(
                  "最简单：直接把解压出来的 dbcanon.exe（macOS/Linux 为 dbcanon）放到本桌面程序所在文件夹里（如 D:\\Program Files\\dbcanon\\），无需配置系统环境变量，点「重新检测」就会自动识别！",
                  "Easiest: place the extracted dbcanon.exe (or dbcanon on macOS/Linux) right next to this desktop app executable. No PATH setup required.",
                )
              }}
            </p>
            <p class="section-note">
              {{
                aText(
                  "或者放到任意目录（如 D:\\tools\\）并加入 PATH，然后可在终端运行下方命令验证是否安装成功：",
                  "Or place it in any folder added to your PATH, then verify in terminal:",
                )
              }}
            </p>
            <div class="agent-inline-copy">
              <code class="mono agent-cmd-code">{{ verifyCliCommand }}</code>
              <button type="button" class="btn btn-sm" @click="copySnippet(verifyCliCommand)">
                <Icon name="copy" :size="12" />
                <span>{{ aText("复制验证命令", "Copy command") }}</span>
              </button>
            </div>
          </div>
        </div>

        <div class="agent-step-card">
          <div class="agent-step-head">
            <span class="agent-step-num">3</span>
            <span class="agent-step-title">{{ aText("回到这里点「重新检测」", "Come back and click Re-detect") }}</span>
          </div>
          <div class="agent-step-body">
            <p class="section-note">
              {{
                aText(
                  "检测到路径后，下方所有 Agent 的 MCP 配置会自动把 command 替换成你的真实 CLI 路径和当前项目目录。",
                  "Once detected, every Agent MCP snippet below will automatically use your real CLI path and current project directory.",
                )
              }}
            </p>
          </div>
        </div>
      </div>

      <p v-if="agentEnvView?.hint" class="section-note">{{ agentEnvView.hint }}</p>
    </div>

    <div class="settings-group">
      <div class="agent-card-head">
        <div>
          <h3 class="settings-group-title agent-card-title">
            {{ aText("第二步：接入常见 Agent（MCP 案例）", "Step 2: Connect Popular Agents (MCP)") }}
          </h3>
          <p class="section-note">
            {{
              aText(
                "选择你正在使用的 AI 工具，复制配置粘贴即可直接查询数据字典、口径冲突和血缘影响。配置会自动嵌入内置 CLI 路径（无需手动配 PATH），随桌面端更新自动保持最新。",
                "Choose your AI agent, copy the config, and start querying your dictionary, conflicts, and lineage. Configs automatically embed the built-in CLI path (no manual PATH setup) and stay upgraded with the desktop app.",
              )
            }}
          </p>
        </div>
      </div>

      <div class="agent-pill-bar" role="tablist" :aria-label="t('settingAgentTarget')">
        <button
          v-for="item in AGENT_META"
          :key="item.id"
          type="button"
          role="tab"
          class="agent-pill"
          :class="{ 'is-active': agentTarget === item.id }"
          :aria-selected="agentTarget === item.id"
          @click="selectAgentTarget(item.id)"
        >
          {{ state.lang === "zh" ? item.label : item.shortLabel }}
        </button>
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

      <div class="agent-case-panel">
        <div class="agent-case-section">
          <div class="agent-case-label">{{ aText("1. 配置文件位置 / 打开入口", "1. Config location / where to paste") }}</div>
          <p class="section-note">{{ effectiveAgentConfig.note }}</p>
          <div class="agent-inline-copy">
            <code class="mono agent-cmd-code">{{ effectiveAgentConfig.suggestedPath }}</code>
            <button type="button" class="btn btn-sm" @click="copySnippet(effectiveAgentConfig.suggestedPath)">
              <Icon name="copy" :size="12" />
              <span>{{ t("settingAgentCopyPath") }}</span>
            </button>
          </div>
        </div>

        <div v-if="effectiveAgentConfig.quickAddCommand" class="agent-case-section">
          <div class="agent-case-label">
            {{ aText("2. 最快捷一行接入命令（推荐）", "2. Quick one-line add command (recommended)") }}
          </div>
          <div class="agent-inline-copy agent-inline-copy-wide">
            <code class="mono agent-cmd-code agent-cmd-wrap">{{ effectiveAgentConfig.quickAddCommand }}</code>
            <button type="button" class="btn btn-sm btn-primary" @click="copySnippet(effectiveAgentConfig.quickAddCommand)">
              <Icon name="copy" :size="12" />
              <span>{{ aText("复制命令", "Copy") }}</span>
            </button>
          </div>
        </div>

        <div class="agent-case-section">
          <div class="agent-case-label">
            {{
              effectiveAgentConfig.quickAddCommand
                ? aText("3. 完整 MCP 配置片段（方式二：手动粘贴）", "3. Full MCP config snippet (Option 2: manual paste)")
                : aText("2. 完整 MCP 配置片段（复制粘贴到客户端）", "2. Full MCP config snippet (copy & paste)")
            }}
          </div>
          <VimViewer
            :text="effectiveAgentConfig.content"
            :filename="effectiveAgentConfig.suggestedPath"
            max-height="220px"
          />
          <div class="patrol-detail-actions">
            <button class="btn btn-sm btn-primary" @click="copyAgentConfig()">
              <Icon name="copy" :size="12" />
              <span>{{ t("settingAgentCopyConfig") }}</span>
            </button>
            <button
              type="button"
              class="btn btn-sm"
              :disabled="!projectRoot || agentMergeBusy || !effectiveAgentConfig.writable"
              @click="writeAndMergeAgentConfig()"
            >
              <Icon name="check" :size="12" />
              <span>{{ agentMergeBusy ? aText("写入中…", "Writing...") : aText("写入并合并配置", "Write & merge config") }}</span>
            </button>
            <button
              type="button"
              class="btn btn-sm"
              :disabled="!projectRoot || agentVerifyBusy"
              @click="verifyAgentMcp()"
            >
              <Icon name="scan" :size="12" />
              <span>{{ agentVerifyBusy ? aText("体检中…", "Verifying...") : aText("实时体检 MCP", "Verify MCP live") }}</span>
            </button>
            <button class="btn btn-sm" :disabled="agentBusy" @click="loadAgent()">
              {{ aText("重新检测 / 刷新", "Re-detect / Refresh") }}
            </button>
          </div>
          <p v-if="agentMergeMessage" class="ai-status" role="status">
            <Icon name="check" :size="12" />
            <span>{{ agentMergeMessage }}</span>
          </p>
          <div v-if="agentVerifyView" class="agent-step-card">
            <div class="agent-card-head">
              <span
                class="agent-status-badge"
                :class="agentVerifyView.ok ? 'is-ready' : 'is-missing'"
              >
                <Icon :name="agentVerifyView.ok ? 'check' : 'alert'" :size="12" />
                <span>{{ agentVerifyView.ok ? aText("MCP 握手正常", "MCP handshake OK") : aText("MCP 体检失败", "MCP check failed") }}</span>
              </span>
              <span v-if="agentVerifyView.cli_version" class="mono section-note">
                {{ agentVerifyView.cli_version }} ({{ agentVerifyView.cli_source }})
              </span>
            </div>
            <div class="agent-inline-copy">
              <span class="chip mono">{{ aText("工具", "Tools") }} {{ agentVerifyView.tool_count }}</span>
              <span class="chip mono">{{ aText("资源", "Resources") }} {{ agentVerifyView.resource_count }}</span>
              <span class="chip mono">{{ aText("提示词", "Prompts") }} {{ agentVerifyView.prompt_count }}</span>
              <span class="chip mono">{{ aText("表", "Tables") }} {{ agentVerifyView.table_count }}</span>
              <span class="chip mono">{{ aText("血缘", "Lineage") }} {{ agentVerifyView.lineage_graph_count }}</span>
              <span class="chip mono">{{ aText("清洗规则", "Rules") }} {{ agentVerifyView.cleaning_rule_count }}</span>
              <span class="chip mono">{{ aText("常用 SQL", "Saved SQL") }} {{ agentVerifyView.saved_sql_count }}</span>
              <span class="chip mono">{{ aText("待处理 AI 提问", "Open AI Req") }} {{ agentVerifyView.open_ai_request_count }}</span>
              <span class="chip mono">{{ aText("豁免", "Waivers") }} {{ agentVerifyView.waiver_count }}</span>
            </div>
            <p v-if="agentVerifyView.error" class="setting-inline-error" role="alert">
              <Icon name="alert" :size="12" />
              <span>{{ agentVerifyView.error }}</span>
            </p>
            <p v-for="(warn, idx) in agentVerifyView.warnings" :key="idx" class="setting-inline-warn">
              <Icon name="alert" :size="12" />
              <span>{{ warn }}</span>
            </p>
          </div>
        </div>

        <div class="agent-case-section">
          <div class="agent-case-label">{{ aText("启动命令（调试用）", "Server launch command (for debugging)") }}</div>
          <div class="agent-inline-copy agent-inline-copy-wide">
            <code class="mono agent-cmd-code agent-cmd-wrap">{{ effectiveAgentConfig.launchCommand }}</code>
            <button type="button" class="btn btn-sm" @click="copySnippet(effectiveAgentConfig.launchCommand)">
              <Icon name="copy" :size="12" />
              <span>{{ t("settingAgentCopyCmd") }}</span>
            </button>
          </div>
        </div>

        <div class="agent-case-section">
          <div class="agent-case-label">{{ aText("接好后，在 Agent 里直接这样问（实战案例）", "Try asking your Agent (examples)") }}</div>
          <div class="agent-prompt-list">
            <div v-for="prompt in agentPrompts" :key="prompt.id" class="agent-prompt-card">
              <div class="agent-prompt-copy">
                <div class="agent-prompt-tag">{{ prompt.label }}</div>
                <div class="agent-prompt-text">{{ prompt.text }}</div>
              </div>
              <button type="button" class="btn btn-sm" @click="copySnippet(prompt.text)">
                <Icon name="copy" :size="12" />
                <span>{{ aText("复制", "Copy") }}</span>
              </button>
            </div>
          </div>
        </div>
      </div>

      <p v-if="agentError" class="setting-inline-error" role="alert">
        <Icon name="alert" :size="12" />
        <span>{{ agentError }}</span>
      </p>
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
              class="btn btn-sm btn-primary"
              :disabled="updateState === 'installing' || updateFlow.installing.value"
              @click="onInstallUpdate()"
            >
              {{ updateState === "installing" ? t("settingUpdateInstalling") : t("settingUpdateInstall") }}
            </button>
            <button
              v-if="updateState === 'installed' || updateFlow.installed.value"
              class="btn btn-sm btn-primary"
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
            <button class="btn btn-sm btn-primary" @click="openAboutLink(link.url)">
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
        <button class="btn btn-primary" :disabled="dataPathBusy" @click="confirmDataRoot()">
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
        <button class="btn btn-primary" @click="confirmClearCache()">{{ t("settingCacheClearConfirm") }}</button>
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
.agent-card-head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 10px;
}
.agent-card-title-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.agent-card-title {
  margin: 0;
}
.agent-card-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}
.agent-status-badge {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 2px 8px;
  border-radius: 999px;
  font-size: var(--dc-fs-xs);
  font-weight: 500;
  border: 1px solid var(--dc-line);
}
.agent-status-badge.is-ready {
  color: var(--dc-ok);
  border-color: color-mix(in srgb, var(--dc-ok) 35%, transparent);
  background: color-mix(in srgb, var(--dc-ok) 10%, transparent);
}
.agent-status-badge.is-missing {
  color: var(--dc-warn);
  border-color: color-mix(in srgb, var(--dc-warn) 35%, transparent);
  background: color-mix(in srgb, var(--dc-warn) 10%, transparent);
}
.agent-bundled-note {
  margin: 4px 0 8px;
}
.agent-path-pill {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 8px;
  border-radius: 999px;
  font-size: var(--dc-fs-xs);
  font-weight: 500;
  color: var(--dc-ok);
  border: 1px solid color-mix(in srgb, var(--dc-ok) 30%, transparent);
  background: color-mix(in srgb, var(--dc-ok) 8%, transparent);
}
.setting-inline-warn {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  margin: 6px 0 4px;
  padding: 6px 10px;
  border-radius: var(--dc-r-sm);
  font-size: var(--dc-fs-xs);
  color: var(--dc-warn);
  border: 1px solid color-mix(in srgb, var(--dc-warn) 30%, transparent);
  background: color-mix(in srgb, var(--dc-warn) 8%, transparent);
}
.agent-guide-steps {
  display: flex;
  flex-direction: column;
  gap: 10px;
  margin: 8px 0;
}
.agent-step-card {
  padding: 10px 12px;
  border: 1px solid var(--dc-line);
  border-radius: var(--dc-r-md);
  background: var(--dc-inset);
}
.agent-step-head {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 6px;
}
.agent-step-num {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 20px;
  height: 20px;
  border-radius: 999px;
  font-size: var(--dc-fs-xs);
  font-weight: 600;
  color: #fff;
  background: var(--dc-accent);
  flex-shrink: 0;
}
.agent-step-title {
  font-size: var(--dc-fs-sm);
  font-weight: 600;
  color: var(--dc-ink);
}
.agent-step-body {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding-left: 28px;
}
.agent-dl-grid {
  display: flex;
  flex-direction: column;
  gap: 5px;
}
.agent-dl-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px 10px;
  font-size: var(--dc-fs-xs);
}
.agent-dl-os {
  min-width: 140px;
  font-weight: 600;
  color: var(--dc-ink);
}
.agent-pill-bar {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin: 8px 0 12px;
}
.agent-pill {
  padding: 6px 12px;
  border-radius: 999px;
  border: 1px solid var(--dc-line);
  background: var(--dc-surface);
  color: var(--dc-ink);
  font-size: var(--dc-fs-xs);
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}
.agent-pill:hover {
  border-color: var(--dc-accent);
}
.agent-pill.is-active {
  background: var(--dc-accent);
  border-color: var(--dc-accent);
  color: #fff;
}
.agent-case-panel {
  display: flex;
  flex-direction: column;
  gap: 12px;
  margin-top: 8px;
  padding: 12px;
  border: 1px solid var(--dc-line);
  border-radius: var(--dc-r-md);
  background: var(--dc-surface);
}
.agent-case-section {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.agent-case-label {
  font-size: var(--dc-fs-xs);
  font-weight: 600;
  color: var(--dc-ink);
}
.agent-inline-copy {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}
.agent-inline-copy-wide {
  justify-content: space-between;
  padding: 6px 8px;
  border-radius: var(--dc-r-sm);
  background: var(--dc-inset);
}
.agent-cmd-wrap {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  text-align: left;
  flex: 1 1 240px;
}
.agent-prompt-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.agent-prompt-card {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 10px;
  padding: 8px 10px;
  border: 1px solid var(--dc-line);
  border-radius: var(--dc-r-md);
  background: var(--dc-inset);
}
.agent-prompt-copy {
  min-width: 0;
  flex: 1;
}
.agent-prompt-tag {
  font-size: var(--dc-fs-xs);
  font-weight: 600;
  color: var(--dc-accent);
  margin-bottom: 2px;
}
.agent-prompt-text {
  font-size: var(--dc-fs-xs);
  color: var(--dc-ink);
  line-height: 1.5;
  overflow-wrap: anywhere;
}
.ai-status-warn {
  color: var(--dc-warn);
}
</style>
