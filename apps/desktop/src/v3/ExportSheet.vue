<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import GovSwitch from "./GovSwitch.vue";
import Icon from "./Icon.vue";
import ErrorBanner from "./ErrorBanner.vue";
import VimViewer from "./VimViewer.vue";
import { askAiWithContext } from "./aiBus";
import { downloadBlob, tryCopyText } from "./clipboard";
import { openPath } from "../api";
import { useModal } from "./useModal";
import {
  catalogOverview,
  exportAiKb,
  exportArtifact,
  exportBundle,
  exportPrefixGroups,
  exportStandardContract,
  exportStaticPortal,
  exportStatus,
  tableDetail,
  workspaceFingerprint,
  type ArtifactInfo,
  type CatalogColumn,
  type CatalogCounts,
  type CatalogTable,
  type ExportAiKbResult,
  type ExportAudience,
  type ExportBundleResult,
  type ExportPrefixGroup,
  type ExportPreset,
  type ExportStandardContractResult,
  type StaticPortalResultView,
  type WikiLinkStyle,
  type WorkspaceFingerprintView,
} from "./api";
import { gateStatus, type GateReportView } from "../api";
import { exportWeeklyReport, type WeeklyReportExportResult } from "./api/ai";
import { activeConnection, go, projectRoot, showToast, state, t, toast } from "./state";

const sheetEl = ref<HTMLElement | null>(null);
const confirmEl = ref<HTMLElement | null>(null);
const selectedKey = ref("");
const previewMode = ref<"visual" | "source">("visual");
const busy = ref(false);
const error = ref("");
const result = ref<ExportBundleResult | null>(null);
const groups = ref<ExportPrefixGroup[]>([]);
const selectedPrefixes = ref<string[]>([]);
const groupsLoaded = ref(false);
const groupQuery = ref("");
const pendingOverwrite = ref<{ kind: "all" | "one"; key: string; count: number } | null>(null);
const selectedPreset = ref<ExportPreset>("html_portal");
const selectedAudience = ref<ExportAudience>("full");
const wikiLinkStyle = ref<WikiLinkStyle>("relative");
const advancedOptionsOpen = ref(false);
const standardsOpen = ref(false);
const integrationsOpen = ref(false);
const mcpSnapshot = ref<WorkspaceFingerprintView | null>(null);

async function loadMcpSnapshot(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    mcpSnapshot.value = null;
    return;
  }
  try {
    mcpSnapshot.value = await workspaceFingerprint({ project_root: root });
  } catch {
    mcpSnapshot.value = null;
  }
}

function jumpToMcpVerify(): void {
  state.exportOpen = false;
  state.settingsSection = "agents";
  state.settingsOpen = true;
}

watch(integrationsOpen, (open) => {
  if (open && !mcpSnapshot.value) void loadMcpSnapshot();
});
const prefixFilterOpen = ref(true);

function openAiWorkspace(): void {
  state.exportOpen = false;
  go("ai");
}

const PRESET_CARDS: { id: ExportPreset; titleKey: string; hintKey: string }[] = [
  { id: "html_portal", titleKey: "exportPresetHtmlTitle", hintKey: "exportPresetHtmlHint" },
  { id: "kb_wiki", titleKey: "exportPresetWikiTitle", hintKey: "exportPresetWikiHint" },
  { id: "kb_rag", titleKey: "exportPresetRagTitle", hintKey: "exportPresetRagHint" },
  { id: "kb_feishu_notion", titleKey: "exportPresetFeishuTitle", hintKey: "exportPresetFeishuHint" },
  { id: "csv_bundle", titleKey: "exportPresetCsvTitle", hintKey: "exportPresetCsvHint" },
];

type ExportProfileId = "cursor_minimal" | "full_audit" | "offline_dict";

const activeProfile = ref<ExportProfileId | "">("");

const EXPORT_PROFILES: { id: ExportProfileId; titleKey: string; hintKey: string; icon: string }[] = [
  { id: "cursor_minimal", titleKey: "exportProfileCursor", hintKey: "exportProfileCursorHint", icon: "sparkles" },
  { id: "full_audit", titleKey: "exportProfileAudit", hintKey: "exportProfileAuditHint", icon: "shield" },
  { id: "offline_dict", titleKey: "exportProfileOffline", hintKey: "exportProfileOfflineHint", icon: "file" },
];

async function applyExportProfile(profileId: ExportProfileId): Promise<void> {
  activeProfile.value = profileId;
  if (profileId === "cursor_minimal") {
    selectedPreset.value = "kb_rag";
    selectedAudience.value = "full";
    aiKbMaxLevel.value = "L2";
    const sorted = [...groups.value].sort((a, b) => b.tables - a.tables).slice(0, 3);
    if (sorted.length) selectedPrefixes.value = sorted.map((g) => g.prefix);
  } else if (profileId === "full_audit") {
    selectedPreset.value = "csv_bundle";
    selectedAudience.value = "full";
    aiKbMaxLevel.value = "L4";
    selectedPrefixes.value = groups.value.map((g) => g.prefix);
  } else {
    selectedPreset.value = "html_portal";
    selectedAudience.value = "business_safe";
    aiKbMaxLevel.value = "L2";
    selectedPrefixes.value = groups.value.map((g) => g.prefix);
  }
  selectedKey.value = "";
  await refresh();
}

const estimatedFootprint = computed(() => {
  const selectedGroups = groups.value.filter((g) => selectedPrefixes.value.includes(g.prefix));
  const tables = selectedGroups.length
    ? selectedGroups.reduce((acc, g) => acc + g.tables, 0)
    : (readinessCounts.value?.tables ?? 0);
  const fileCount = files.value.length || (selectedPreset.value === "html_portal" ? 1 : 4);
  const estBytes = files.value.reduce((acc, f) => acc + (f.exists ? f.bytes : 0), 0) || tables * 1450;
  const estKb = (estBytes / 1024).toFixed(1);
  const estTok = Math.round(estBytes / 4);
  const tokText = estTok >= 1000 ? `${(estTok / 1000).toFixed(1)}k` : String(estTok);
  return t("exportFootprintLabel", fileCount, estKb, tokText);
});

async function selectPreset(preset: ExportPreset): Promise<void> {
  if (selectedPreset.value === preset) return;
  activeProfile.value = "";
  selectedPreset.value = preset;
  selectedKey.value = "";
  await refresh();
}

const sheetOpen = computed({
  get: () => state.exportOpen,
  set: (open: boolean) => {
    if (!open) state.exportOpen = false;
  },
});

const overwriteOpen = computed({
  get: () => pendingOverwrite.value !== null,
  set: (open: boolean) => {
    if (!open) pendingOverwrite.value = null;
  },
});

const sheetModal = useModal({
  open: sheetOpen,
  container: sheetEl,
  busy,
  onClose: () => {
    state.exportOpen = false;
  },
});

const overwriteModal = useModal({
  open: overwriteOpen,
  container: confirmEl,
  busy,
  onClose: () => {
    pendingOverwrite.value = null;
  },
});

const files = computed(() => result.value?.files ?? []);

const current = computed(() => files.value.find((file) => file.key === selectedKey.value) ?? files.value[0] ?? null);

const labelOf = (key: string): string => {
  const file = files.value.find((item) => item.key === key);
  if (file?.group === "preset") return file.relative;
  return t(`artifact_${key}`);
};

const folderOf = (file: ArtifactInfo): string => {
  if (file.group === "preset") return `${selectedPreset.value}/`;
  const zh = state.lang === "zh";
  if (file.group === "knowledge") return zh ? "知识库/" : "knowledge/";
  return zh ? "报告/" : "report/";
};

type ExportBucketId = "prompt_core" | "ide_integration" | "machine_reference" | "human_report";

const BUCKET_ORDER: { id: ExportBucketId; titleKey: string; hintKey: string; badgeKey: string }[] = [
  { id: "prompt_core", titleKey: "exportGroupPromptTitle", hintKey: "exportGroupPromptHint", badgeKey: "exportBadgePrompt" },
  { id: "ide_integration", titleKey: "exportGroupIdeTitle", hintKey: "exportGroupIdeHint", badgeKey: "exportBadgeIde" },
  { id: "machine_reference", titleKey: "exportGroupRefTitle", hintKey: "exportGroupRefHint", badgeKey: "exportBadgeRef" },
  { id: "human_report", titleKey: "exportGroupHumanTitle", hintKey: "exportGroupHumanHint", badgeKey: "exportBadgeHuman" },
];

function bucketOf(file: ArtifactInfo): ExportBucketId {
  if (["llms", "ddl", "joins", "recipes", "traps"].includes(file.key)) return "prompt_core";
  if (["claude", "cursor", "agents", "mcp"].includes(file.key)) return "ide_integration";
  if (["manifest", "schema", "concepts"].includes(file.key)) return "machine_reference";
  return "human_report";
}

const groupedFiles = computed(() =>
  BUCKET_ORDER.map((bucket) => ({
    ...bucket,
    items: files.value.filter((file) => bucketOf(file) === bucket.id),
  })).filter((bucket) => bucket.items.length > 0),
);

const groupLabel = (group: ExportPrefixGroup): string => (group.prefix ? group.prefix : t("treeUnprefixed"));

const filteredGroups = computed(() => {
  const needle = groupQuery.value.trim().toLowerCase();
  if (!needle) return groups.value;
  return groups.value.filter((group) => groupLabel(group).toLowerCase().includes(needle));
});

const selectedGroupCount = computed(
  () => groups.value.filter((group) => selectedPrefixes.value.includes(group.prefix)).length,
);

const allGroupsSelected = computed(
  () => groups.value.length > 0 && selectedGroupCount.value === groups.value.length,
);

const allFilteredSelected = computed(
  () =>
    filteredGroups.value.length > 0 &&
    filteredGroups.value.every((group) => selectedPrefixes.value.includes(group.prefix)),
);

const noneSelected = computed(() => groups.value.length > 0 && selectedGroupCount.value === 0);

const existingCount = computed(() => files.value.filter((file) => file.exists).length);
const newFileCount = computed(() => files.value.filter((file) => !file.exists).length);

function sizeText(file: ArtifactInfo): string {
  if (!file.exists) return t("exportMissing");
  if (file.bytes < 1024) return t("exportSizeBytes", file.bytes);
  return `${(file.bytes / 1024).toFixed(1)} KB`;
}

function exportPrefixes(): string[] | null {
  if (!groups.value.length || allGroupsSelected.value) return null;
  return [...selectedPrefixes.value];
}

function toggleGroup(prefix: string): void {
  if (selectedPrefixes.value.includes(prefix)) {
    selectedPrefixes.value = selectedPrefixes.value.filter((item) => item !== prefix);
  } else {
    selectedPrefixes.value = [...selectedPrefixes.value, prefix];
  }
}

function selectAllGroups(): void {
  const picked = new Set([...selectedPrefixes.value, ...filteredGroups.value.map((group) => group.prefix)]);
  selectedPrefixes.value = groups.value.map((group) => group.prefix).filter((prefix) => picked.has(prefix));
}

function clearGroups(): void {
  selectedPrefixes.value = [];
}

let refreshSeq = 0;

async function refresh(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  const seq = ++refreshSeq;
  error.value = "";
  try {
    const next = await exportStatus({
      project_root: root,
      lang: state.lang,
      preset: selectedPreset.value,
      audience: selectedAudience.value,
      wiki_link_style: wikiLinkStyle.value,
    });
    if (seq !== refreshSeq) return;
    result.value = next;
    if (!files.value.some((file) => file.key === selectedKey.value)) {
      selectedKey.value = files.value[0]?.key ?? "";
    }
  } catch (reason) {
    if (seq === refreshSeq) error.value = String(reason);
  }
}

async function loadGroups(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  error.value = "";
  try {
    const response = await exportPrefixGroups(root);
    const loaded = Array.isArray(response) ? response : [];
    groups.value = loaded;
    if (!groupsLoaded.value) {
      selectedPrefixes.value = loaded.map((group) => group.prefix);
      groupsLoaded.value = true;
    } else {
      const available = new Set(loaded.map((group) => group.prefix));
      selectedPrefixes.value = selectedPrefixes.value.filter((prefix) => available.has(prefix));
    }
  } catch (reason) {
    error.value = String(reason);
  }
}

function parentDirOf(filePath: string): string {
  const separator = filePath.includes("\\") ? "\\" : "/";
  const parts = filePath.split(separator);
  return parts.length > 1 ? parts.slice(0, -1).join(separator) : filePath;
}

function showExportSuccess(message: string, targetDir: string): void {
  const dir = targetDir.trim();
  if (!dir) {
    showToast(message, { tone: "success" });
    return;
  }
  showToast(message, {
    tone: "success",
    action: {
      label: t("exportOpenFolder"),
      onClick: () => {
        void openPath(dir).catch((reason) => {
          error.value = String(reason);
        });
      },
    },
  });
}

async function exportAll(): Promise<void> {
  const root = projectRoot.value;
  if (!root || noneSelected.value || busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    const bundle = await exportBundle({
      project_root: root,
      lang: state.lang,
      prefixes: exportPrefixes(),
      preset: selectedPreset.value,
      audience: selectedAudience.value,
      wiki_link_style: wikiLinkStyle.value,
    });
    result.value = bundle;
    const first = files.value[0];
    if (first) selectedKey.value = first.key;
    const msg =
      selectedPreset.value === "html_portal"
        ? t("exportDone", bundle.files.length)
        : t("exportPresetDone", bundle.files.length);
    showExportSuccess(msg, bundle.directory || outputDirectory());
  } catch (reason) {
    error.value = String(reason);
  } finally {
    busy.value = false;
  }
}

async function exportOne(file: ArtifactInfo): Promise<void> {
  const root = projectRoot.value;
  if (!root || noneSelected.value || busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    const info = await exportArtifact({
      project_root: root,
      key: file.key,
      lang: state.lang,
      prefixes: exportPrefixes(),
    });
    if (result.value) {
      result.value = {
        ...result.value,
        files: result.value.files.map((item) => (item.key === info.key ? info : item)),
      };
    }
    selectedKey.value = info.key;
    const targetDir = info.path ? parentDirOf(info.path) : outputDirectory();
    showExportSuccess(t("exportOneDone", labelOf(info.key)), targetDir);
  } catch (reason) {
    error.value = String(reason);
  } finally {
    busy.value = false;
  }
}

function requestExportAll(): void {
  if (busy.value || noneSelected.value) return;
  if (existingCount.value > 0) {
    pendingOverwrite.value = { kind: "all", key: "", count: existingCount.value };
    return;
  }
  void exportAll();
}

function requestExportOne(file: ArtifactInfo): void {
  if (busy.value || noneSelected.value) return;
  if (file.exists) {
    pendingOverwrite.value = { kind: "one", key: file.key, count: 1 };
    return;
  }
  void exportOne(file);
}

async function confirmOverwrite(): Promise<void> {
  const pending = pendingOverwrite.value;
  if (!pending || busy.value) return;
  pendingOverwrite.value = null;
  if (pending.kind === "all") {
    await exportAll();
    return;
  }
  const file = files.value.find((item) => item.key === pending.key);
  if (file) await exportOne(file);
}

function quoteCliArg(raw: string): string {
  if (!raw) return '""';
  if (!/[\s"'$`\\]/.test(raw)) return raw;
  const escaped = raw.replace(/"/g, '\\"').replace(/\\+$/, (m) => m + m);
  return `"${escaped}"`;
}

function buildCliCommand(): string {
  const root = projectRoot.value || ".";
  const quotedRoot = quoteCliArg(root);
  if (selectedPreset.value === "kb_rag") {
    const parts = ["dbcanon", "ai-kb", quotedRoot, "--lang", state.lang];
    if (selectedAudience.value === "business_safe") parts.push("--max-level", "L2");
    return parts.join(" ");
  }
  const parts = ["dbcanon", "report", quotedRoot, "--lang", state.lang];
  const prefixes = exportPrefixes();
  if (prefixes?.length) parts.push("--prefix", quoteCliArg(prefixes.join(",")));
  return parts.join(" ");
}

async function copyCliCommand(): Promise<void> {
  if (!(await tryCopyText(buildCliCommand()))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("exportCliCopied"));
}

function buildMcpConfigJson(): string {
  const dir = projectRoot.value || outputDirectory() || ".";
  return JSON.stringify(
    {
      mcpServers: {
        dbcanon: {
          command: "dbcanon",
          args: ["mcp", dir],
        },
      },
    },
    null,
    2,
  );
}

async function copyMcpConfig(): Promise<void> {
  if (!(await tryCopyText(buildMcpConfigJson()))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("exportMcpCopied"));
}

function outputDirectory(): string {
  const directory = result.value?.directory ?? "";
  if (directory) return directory;
  const path = current.value?.path ?? "";
  if (!path) return projectRoot.value;
  const separator = path.includes("\\") ? "\\" : "/";
  return path.split(separator).slice(0, -1).join(separator);
}

async function openDirectory(): Promise<void> {
  const directory = outputDirectory();
  if (!directory) return;
  error.value = "";
  try {
    await openPath(directory);
  } catch (reason) {
    error.value = String(reason);
  }
}

async function openCurrentFile(): Promise<void> {
  if (!current.value?.exists || !current.value.path) return;
  error.value = "";
  try {
    await openPath(current.value.path);
  } catch (reason) {
    error.value = String(reason);
  }
}

const parsedManifest = computed(() => {
  if (current.value?.key !== "manifest" || !current.value.preview) return null;
  try {
    const parsed = JSON.parse(current.value.preview);
    return parsed && parsed.ai_readiness ? parsed : null;
  } catch {
    return null;
  }
});

const parsedJoins = computed(() => {
  if (current.value?.key !== "joins" || !current.value.preview) return null;
  try {
    const parsed = JSON.parse(current.value.preview);
    return parsed && Array.isArray(parsed.edges) ? parsed : null;
  } catch {
    return null;
  }
});

const parsedCsvRows = computed(() => {
  if (current.value?.key !== "inventory" || !current.value.preview) return [];
  return current.value.preview
    .split(/\r?\n/)
    .filter((line) => line.trim().length > 0)
    .slice(0, 15)
    .map((line) => line.split(",").map((cell) => cell.replace(/^"|"$/g, "")));
});

const hasRichPreview = computed(
  () => Boolean(parsedManifest.value || parsedJoins.value || parsedCsvRows.value.length > 1),
);


const contractBusy = ref<"" | "odcs" | "dbt" | "sarif">("");
const lastContract = ref<ExportStandardContractResult | null>(null);

async function runStandardExport(format: "odcs" | "dbt" | "sarif"): Promise<void> {
  const root = projectRoot.value;
  if (!root || contractBusy.value) return;
  contractBusy.value = format;
  error.value = "";
  try {
    const res = await exportStandardContract({ project_root: root, format });
    lastContract.value = res;
    const label =
      format === "odcs"
        ? t("exportStandardOdcs")
        : format === "dbt"
          ? t("exportStandardDbt")
          : t("exportStandardSarif");
    showExportSuccess(t("exportStandardDone", label, res.count), parentDirOf(res.output_path));
  } catch (reason) {
    error.value = String(reason);
  } finally {
    contractBusy.value = "";
  }
}

async function openLastContract(): Promise<void> {
  if (!lastContract.value?.output_path) return;
  try {
    await openPath(lastContract.value.output_path);
  } catch (reason) {
    error.value = String(reason);
  }
}

const AI_KB_LEVELS: ("L1" | "L2" | "L3" | "L4")[] = ["L1", "L2", "L3", "L4"];
const aiKbMaxLevel = ref<"L1" | "L2" | "L3" | "L4">("L2");
const aiKbBusy = ref(false);
const lastAiKb = ref<ExportAiKbResult | null>(null);
const readinessCounts = ref<CatalogCounts | null>(null);
const readinessGate = ref<GateReportView | null>(null);

async function loadReadiness(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  try {
    const [ov, gate] = await Promise.all([
      catalogOverview(root).catch(() => null),
      gateStatus(root).catch(() => null),
    ]);
    readinessCounts.value = ov?.ready ? ov.counts : null;
    readinessGate.value = gate;
    if (ov?.ready) {
      studioTables.value = ov.tables ?? [];
      studioDbType.value = ov.db_type || "sql";
    }
  } catch (reason) {
    console.warn("export readiness load failed", reason);
  }
}

async function runAiKbExport(): Promise<void> {
  const root = projectRoot.value;
  if (!root || aiKbBusy.value) return;
  aiKbBusy.value = true;
  error.value = "";
  try {
    const res = await exportAiKb({
      project_root: root,
      max_security_level: aiKbMaxLevel.value,
      lang: state.lang === "zh" ? "zh" : "en",
    });
    lastAiKb.value = res;
    showExportSuccess(t("exportAiKbDone", res.total_chunks, res.eval_pair_count), res.output_dir);
  } catch (reason) {
    error.value = String(reason);
  } finally {
    aiKbBusy.value = false;
  }
}

async function openLastAiKbDir(): Promise<void> {
  if (!lastAiKb.value?.output_dir) return;
  try {
    await openPath(lastAiKb.value.output_dir);
  } catch (reason) {
    error.value = String(reason);
  }
}

async function copyCurrent(): Promise<void> {
  if (!current.value?.preview) return;
  if (!(await tryCopyText(current.value.preview))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("toastCopied"));
}

const weeklyBusy = ref<"" | "html" | "markdown">("");
const lastWeekly = ref<WeeklyReportExportResult | null>(null);

const portalBusy = ref(false);
const lastPortal = ref<StaticPortalResultView | null>(null);

async function runExportStaticPortal(): Promise<void> {
  const root = projectRoot.value;
  if (!root || portalBusy.value) return;
  portalBusy.value = true;
  error.value = "";
  try {
    const res = await exportStaticPortal({ project_root: root });
    lastPortal.value = res;
    showExportSuccess(
      state.lang === "en"
        ? `Web portal exported: ${res.path}`
        : `交互式 Web 门户已导出：${res.path}`,
      parentDirOf(res.path),
    );
  } catch (reason) {
    error.value = String(reason);
  } finally {
    portalBusy.value = false;
  }
}

async function copyPortalPath(): Promise<void> {
  if (!lastPortal.value?.path) return;
  const ok = await tryCopyText(lastPortal.value.path);
  if (ok) {
    showToast(state.lang === "en" ? "Portal path copied" : "门户路径已复制", { tone: "success" });
  }
}

async function runWeeklyExport(format: "html" | "markdown"): Promise<void> {
  const root = projectRoot.value;
  if (!root || weeklyBusy.value) return;
  weeklyBusy.value = format;
  error.value = "";
  try {
    const res = await exportWeeklyReport({
      project_root: root,
      format,
      lang: state.lang === "zh" ? "zh" : "en",
    });
    lastWeekly.value = res;
    showExportSuccess(t("exportWeeklyDone", res.output_path), parentDirOf(res.output_path));
  } catch (reason) {
    error.value = String(reason);
  } finally {
    weeklyBusy.value = "";
  }
}

async function copyWeeklyPreview(): Promise<void> {
  const md = lastWeekly.value?.preview_markdown ?? "";
  if (!md) return;
  try {
    if (!(await tryCopyText(md))) { showToast(t("copyFailed"), { tone: "error" }); return; }
    toast(t("toastCopied"));
  } catch (reason) {
    error.value = String(reason);
  }
}

async function openLastWeeklyFile(): Promise<void> {
  if (!lastWeekly.value?.output_path) return;
  try {
    await openPath(lastWeekly.value.output_path);
  } catch (reason) {
    error.value = String(reason);
  }
}

type ExportSheetMode = "bundle" | "studio";
type StudioPresetId = "cursor" | "claude" | "windsurf" | "analyst";

const PINNED_STORAGE_KEY = "dbcanon.v3.pinnedTables";
const sheetMode = ref<ExportSheetMode>("bundle");
const studioTables = ref<CatalogTable[]>([]);
const studioDbType = ref("sql");
const studioQuery = ref("");
const studioSelected = ref<string[]>([]);
const studioPreset = ref<StudioPresetId>("cursor");
const studioBlocks = ref({
  schema: true,
  comments: true,
  safety: true,
  dialect: true,
});
const studioBuilding = ref(false);
const studioBuildDone = ref(0);
const studioBuildTotal = ref(0);
const studioOutput = ref("");
const studioColumnCache = ref<Record<string, CatalogColumn[]>>({});

const STUDIO_PRESETS: { id: StudioPresetId; titleKey: string; hintKey: string; filename: string }[] = [
  { id: "cursor", titleKey: "studioPresetCursor", hintKey: "studioPresetCursorHint", filename: ".cursorrules" },
  { id: "claude", titleKey: "studioPresetClaude", hintKey: "studioPresetClaudeHint", filename: "CLAUDE.md" },
  { id: "windsurf", titleKey: "studioPresetWindsurf", hintKey: "studioPresetWindsurfHint", filename: ".windsurfrules" },
  { id: "analyst", titleKey: "studioPresetAnalyst", hintKey: "studioPresetAnalystHint", filename: "dbcanon-analyst-context.md" },
];

const studioFilteredTables = computed(() => {
  const needle = studioQuery.value.trim().toLowerCase();
  if (!needle) return studioTables.value;
  return studioTables.value.filter((tbl) =>
    `${tbl.name} ${tbl.schema} ${tbl.comment ?? ""}`.toLowerCase().includes(needle),
  );
});

const studioSelectedSet = computed(() => new Set(studioSelected.value));

function studioCoverageOf(tbl: CatalogTable): number {
  if (!tbl.column_count) return 0;
  return Math.round(((tbl.column_count - tbl.missing_count) / tbl.column_count) * 1000) / 10;
}

function toggleStudioTable(name: string): void {
  if (studioSelectedSet.value.has(name)) {
    studioSelected.value = studioSelected.value.filter((item) => item !== name);
  } else {
    studioSelected.value = [...studioSelected.value, name];
  }
}

function selectStudioPinned(): void {
  const scope = activeConnection.value?.id || "default";
  let pinned: string[] = [];
  try {
    const raw = localStorage.getItem(PINNED_STORAGE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as Record<string, string[]>;
      pinned = Array.isArray(parsed?.[scope]) ? parsed[scope] : [];
    }
  } catch {
    pinned = [];
  }
  const available = new Set(studioTables.value.map((tbl) => tbl.name));
  const matched = pinned.filter((name) => available.has(name));
  if (!matched.length) {
    toast(t("studioNoPinned"));
    return;
  }
  studioSelected.value = matched;
}

function selectStudioTop10(): void {
  const sorted = [...studioTables.value]
    .sort((a, b) => b.column_count - a.column_count || a.name.localeCompare(b.name))
    .slice(0, 10);
  studioSelected.value = sorted.map((tbl) => tbl.name);
}

function clearStudioSelection(): void {
  studioSelected.value = [];
}

const studioTokenStats = computed(() => {
  const text = studioOutput.value;
  if (!text) return null;
  const chars = text.length;
  const tokens = Math.max(1, Math.round(chars / 4));
  const tokenLabel = tokens >= 1000 ? `${(tokens / 1000).toFixed(1)}k` : String(tokens);
  return { chars, tokens, label: t("studioTokenEstimate", tokenLabel, chars) };
});

function studioFilename(): string {
  return STUDIO_PRESETS.find((p) => p.id === studioPreset.value)?.filename ?? "dbcanon-context.md";
}

function formatStudioContext(pickedTables: CatalogTable[], cache: Record<string, CatalogColumn[]>): string {
  const connName = activeConnection.value?.name || "database";
  const dbType = studioDbType.value || "sql";
  const stamp = new Date().toISOString().slice(0, 10);
  const lines: string[] = [];
  if (studioPreset.value === "cursor") {
    lines.push(`# Cursor Database Rules — ${connName}`, "", `> Generated by dbcanon on ${stamp} · Dialect: \`${dbType}\` · Tables: ${pickedTables.length}`, "");
  } else if (studioPreset.value === "claude") {
    lines.push(`# CLAUDE.md — Database Context (${connName})`, "", `Generated by dbcanon on ${stamp} for read-only schema grounding (\`${dbType}\`, ${pickedTables.length} tables).`, "");
  } else if (studioPreset.value === "windsurf") {
    lines.push(`# Windsurf Rules — ${connName}`, "", `Dialect: \`${dbType}\` | Tables: ${pickedTables.length} | Updated: ${stamp}`, "");
  } else {
    lines.push(`# Data Analyst SQL Prompt Context — ${connName}`, "", `Use the following verified schema definitions (${dbType}, ${pickedTables.length} tables, as of ${stamp}) to answer analytics questions accurately.`, "");
  }

  if (studioBlocks.value.safety) {
    lines.push(
      "## Read-Only & Safety Rules",
      "- Generate strictly read-only SQL (`SELECT` / `WITH` CTEs only).",
      "- Never emit `INSERT`, `UPDATE`, `DELETE`, `DROP`, `ALTER`, or `TRUNCATE`.",
      "- Always apply a reasonable `LIMIT` clause (e.g., `LIMIT 100`) on exploratory queries.",
      "- Respect security levels (`L3`/`L4`) and masking policies on sensitive columns.",
      "",
    );
  }

  if (studioBlocks.value.dialect) {
    const lower = dbType.toLowerCase();
    const hints: string[] = [`- Target SQL dialect: \`${dbType}\`.`];
    if (lower.includes("postgres")) {
      hints.push("- Prefer `ILIKE`, `DATE_TRUNC(...)`, `COALESCE`, and double-quoted identifiers when needed.");
    } else if (lower.includes("mysql") || lower.includes("maria")) {
      hints.push("- Use backticks for reserved identifiers and `DATE_FORMAT` / `IFNULL` idioms.");
    } else if (lower.includes("sqlite")) {
      hints.push("- Avoid unsupported window/date functions; use `strftime` and standard ANSI SQL.");
    } else if (lower.includes("duckdb")) {
      hints.push("- Prefer standard ANSI SQL and DuckDB-friendly CTE pipelines.");
    } else {
      hints.push("- Prefer ANSI-compatible SQL with explicit column projections and `JOIN` conditions.");
    }
    lines.push("## SQL Dialect Hints", ...hints, "");
  }

  if (studioBlocks.value.schema || studioBlocks.value.comments) {
    lines.push("## Schema Reference", "");
    for (const tbl of pickedTables) {
      lines.push(`### \`${tbl.name}\``);
      const metaParts: string[] = [`schema: \`${tbl.schema}\``, `kind: \`${tbl.kind}\``, `columns: ${tbl.column_count}`];
      if (tbl.security_level) metaParts.push(`security: \`${tbl.security_level}\``);
      if (tbl.owner) metaParts.push(`owner: ${tbl.owner}`);
      lines.push(`- ${metaParts.join(" · ")}`);
      if (studioBlocks.value.comments && tbl.comment) {
        lines.push(`- Table description: ${tbl.comment}`);
      }
      const cols = cache[tbl.name] ?? [];
      if (cols.length > 0) {
        lines.push("");
        const zh = state.lang === "zh";
        if (studioBlocks.value.schema && studioBlocks.value.comments) {
          lines.push(zh ? "| 字段 | 类型 | 键 | 可空 | 注释 / 业务含义 |" : "| Column | Type | Keys | Nullable | Comment / Meaning |");
          lines.push("| --- | --- | --- | --- | --- |");
          for (const col of cols) {
            const keys = col.primary_key ? "PK" : col.unique ? "UK" : "—";
            const desc = (col.meaning || col.source_comment || "—").replace(/\|/g, "\\|").replace(/\r?\n/g, " ");
            lines.push(`| \`${col.name}\` | \`${col.data_type}\` | ${keys} | ${col.nullable ? "YES" : "NO"} | ${desc} |`);
          }
        } else if (studioBlocks.value.schema) {
          lines.push(zh ? "| 字段 | 类型 | 键 | 可空 |" : "| Column | Type | Keys | Nullable |");
          lines.push("| --- | --- | --- | --- |");
          for (const col of cols) {
            const keys = col.primary_key ? "PK" : col.unique ? "UK" : "—";
            lines.push(`| \`${col.name}\` | \`${col.data_type}\` | ${keys} | ${col.nullable ? "YES" : "NO"} |`);
          }
        } else {
          lines.push(zh ? "| 字段 | 注释 / 业务含义 |" : "| Column | Comment / Meaning |");
          lines.push("| --- | --- |");
          for (const col of cols) {
            const desc = (col.meaning || col.source_comment || "—").replace(/\|/g, "\\|").replace(/\r?\n/g, " ");
            lines.push(`| \`${col.name}\` | ${desc} |`);
          }
        }
      }
      lines.push("");
    }
  }

  return lines.join("\n").trim() + "\n";
}

async function buildStudioContext(): Promise<void> {
  const root = projectRoot.value;
  if (!root || !studioSelected.value.length || studioBuilding.value) return;
  const picked = studioTables.value.filter((tbl) => studioSelectedSet.value.has(tbl.name));
  if (!picked.length) return;
  const cacheSnapshot = { ...studioColumnCache.value };
  const missing = picked.filter((tbl) => !(tbl.name in cacheSnapshot));
  studioBuildTotal.value = missing.length;
  studioBuildDone.value = 0;
  studioBuilding.value = true;
  error.value = "";
  try {
    for (let i = 0; i < missing.length; i += 6) {
      const batch = missing.slice(i, i + 6);
      const settled = await Promise.allSettled(
        batch.map((tbl) => tableDetail(root, tbl.name, false)),
      );
      for (let j = 0; j < batch.length; j += 1) {
        const res = settled[j];
        if (res.status === "fulfilled") cacheSnapshot[batch[j].name] = res.value.columns ?? [];
      }
      studioBuildDone.value = Math.min(missing.length, studioBuildDone.value + batch.length);
    }
    studioColumnCache.value = cacheSnapshot;
    studioOutput.value = formatStudioContext(picked, cacheSnapshot);
  } catch (reason) {
    error.value = String(reason);
  } finally {
    studioBuilding.value = false;
  }
}

async function copyStudioPrompt(): Promise<void> {
  if (!studioOutput.value) return;
  if (!(await tryCopyText(studioOutput.value))) { showToast(t("copyFailed"), { tone: "error" }); return; }
  toast(t("studioCopied"));
}

function sendStudioToAiWorkspace(): void {
  if (!studioOutput.value) return;
  askAiWithContext({
    prompt: state.lang === "zh" ? "请基于以下导出的表结构与治理上下文进行分析。" : "Analyze the following exported schema and governance context.",
    snippet: studioOutput.value,
    autoSend: false,
  });
  sheetModal.close();
}

function downloadStudioMd(): void {
  if (!studioOutput.value) return;
  const filename = studioFilename();
  downloadBlob(new Blob([studioOutput.value], { type: "text/markdown;charset=utf-8" }), filename);
  toast(t("studioDownloaded", filename));
}

watch([selectedAudience, wikiLinkStyle], () => {
  void refresh();
});

watch(projectRoot, () => {
  groups.value = [];
  groupsLoaded.value = false;
  selectedPrefixes.value = [];
  studioTables.value = [];
  studioColumnCache.value = {};
  lastContract.value = null;
  lastAiKb.value = null;
  lastWeekly.value = null;
  studioOutput.value = "";
  void refresh();
  void loadGroups();
  void loadReadiness();
});

onMounted(() => {
  void refresh();
  void loadGroups();
  void loadReadiness();
});
</script>

<template>
  <div class="backdrop export-sheet-scope" @click.self="sheetModal.closeFromOverlay()">
    <div ref="sheetEl" class="modal-sheet" role="dialog" aria-modal="true" :aria-label="t('exportTitle')">
      <div class="modal-head">
        <div>
          <div class="modal-title">{{ t("exportTitle") }}</div>
          <div class="section-note">{{ t("exportDesc") }}</div>
        </div>
        <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="sheetModal.close()">
          <Icon name="close" :size="15" />
        </button>
      </div>
      <div class="modal-body">
        <div class="export-mode-bar">
          <div class="export-mode-tabs" role="tablist" :aria-label="t('exportTitle')">
            <button
              type="button"
              role="tab"
              class="export-mode-tab"
              :class="{ active: sheetMode === 'bundle' }"
              :aria-selected="sheetMode === 'bundle'"
              @click="sheetMode = 'bundle'"
            >
              <Icon name="export" :size="13" />
              <span>{{ t("exportModeBundle") }}</span>
            </button>
            <button
              type="button"
              role="tab"
              class="export-mode-tab"
              :class="{ active: sheetMode === 'studio' }"
              :aria-selected="sheetMode === 'studio'"
              @click="sheetMode = 'studio'"
            >
              <Icon name="sparkles" :size="13" />
              <span>{{ t("exportModePromptExport") }}</span>
            </button>
          </div>
          <button type="button" class="btn btn-sm export-ai-jump" @click="openAiWorkspace()">
            <Icon name="sparkles" :size="12" />
            <span>{{ t("exportOpenAiStudio") }}</span>
            <Icon name="arrowUpRight" :size="11" />
          </button>
        </div>

        <template v-if="sheetMode === 'bundle'">
        <section class="export-quick-section" :aria-label="t('exportQuickTitle')">
          <div class="export-quick-grid">
            <article class="export-quick-card">
              <div class="export-quick-head">
                <span class="export-quick-icon" aria-hidden="true"><Icon name="file" :size="15" /></span>
                <div class="export-quick-copy">
                  <div class="export-quick-title">{{ t("exportQuickDocsTitle") }}</div>
                  <p class="section-note export-quick-hint">{{ t("exportQuickDocsHint") }}</p>
                </div>
              </div>
              <div class="export-quick-actions">
                <button
                  type="button"
                  class="btn btn-sm btn-primary"
                  :disabled="busy || noneSelected"
                  @click="requestExportAll()"
                >
                  <Icon name="export" :size="12" />
                  <span>{{ t("exportQuickDocsAction") }}</span>
                </button>
                <span class="export-footprint-pill mono tabular">{{ estimatedFootprint }}</span>
              </div>
            </article>

            <article class="export-quick-card">
              <div class="export-quick-head">
                <span class="export-quick-icon is-accent" aria-hidden="true"><Icon name="sparkles" :size="15" /></span>
                <div class="export-quick-copy">
                  <div class="export-quick-title">{{ t("exportQuickAiKbTitle") }}</div>
                  <p class="section-note export-quick-hint">{{ t("exportQuickAiKbHint") }}</p>
                </div>
              </div>
              <div class="export-quick-levels" role="group" :aria-label="t('exportAiKbLevelLabel')">
                <button
                  v-for="lv in AI_KB_LEVELS"
                  :key="lv"
                  type="button"
                  class="export-aikb-pill mono"
                  :class="{ active: aiKbMaxLevel === lv }"
                  :aria-pressed="aiKbMaxLevel === lv"
                  :disabled="aiKbBusy"
                  @click="aiKbMaxLevel = lv"
                >
                  {{ lv }}
                </button>
              </div>
              <div class="export-quick-actions">
                <button
                  type="button"
                  class="btn btn-sm btn-primary"
                  :disabled="aiKbBusy"
                  @click="runAiKbExport()"
                >
                  <span>{{ t("exportAiKbRun") }}</span>
                </button>
                <button
                  v-if="lastAiKb"
                  type="button"
                  class="btn btn-sm"
                  @click="openLastAiKbDir()"
                >
                  {{ t("exportAiKbOpenDir") }}
                </button>
              </div>
              <div v-if="lastAiKb" class="export-quick-result mono tabular">
                <span>{{ t("exportAiKbSummary", lastAiKb.total_chunks, lastAiKb.total_tokens, lastAiKb.eval_pair_count, lastAiKb.included_tables, lastAiKb.profiled_enum_columns, lastAiKb.metric_chunks, lastAiKb.lineage_linked_tables) }}</span>
                <span v-if="lastAiKb.excluded_tables_by_security > 0" class="export-aikb-filtered">
                  {{ t("exportAiKbFiltered", lastAiKb.excluded_tables_by_security) }}
                </span>
              </div>
            </article>

            <article class="export-quick-card">
              <div class="export-quick-head">
                <span class="export-quick-icon" aria-hidden="true"><Icon name="barChart" :size="15" /></span>
                <div class="export-quick-copy">
                  <div class="export-quick-title">{{ t("exportQuickWeeklyTitle") }}</div>
                  <p class="section-note export-quick-hint">{{ t("exportQuickWeeklyHint") }}</p>
                </div>
              </div>
              <div class="export-quick-actions">
                <button
                  type="button"
                  class="btn btn-sm btn-primary"
                  :disabled="Boolean(weeklyBusy)"
                  @click="runWeeklyExport('html')"
                >
                  {{ t("exportWeeklyHtml") }}
                </button>
                <button
                  type="button"
                  class="btn btn-sm"
                  :disabled="Boolean(weeklyBusy)"
                  @click="runWeeklyExport('markdown')"
                >
                  {{ t("exportWeeklyMarkdown") }}
                </button>
                <button
                  v-if="lastWeekly && lastWeekly.preview_markdown"
                  type="button"
                  class="btn btn-sm btn-quiet"
                  @click="copyWeeklyPreview()"
                >
                  <Icon name="copy" :size="12" />
                  <span>{{ t("exportWeeklyCopyPreview") }}</span>
                </button>
                <button
                  v-if="lastWeekly"
                  type="button"
                  class="btn btn-sm"
                  @click="openLastWeeklyFile()"
                >
                  {{ t("exportWeeklyOpenFile") }}
                </button>
              </div>
              <div v-if="lastWeekly" class="export-quick-result mono tabular">
                <span>{{ t("exportWeeklySummary", lastWeekly.total_tables, Number(lastWeekly.coverage_pct).toFixed(1), lastWeekly.open_issues) }}</span>
              </div>
            </article>

            <article class="export-quick-card">
              <div class="export-quick-head">
                <span class="export-quick-icon is-accent" aria-hidden="true"><Icon name="layers" :size="15" /></span>
                <div class="export-quick-copy">
                  <div class="export-quick-title">{{ state.lang === "en" ? "Interactive Web Portal" : "交互式 Web 数据门户" }}</div>
                  <p class="section-note export-quick-hint">{{ state.lang === "en" ? "Single-file HTML catalog with lineage, metrics, and saved SQL." : "单文件离线 HTML 门户，含表字典、血缘、指标与常用 SQL。" }}</p>
                </div>
              </div>
              <div class="export-quick-actions">
                <button
                  type="button"
                  class="btn btn-sm btn-primary"
                  :disabled="portalBusy || !projectRoot"
                  @click="runExportStaticPortal()"
                >
                  <Icon name="export" :size="12" />
                  <span>{{ portalBusy ? (state.lang === "en" ? "Exporting..." : "导出中...") : (state.lang === "en" ? "Export Interactive Web Portal" : "导出交互式 Web 门户") }}</span>
                </button>
                <button
                  v-if="lastPortal"
                  type="button"
                  class="btn btn-sm btn-quiet"
                  @click="copyPortalPath()"
                >
                  <Icon name="copy" :size="12" />
                  <span>{{ state.lang === "en" ? "Copy Path" : "复制路径" }}</span>
                </button>
              </div>
              <div v-if="lastPortal" class="export-quick-result mono tabular">
                <span>{{ state.lang === "en" ? `${lastPortal.table_count} tables · ${lastPortal.lineage_edges} edges · ${lastPortal.metric_count} metrics · ${lastPortal.saved_sql_count} SQL` : `${lastPortal.table_count} 表 · ${lastPortal.lineage_edges} 血缘 · ${lastPortal.metric_count} 指标 · ${lastPortal.saved_sql_count} 常用 SQL` }}</span>
                <span class="muted">{{ lastPortal.path }}</span>
              </div>
            </article>
          </div>
        </section>

        <div class="export-disclosure">
          <button
            type="button"
            class="export-disclosure-head"
            :aria-expanded="advancedOptionsOpen"
            @click="advancedOptionsOpen = !advancedOptionsOpen"
          >
            <span class="export-disclosure-title">
              <Icon :name="advancedOptionsOpen ? 'chevronDown' : 'chevronRight'" :size="13" />
              <span>{{ t("exportAdvancedToggle") }}</span>
            </span>
            <span class="export-footprint-pill mono tabular">{{ estimatedFootprint }}</span>
          </button>
          <div v-if="advancedOptionsOpen" class="export-disclosure-body">
            <div class="export-profile-bar">
              <div class="export-profile-head">
                <span class="export-prefix-title">{{ t("exportProfileTitle") }}</span>
              </div>
              <div class="export-profile-grid" role="group" :aria-label="t('exportProfileTitle')">
                <button
                  v-for="prof in EXPORT_PROFILES"
                  :key="prof.id"
                  type="button"
                  class="export-profile-btn"
                  :class="{ active: activeProfile === prof.id }"
                  :aria-pressed="activeProfile === prof.id"
                  @click="applyExportProfile(prof.id)"
                >
                  <Icon :name="prof.icon" :size="13" />
                  <span class="export-profile-copy">
                    <span class="export-profile-name">{{ t(prof.titleKey) }}</span>
                    <span class="export-profile-hint">{{ t(prof.hintKey) }}</span>
                  </span>
                </button>
              </div>
            </div>
            <div class="export-preset-panel">
              <div class="export-preset-head">
                <span class="export-prefix-title">{{ t("exportPresetTitle") }}</span>
                <div class="export-preset-options">
                  <div class="export-opt-group">
                    <span class="section-note">{{ t("exportAudienceLabel") }}</span>
                    <div class="export-opt-pills" role="group" :aria-label="t('exportAudienceLabel')">
                      <button
                        type="button"
                        class="export-opt-pill"
                        :class="{ active: selectedAudience === 'full' }"
                        :aria-pressed="selectedAudience === 'full'"
                        :disabled="Boolean(busy)"
                        @click="selectedAudience = 'full'"
                      >
                        {{ t("exportAudienceFull") }}
                      </button>
                      <button
                        type="button"
                        class="export-opt-pill"
                        :class="{ active: selectedAudience === 'business_safe' }"
                        :aria-pressed="selectedAudience === 'business_safe'"
                        :disabled="Boolean(busy)"
                        @click="selectedAudience = 'business_safe'"
                      >
                        {{ t("exportAudienceSafe") }}
                      </button>
                    </div>
                  </div>
                  <div v-if="selectedPreset === 'kb_wiki'" class="export-opt-group">
                    <span class="section-note">{{ t("exportLinkStyleLabel") }}</span>
                    <div class="export-opt-pills" role="group" :aria-label="t('exportLinkStyleLabel')">
                      <button
                        type="button"
                        class="export-opt-pill"
                        :class="{ active: wikiLinkStyle === 'relative' }"
                        :aria-pressed="wikiLinkStyle === 'relative'"
                        :disabled="Boolean(busy)"
                        @click="wikiLinkStyle = 'relative'"
                      >
                        {{ t("exportLinkRelative") }}
                      </button>
                      <button
                        type="button"
                        class="export-opt-pill"
                        :class="{ active: wikiLinkStyle === 'wikilink' }"
                        :aria-pressed="wikiLinkStyle === 'wikilink'"
                        :disabled="Boolean(busy)"
                        @click="wikiLinkStyle = 'wikilink'"
                      >
                        {{ t("exportLinkWiki") }}
                      </button>
                    </div>
                  </div>
                </div>
              </div>
              <div class="export-preset-grid" role="group" :aria-label="t('exportPresetTitle')">
                <button
                  v-for="card in PRESET_CARDS"
                  :key="card.id"
                  type="button"
                  class="export-preset-card"
                  :class="{ active: selectedPreset === card.id }"
                  :aria-pressed="selectedPreset === card.id"
                  @click="selectPreset(card.id)"
                >
                  <span class="export-preset-card-title">{{ t(card.titleKey) }}</span>
                  <span class="export-preset-card-hint">{{ t(card.hintKey) }}</span>
                </button>
              </div>
            </div>
            <div v-if="readinessCounts || readinessGate" class="export-readiness-bar tabular">
              <span v-if="readinessCounts?.raw_comment_coverage_pct !== undefined" class="export-readiness-chip">
                {{ t("exportReadinessRaw") }} <strong>{{ readinessCounts.raw_comment_coverage_pct.toFixed(1) }}%</strong>
              </span>
              <span v-if="readinessCounts" class="export-readiness-chip">
                {{ t("exportReadinessEffective") }} <strong>{{ readinessCounts.coverage_pct.toFixed(1) }}%</strong>
              </span>
              <span v-if="readinessGate" class="export-readiness-chip">
                {{ t("exportReadinessUnconfirmedMasking") }} <strong>{{ readinessGate.metrics.unconfirmed_pii_columns ?? 0 }}</strong>
              </span>
              <span v-if="readinessGate" class="export-readiness-chip">
                {{ t("exportReadinessConflicts") }} <strong>{{ readinessGate.metrics.conflicts }}</strong>
              </span>
            </div>
            <p class="export-masking-hint" role="note">
              <strong>{{ t("exportMaskingHintTitle") }}</strong>{{ t("exportMaskingHintBody") }}
            </p>
          </div>
        </div>

        <div class="export-disclosure">
          <button
            type="button"
            class="export-disclosure-head"
            :aria-expanded="prefixFilterOpen"
            @click="prefixFilterOpen = !prefixFilterOpen"
          >
            <span class="export-disclosure-title">
              <Icon :name="prefixFilterOpen ? 'chevronDown' : 'chevronRight'" :size="13" />
              <span>{{ t("exportPrefixTitle") }}</span>
            </span>
            <span class="section-note tabular">{{ t("exportPrefixSelected", selectedGroupCount, groups.length) }}</span>
          </button>
          <div v-if="prefixFilterOpen" class="export-disclosure-body export-prefix-panel">
            <div class="export-prefix-head">
              <input
                v-model="groupQuery"
                class="input export-prefix-search"
                type="search"
                :placeholder="t('exportPrefixSearch')"
                :aria-label="t('exportPrefixSearch')"
              />
              <div class="export-prefix-actions">
                <button class="btn btn-sm" :disabled="!filteredGroups.length || allFilteredSelected" @click="selectAllGroups()">
                  {{ t("exportPrefixAll") }}
                </button>
                <button class="btn btn-sm" :disabled="!selectedPrefixes.length" @click="clearGroups()">
                  {{ t("exportPrefixClear") }}
                </button>
              </div>
            </div>
            <div class="export-prefix-list">
              <button
                v-for="group in filteredGroups"
                :key="group.prefix || '__none__'"
                type="button"
                class="semantic-table-chip"
                :class="{ active: selectedPrefixes.includes(group.prefix) }"
                :aria-pressed="selectedPrefixes.includes(group.prefix)"
                @click="toggleGroup(group.prefix)"
              >
                <span class="semantic-check" aria-hidden="true"></span>
                <span :class="{ mono: Boolean(group.prefix) }">{{ groupLabel(group) }}</span>
                <span class="section-note">{{ t("exportPrefixGroupCount", group.tables, group.fields) }}</span>
              </button>
              <span v-if="!filteredGroups.length" class="section-note">{{ t("exportPrefixNoMatch") }}</span>
            </div>
            <p v-if="noneSelected" class="section-note export-prefix-empty">{{ t("exportPrefixEmpty") }}</p>
          </div>
        </div>

        <div class="export-disclosure-row">
          <div class="export-disclosure export-disclosure-half">
            <button
              type="button"
              class="export-disclosure-head"
              :aria-expanded="standardsOpen"
              @click="standardsOpen = !standardsOpen"
            >
              <span class="export-disclosure-title">
                <Icon :name="standardsOpen ? 'chevronDown' : 'chevronRight'" :size="13" />
                <span>{{ t("exportStandardsToggle") }}</span>
              </span>
            </button>
            <div v-if="standardsOpen" class="export-disclosure-body">
              <p class="section-note">{{ t("exportStandardsHint") }}</p>
              <div class="export-standards-actions">
                <button
                  type="button"
                  class="btn btn-sm"
                  :disabled="Boolean(contractBusy)"
                  @click="runStandardExport('odcs')"
                >
                  {{ t("exportStandardOdcs") }}
                </button>
                <button
                  type="button"
                  class="btn btn-sm"
                  :disabled="Boolean(contractBusy)"
                  @click="runStandardExport('dbt')"
                >
                  {{ t("exportStandardDbt") }}
                </button>
                <button
                  type="button"
                  class="btn btn-sm"
                  :disabled="Boolean(contractBusy)"
                  @click="runStandardExport('sarif')"
                >
                  {{ t("exportStandardSarif") }}
                </button>
                <button
                  v-if="lastContract"
                  type="button"
                  class="btn btn-sm btn-primary"
                  @click="openLastContract()"
                >
                  {{ t("exportStandardOpen") }}
                </button>
              </div>
            </div>
          </div>

          <div class="export-disclosure export-disclosure-half">
            <button
              type="button"
              class="export-disclosure-head"
              :aria-expanded="integrationsOpen"
              @click="integrationsOpen = !integrationsOpen"
            >
              <span class="export-disclosure-title">
                <Icon :name="integrationsOpen ? 'chevronDown' : 'chevronRight'" :size="13" />
                <span>{{ t("exportIntegrationsToggle") }}</span>
              </span>
            </button>
            <div v-if="integrationsOpen" class="export-disclosure-body">
              <div class="export-standards-actions">
                <button type="button" class="btn btn-sm" :disabled="busy" :title="t('exportCopyMcpHint')" @click="copyMcpConfig()">
                  <Icon name="copy" :size="12" />
                  <span>{{ t("exportCopyMcp") }}</span>
                </button>
                <button type="button" class="btn btn-sm" :disabled="busy" @click="copyCliCommand()">
                  <Icon name="terminal" :size="12" />
                  <span>{{ t("exportCopyCli") }}</span>
                </button>
                <button type="button" class="btn btn-sm" @click="jumpToMcpVerify()">
                  <Icon name="scan" :size="12" />
                  <span>{{ state.lang === "zh" ? "前往 MCP 体检" : "Open MCP Check" }}</span>
                </button>
              </div>
              <div v-if="mcpSnapshot" class="export-standards-actions">
                <span class="chip mono">{{ state.lang === "zh" ? "血缘" : "Lineage" }} {{ mcpSnapshot.lineage_graph_count }}</span>
                <span class="chip mono">{{ state.lang === "zh" ? "常用 SQL" : "Saved SQL" }} {{ mcpSnapshot.saved_sql_count }}</span>
                <span class="chip mono">{{ state.lang === "zh" ? "待处理 AI 提问" : "Open AI Req" }} {{ mcpSnapshot.open_ai_requests }}</span>
              </div>
            </div>
          </div>
        </div>

        <div class="export-split">
          <div class="export-sidebar">
            <div class="export-sidebar-title">
              <span>{{ t("exportAllFiles", files.length) }}</span>
              <span v-if="files.length" class="export-blast-summary tabular">
                {{ t("exportBlastSummary", newFileCount, existingCount) }}
              </span>
            </div>
            <div class="section-note export-sidebar-hint">{{ t("exportFilesHint") }}</div>
            <div v-for="bucket in groupedFiles" :key="bucket.id" class="export-bucket" :data-bucket="bucket.id">
              <div class="export-bucket-head">
                <span class="export-bucket-title">{{ t(bucket.titleKey) }}</span>
                <span class="export-bucket-badge" :class="bucket.id">{{ t(bucket.badgeKey) }}</span>
              </div>
              <div class="section-note export-bucket-hint">{{ t(bucket.hintKey) }}</div>
              <button
                v-for="file in bucket.items"
                :key="file.key"
                class="export-file-btn"
                :class="{ active: current?.key === file.key }"
                @click="selectedKey = file.key"
              >
                <span class="export-file-row">
                  <span class="export-file-main">
                    <span class="mono export-folder-tag" :class="{ knowledge: file.group === 'knowledge' }">{{ folderOf(file) }}</span>
                    <span class="export-file-label">{{ labelOf(file.key) }}</span>
                  </span>
                  <span class="export-file-status-wrap">
                    <span class="export-status-pill" :class="file.exists ? 'overwrite' : 'new'">
                      {{ file.exists ? t("exportStatusOverwrite") : t("exportStatusNew") }}
                    </span>
                    <span class="mono tabular export-file-size">{{ sizeText(file) }}</span>
                  </span>
                </span>
              </button>
            </div>
            <div v-if="!files.length" class="section-note export-file-empty">{{ t("exportEmpty") }}</div>
          </div>

          <div class="code-well export-well">
            <div class="code-well-head">
              <span class="mono export-well-title">{{ current?.relative ?? t("exportSelect") }}</span>
              <div class="export-well-actions">
                <div v-if="hasRichPreview" class="export-mode-switch">
                  <button
                    type="button"
                    class="btn btn-sm"
                    :class="{ 'btn-primary': previewMode === 'visual' }"
                    @click="previewMode = 'visual'"
                  >
                    {{ t("exportViewVisual") }}
                  </button>
                  <button
                    type="button"
                    class="btn btn-sm"
                    :class="{ 'btn-primary': previewMode === 'source' }"
                    @click="previewMode = 'source'"
                  >
                    {{ t("exportViewSource") }}
                  </button>
                </div>
                <button v-if="current?.key === 'dictionary' && current?.exists" class="btn btn-sm" @click="openCurrentFile()">
                  {{ t("exportOpenFile") }}
                </button>
                <button class="btn btn-sm" :disabled="!current || noneSelected" @click="current && requestExportOne(current)">
                  {{ t("exportOne") }}
                </button>
                <button class="btn btn-sm" :disabled="!current" @click="openDirectory()">{{ t("exportOpenDir") }}</button>
                <button class="btn btn-sm" :disabled="!current?.preview" @click="copyCurrent()">{{ t("exportCopy") }}</button>
              </div>
            </div>
            <div v-if="hasRichPreview && previewMode === 'visual'" class="export-rich-preview">
              <div v-if="parsedManifest" class="manifest-card">
                <div class="manifest-hero">
                  <div>
                    <div class="section-note">{{ t("exportAiReadiness") }}</div>
                    <div class="manifest-score tabular">{{ parsedManifest.ai_readiness.score }}<span>/100</span></div>
                  </div>
                  <div class="manifest-stat">
                    <div class="section-note">{{ t("exportTokenBudget") }}</div>
                    <div class="mono tabular">{{ parsedManifest.summary?.total_estimated_tokens ?? 0 }} tok</div>
                  </div>
                </div>
                <div class="manifest-bars">
                  <div class="manifest-bar-row"><span>{{ t("exportManifestComment") }}</span><div class="mtrack"><i :style="{ width: parsedManifest.ai_readiness.comment_coverage_pct + '%' }"></i></div><span class="mono">{{ Number(parsedManifest.ai_readiness.comment_coverage_pct).toFixed(1) }}%</span></div>
                  <div class="manifest-bar-row"><span>{{ t("exportManifestConfirmed") }}</span><div class="mtrack"><i :style="{ width: parsedManifest.ai_readiness.confirmed_semantic_pct + '%' }"></i></div><span class="mono">{{ parsedManifest.ai_readiness.confirmed_semantic_pct }}%</span></div>
                  <div class="manifest-bar-row"><span>{{ t("exportManifestProfiled") }}</span><div class="mtrack"><i :style="{ width: parsedManifest.ai_readiness.profile_coverage_pct + '%' }"></i></div><span class="mono">{{ Number(parsedManifest.ai_readiness.profile_coverage_pct).toFixed(1) }}%</span></div>
                  <div class="manifest-bar-row"><span>{{ t("exportManifestFkLinks") }}</span><div class="mtrack"><i :style="{ width: parsedManifest.ai_readiness.foreign_key_table_pct + '%' }"></i></div><span class="mono">{{ parsedManifest.ai_readiness.foreign_key_table_pct }}%</span></div>
                </div>
                <div v-if="parsedManifest.domains?.length" class="manifest-domains">
                  <div class="section-note">{{ t("exportDomainSlices") }}</div>
                  <div class="manifest-domain-chips">
                    <span v-for="d in parsedManifest.domains" :key="d.domain" class="semantic-table-chip" :title="d.ddl_path">
                      <span class="mono">{{ d.domain }}</span>
                      <span class="section-note">{{ d.table_count }}t · ~{{ d.estimated_ddl_tokens }} tok</span>
                    </span>
                  </div>
                </div>
                <div v-if="parsedManifest.ai_readiness.gaps?.length" class="manifest-gaps">
                  <div v-for="(gap, gi) in parsedManifest.ai_readiness.gaps" :key="gi" class="manifest-gap-item">
                    {{ gap }}
                  </div>
                </div>
              </div>
              <div v-else-if="parsedJoins" class="joins-preview">
                <div v-for="(edge, idx) in parsedJoins.edges.slice(0, 20)" :key="idx" class="join-edge-row">
                  <span class="mono">{{ edge.from_table }}.{{ edge.from_column }} → {{ edge.to_table }}.{{ edge.to_column }}</span>
                  <span class="section-note">{{ edge.confidence }}</span>
                </div>
              </div>
              <div v-else-if="parsedCsvRows.length > 1" class="csv-preview-wrap">
                <table class="csv-preview-table">
                  <thead>
                    <tr><th v-for="(h, i) in parsedCsvRows[0]" :key="i">{{ h }}</th></tr>
                  </thead>
                  <tbody>
                    <tr v-for="(row, r) in parsedCsvRows.slice(1)" :key="r">
                      <td v-for="(cell, c) in row" :key="c">{{ cell }}</td>
                    </tr>
                  </tbody>
                </table>
              </div>
            </div>
            <VimViewer
              v-else
              :text="current?.preview"
              :filename="current?.relative"
              :placeholder="t('exportEmpty')"
              max-height="430px"
              class="export-well-body"
            />
          </div>
        </div>
        </template>

        <template v-else>
          <div class="studio-shell">
            <div class="export-studio-callout">
              <span class="section-note">{{ t("exportOpenAiStudioHint") }}</span>
            </div>
            <div class="studio-section">
              <div class="studio-section-head">
                <div>
                  <div class="export-prefix-title">{{ t("studioTitle") }}</div>
                  <div class="section-note">{{ t("studioDesc") }}</div>
                </div>
                <span class="export-footprint-pill mono tabular">
                  {{ t("studioSelectedCount", studioSelected.length, studioTables.length) }}
                </span>
              </div>
              <div class="studio-picker-toolbar">
                <input
                  v-model="studioQuery"
                  class="input studio-search"
                  type="search"
                  :placeholder="t('studioSearchTables')"
                  :aria-label="t('studioSearchTables')"
                />
                <button type="button" class="btn btn-sm" :disabled="!studioTables.length" @click="selectStudioPinned()">
                  <Icon name="sparkle" :size="12" />
                  <span>{{ t("studioSelectPinned") }}</span>
                </button>
                <button type="button" class="btn btn-sm" :disabled="!studioTables.length" @click="selectStudioTop10()">
                  {{ t("studioSelectTop10") }}
                </button>
                <button type="button" class="btn btn-sm" :disabled="!studioSelected.length" @click="clearStudioSelection()">
                  {{ t("studioClearSelection") }}
                </button>
              </div>
              <div v-if="studioFilteredTables.length" class="studio-table-grid">
                <button
                  v-for="tbl in studioFilteredTables"
                  :key="tbl.name"
                  type="button"
                  class="studio-table-chip"
                  :class="{ active: studioSelectedSet.has(tbl.name) }"
                  :aria-pressed="studioSelectedSet.has(tbl.name)"
                  @click="toggleStudioTable(tbl.name)"
                >
                  <span class="mono studio-table-name">{{ tbl.name }}</span>
                  <span class="studio-table-meta tabular">{{ tbl.column_count }}c · {{ studioCoverageOf(tbl).toFixed(0) }}%</span>
                </button>
              </div>
              <p v-else class="section-note">{{ t("studioNoTables") }}</p>
            </div>

            <div class="studio-config-row">
              <div class="studio-section studio-config-col">
                <div class="export-prefix-title">{{ t("studioPresetTitle") }}</div>
                <div class="studio-preset-grid" role="group" :aria-label="t('studioPresetTitle')">
                  <button
                    v-for="preset in STUDIO_PRESETS"
                    :key="preset.id"
                    type="button"
                    class="studio-preset-card"
                    :class="{ active: studioPreset === preset.id }"
                    :aria-pressed="studioPreset === preset.id"
                    @click="studioPreset = preset.id"
                  >
                    <span class="studio-preset-name">{{ t(preset.titleKey) }}</span>
                    <span class="studio-preset-hint">{{ t(preset.hintKey) }}</span>
                  </button>
                </div>
              </div>
              <div class="studio-section studio-config-col">
                <div class="export-prefix-title">{{ t("studioBlocksTitle") }}</div>
                <div class="studio-blocks-grid">
                  <GovSwitch v-model="studioBlocks.schema" :label="t('studioBlockSchema')" />
                  <GovSwitch v-model="studioBlocks.comments" :label="t('studioBlockComments')" />
                  <GovSwitch v-model="studioBlocks.safety" :label="t('studioBlockSafety')" />
                  <GovSwitch v-model="studioBlocks.dialect" :label="t('studioBlockDialect')" />
                </div>
              </div>
            </div>

            <div class="studio-action-bar">
              <button
                type="button"
                class="btn btn-sm btn-primary"
                :disabled="!studioSelected.length || studioBuilding"
                @click="buildStudioContext()"
              >
                <Icon name="sparkles" :size="12" />
                <span>{{ studioBuilding ? t("studioBuilding", studioBuildDone, studioBuildTotal) : t("studioBuildBtn") }}</span>
              </button>
              <span v-if="studioTokenStats" class="export-footprint-pill mono tabular">{{ studioTokenStats.label }}</span>
              <div class="studio-action-right">
                <button
                  type="button"
                  class="btn btn-sm btn-primary"
                  :disabled="!studioOutput"
                  @click="sendStudioToAiWorkspace()"
                >
                  <Icon name="sparkles" :size="12" />
                  <span>{{ state.lang === "zh" ? "发送到 AI 工作台" : "Send to AI Studio" }}</span>
                </button>
                <button
                  type="button"
                  class="btn btn-sm"
                  :disabled="!studioOutput"
                  @click="copyStudioPrompt()"
                >
                  <Icon name="copy" :size="12" />
                  <span>{{ t("studioCopyPrompt") }}</span>
                </button>
                <button
                  type="button"
                  class="btn btn-sm"
                  :disabled="!studioOutput"
                  @click="downloadStudioMd()"
                >
                  <Icon name="download" :size="12" />
                  <span>{{ t("studioDownloadMd") }}</span>
                </button>
              </div>
            </div>

            <div class="code-well studio-preview-well">
              <div class="code-well-head">
                <span class="mono export-well-title">{{ studioFilename() }}</span>
              </div>
              <VimViewer
                :text="studioOutput"
                :filename="studioFilename()"
                :placeholder="t('studioEmptyPreview')"
                max-height="360px"
                class="export-well-body"
              />
            </div>
          </div>
        </template>

        <ErrorBanner v-if="error" :summary="error" />
      </div>

      <div v-if="sheetMode === 'bundle'" class="modal-foot export-foot">
        <span class="mono section-note">{{ outputDirectory() }}</span>
        <div class="export-foot-actions">
          <button class="btn" :disabled="busy" @click="refresh()">{{ t("exportRefresh") }}</button>
          <button class="btn btn-primary" :disabled="busy || noneSelected" @click="requestExportAll()">
            {{ t("exportAll") }}
          </button>
        </div>
      </div>
    </div>

    <div v-if="pendingOverwrite" class="backdrop setting-confirm-backdrop" @click.self="overwriteModal.closeFromOverlay()">
      <div
        ref="confirmEl"
        class="modal-sheet setting-confirm-sheet"
        role="alertdialog"
        aria-modal="true"
        aria-describedby="export-overwrite-body"
        :aria-label="t('exportOverwriteTitle')"
      >
        <div class="modal-head">
          <div class="modal-title">{{ t("exportOverwriteTitle") }}</div>
          <button class="btn btn-sm modal-close" :aria-label="t('cancel')" @click="overwriteModal.close()">
            <Icon name="close" :size="15" />
          </button>
        </div>
        <div class="modal-body">
          <p id="export-overwrite-body">{{ t("exportOverwriteBody", pendingOverwrite.count) }}</p>
        </div>
        <div class="modal-foot">
          <button class="btn" :disabled="busy" @click="overwriteModal.close()">{{ t("cancel") }}</button>
          <button class="btn btn-primary" :disabled="busy" @click="confirmOverwrite()">
            {{ t("exportOverwriteConfirm") }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.export-mode-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
  margin-bottom: 12px;
}

.export-mode-bar .export-mode-tabs {
  margin-bottom: 0;
}

.export-ai-jump {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  white-space: nowrap;
}

.export-quick-section {
  margin-bottom: 12px;
}

.export-quick-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 10px;
}

.export-quick-card {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px;
  border: 1px solid var(--dc-line);
  border-radius: var(--dc-r-lg, var(--dc-r-md));
  background: var(--dc-surface);
}

.export-quick-head {
  display: flex;
  align-items: flex-start;
  gap: 10px;
}

.export-quick-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 30px;
  height: 30px;
  flex-shrink: 0;
  border-radius: var(--dc-r-md);
  background: var(--dc-inset);
  color: var(--dc-text-2);
  border: 1px solid var(--dc-line-subtle);
}

.export-quick-icon.is-accent {
  color: var(--dc-accent);
  border-color: var(--dc-accent-line, var(--dc-line));
}

.export-quick-copy {
  min-width: 0;
}

.export-quick-title {
  font-size: var(--dc-fs-13);
  font-weight: var(--dc-fw-semibold);
  color: var(--dc-text);
  line-height: 1.3;
}

.export-quick-hint {
  margin: 3px 0 0;
  line-height: 1.4;
}

.export-quick-levels {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}

.export-quick-actions {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  margin-top: auto;
}

.export-quick-result {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: var(--dc-fs-11);
  color: var(--dc-text-2);
  line-height: 1.4;
}

.export-disclosure {
  border: 1px solid var(--dc-line);
  border-radius: var(--dc-r-md);
  background: var(--dc-surface);
  margin-bottom: 10px;
  overflow: hidden;
}

.export-disclosure-row {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
  margin-bottom: 12px;
}

.export-disclosure-half {
  margin-bottom: 0;
}

.export-disclosure-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  width: 100%;
  padding: 10px 14px;
  border: 0;
  background: var(--dc-inset);
  color: var(--dc-text);
  font-size: var(--dc-fs-12);
  font-weight: var(--dc-fw-medium);
  text-align: left;
  cursor: pointer;
}

.export-disclosure-head:hover {
  background: var(--dc-hover);
}

.export-disclosure-title {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.export-disclosure-body {
  padding: 12px 14px;
  border-top: 1px solid var(--dc-line-subtle);
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.export-disclosure-body.export-prefix-panel {
  margin-bottom: 0;
  border: 0;
  border-top: 1px solid var(--dc-line-subtle);
  border-radius: 0;
  background: var(--dc-surface);
}

.export-disclosure-body .export-profile-bar,
.export-disclosure-body .export-preset-panel {
  margin-bottom: 0;
}

.export-studio-callout {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
  padding: 10px 14px;
  border: 1px solid var(--dc-line);
  border-radius: var(--dc-r-md);
  background: var(--dc-inset);
}

@media (max-width: 960px) {
  .export-quick-grid,
  .export-disclosure-row {
    grid-template-columns: 1fr;
  }
}

.export-sheet-scope > .modal-sheet {
  max-height: 86vh;
  display: flex;
  flex-direction: column;
}

.export-sheet-scope > .modal-sheet > .modal-body {
  overflow-y: auto;
  flex: 1 1 auto;
  min-height: 0;
}

.export-sheet-scope > .modal-sheet > .modal-foot {
  flex-shrink: 0;
  border-top: 1px solid var(--dc-line);
  background: var(--dc-raised);
}
</style>
