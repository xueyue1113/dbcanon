import { computed, reactive, ref } from "vue";
import * as api from "../api";
import {
  aiConfigGet,
  catalogFields,
  catalogOverview,
  demoWorkspaceInit,
  exportInventory,
  tableDetail,
  type AiConfigView,
  type CatalogColumn,
  type CatalogOverview,
  type ExportInventory,
  type TableDetail,
} from "./api";
import { registrySummary } from "../data/registry";
import type { ScanProgressView } from "../api";
import type { ConnectionRecord } from "../ipc";
import { invoke } from "../tauri";
import type { AutoUpdateInterval } from "../lib/update";
import { htmlLang, translate, type Lang } from "./i18n";

export type Surface = "overview" | "table" | "query" | "issues" | "semantic" | "patrol" | "lineage" | "ai";

export const aiConfig = ref<AiConfigView | null>(null);
export const lineageEnabled = computed(() => aiConfig.value?.lineage_enabled === true);
export const lineageFocusTable = ref("");
export const workspaceSyncTick = ref(0);
export const workspaceSyncNotice = ref<{ text: string; areas: string[] } | null>(null);
export const pendingLineageSql = ref<{ title: string; sql: string } | null>(null);

export function sendSqlToLineage(payload: { title?: string; sql: string }): void {
  const sql = payload.sql.trim();
  if (!sql) return;
  pendingLineageSql.value = { title: (payload.title || "query.sql").trim() || "query.sql", sql };
  go("lineage");
}

export function consumePendingLineageSql(): { title: string; sql: string } | null {
  const current = pendingLineageSql.value;
  pendingLineageSql.value = null;
  return current;
}

let workspaceSyncTimer: ReturnType<typeof setTimeout> | null = null;

export function notifyWorkspaceSynced(areas: string[]): void {
  workspaceSyncTick.value += 1;
  const label = state.lang === "zh" ? "已同步外部变更" : "Synced external changes";
  workspaceSyncNotice.value = { text: label, areas: areas.slice() };
  if (workspaceSyncTimer) clearTimeout(workspaceSyncTimer);
  workspaceSyncTimer = setTimeout(() => {
    workspaceSyncNotice.value = null;
    workspaceSyncTimer = null;
  }, 4000);
}

export function openLineageForTable(tableName: string): void {
  const focus = tableName.trim();
  go("lineage", "", focus);
}

export async function loadAiConfig(): Promise<void> {
  try {
    aiConfig.value = await aiConfigGet();
  } catch {
    aiConfig.value = null;
  }
}
export type ThemeChoice = "light" | "dark" | "system";

export interface ShellState {
  surface: Surface;
  table: string;
  lang: Lang;
  theme: ThemeChoice;
  systemDark: boolean;
  density: "comfort" | "compact";
  railOpen: boolean;
  railCollapsed: boolean;
  settingsOpen: boolean;
  settingsSection: string;
  exportOpen: boolean;
  connOpen: boolean;
  piiTriageOpen: boolean;
  connEditId: string;
  cmdkOpen: boolean;
  shortcutsOpen: boolean;
  busy: string;
  toast: string;
  toastState: ToastState | null;
  error: string;
  aiRequestsVersion: number;
}

const STORAGE = "dbcanon.v3.preferences";

function readPreferences(): Partial<ShellState> {
  try {
    const raw = localStorage.getItem(STORAGE);
    return raw ? (JSON.parse(raw) as Partial<ShellState>) : {};
  } catch {
    return {};
  }
}

const saved = readPreferences();

export type AutoScanInterval = "5m" | "15m" | "30m" | "1h" | "6h" | "1d";

export const AUTO_SCAN_INTERVALS: {
  value: AutoScanInterval;
  labelKey: string;
  ms: number;
}[] = [
  { value: "5m", labelKey: "scanInterval5m", ms: 5 * 60 * 1000 },
  { value: "15m", labelKey: "scanInterval15m", ms: 15 * 60 * 1000 },
  { value: "30m", labelKey: "scanInterval30m", ms: 30 * 60 * 1000 },
  { value: "1h", labelKey: "scanInterval1h", ms: 60 * 60 * 1000 },
  { value: "6h", labelKey: "scanInterval6h", ms: 6 * 60 * 60 * 1000 },
  { value: "1d", labelKey: "scanInterval1d", ms: 24 * 60 * 60 * 1000 },
];

export function autoScanIntervalMs(value: AutoScanInterval): number {
  return AUTO_SCAN_INTERVALS.find((item) => item.value === value)?.ms ?? AUTO_SCAN_INTERVALS[3].ms;
}

export type AccentPreset = "emerald" | "sapphire" | "graphite" | "amber";

export const ACCENT_PRESETS: AccentPreset[] = ["emerald", "sapphire", "graphite", "amber"];

export interface Prefs {
  editorSize: number;
  defaultLimit: number;
  defaultTimeout: number;
  validate: boolean;
  navGroup: "prefix" | "kind" | "schema";
  showTemp: boolean;
  nullBars: boolean;
  confidence: boolean;
  autoUpdateCheck: boolean;
  autoUpdateInterval: AutoUpdateInterval;
  autoScan: boolean;
  autoScanInterval: AutoScanInterval;
  railWidth: number;
  triageLeft: number;
  drawerWidth: number;
  semanticLeft: number;
  dismissedUpdate: string;
  startSurface: Surface;
  accent: AccentPreset;
  accentColor: string;
}

export const scanProgress = ref<ScanProgressView | null>(null);

export const prefs = reactive<Prefs>({
  editorSize: 12.5,
  defaultLimit: 200,
  defaultTimeout: 30,
  validate: true,
  navGroup: "prefix",
  showTemp: false,
  nullBars: true,
  confidence: true,
  autoUpdateCheck: true,
  autoUpdateInterval: "1d",
  autoScan: false,
  autoScanInterval: "1h",
  railWidth: 236,
  triageLeft: 520,
  drawerWidth: 540,
  semanticLeft: 440,
  dismissedUpdate: "",
  startSurface: "overview",
  accent: "emerald",
  accentColor: "",
  ...(saved as { prefs?: Partial<Prefs> }).prefs,
});

if (!ACCENT_PRESETS.includes(prefs.accent)) prefs.accent = "emerald";

if (!["30m", "1h", "1d"].includes(prefs.autoUpdateInterval)) prefs.autoUpdateInterval = "1d";
if (typeof prefs.autoUpdateCheck !== "boolean") prefs.autoUpdateCheck = true;
if (!AUTO_SCAN_INTERVALS.some((item) => item.value === prefs.autoScanInterval)) prefs.autoScanInterval = "1h";
if (typeof prefs.autoScan !== "boolean") prefs.autoScan = false;
if (typeof prefs.railWidth !== "number" || Number.isNaN(prefs.railWidth)) prefs.railWidth = 236;
prefs.railWidth = Math.min(420, Math.max(180, prefs.railWidth));
if (typeof prefs.triageLeft !== "number" || Number.isNaN(prefs.triageLeft)) prefs.triageLeft = 520;
prefs.triageLeft = Math.min(900, Math.max(260, prefs.triageLeft));
if (typeof prefs.drawerWidth !== "number" || Number.isNaN(prefs.drawerWidth)) prefs.drawerWidth = 540;
prefs.drawerWidth = Math.min(900, Math.max(360, prefs.drawerWidth));
if (typeof prefs.semanticLeft !== "number" || Number.isNaN(prefs.semanticLeft)) prefs.semanticLeft = 440;
prefs.semanticLeft = Math.min(760, Math.max(320, prefs.semanticLeft));

export interface ScanStatusState {
  lastScanAt: string;
  lastScanOk: boolean;
  lastScanError: string;
  lastScanTrigger: "manual" | "auto" | "";
  nextAutoScanAt: string;
}

const SCAN_STATUS_KEY = "dbcanon.v3.scanStatus";

function readScanStatus(): Partial<ScanStatusState> {
  try {
    const raw = localStorage.getItem(SCAN_STATUS_KEY);
    return raw ? (JSON.parse(raw) as Partial<ScanStatusState>) : {};
  } catch {
    return {};
  }
}

export const scanStatus = reactive<ScanStatusState>({
  lastScanAt: "",
  lastScanOk: true,
  lastScanError: "",
  lastScanTrigger: "",
  nextAutoScanAt: "",
  ...readScanStatus(),
});

export function saveScanStatus(patch: Partial<ScanStatusState>): void {
  Object.assign(scanStatus, patch);
  try {
    localStorage.setItem(SCAN_STATUS_KEY, JSON.stringify(scanStatus));
  } catch {
    undefined;
  }
}

export function savePrefs(patch: Partial<Prefs>): void {
  Object.assign(prefs, patch);
  persistPreferences();
  applyPrefs();
}

function normalizeHexColor(value: string): string {
  const trimmed = value.trim();
  return /^#[0-9a-fA-F]{6}$/.test(trimmed) ? trimmed.toLowerCase() : "";
}

export function applyPrefs(): void {
  const root = document.documentElement;
  const style = root.style;
  style.setProperty("--editor-font-size", `${prefs.editorSize}px`);
  style.setProperty("--rail-w", `${prefs.railWidth}px`);
  root.dataset.accent = ACCENT_PRESETS.includes(prefs.accent) ? prefs.accent : "emerald";
  const hex = normalizeHexColor(prefs.accentColor || "");
  if (hex) {
    const r = parseInt(hex.slice(1, 3), 16);
    const g = parseInt(hex.slice(3, 5), 16);
    const b = parseInt(hex.slice(5, 7), 16);
    const luminance = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
    const fg = luminance > 0.62 ? "#0f1115" : "#ffffff";
    const hr = Math.max(0, Math.min(255, Math.round(luminance > 0.5 ? r * 0.88 : r + (255 - r) * 0.14)));
    const hg = Math.max(0, Math.min(255, Math.round(luminance > 0.5 ? g * 0.88 : g + (255 - g) * 0.14)));
    const hb = Math.max(0, Math.min(255, Math.round(luminance > 0.5 ? b * 0.88 : b + (255 - b) * 0.14)));
    style.setProperty("--dc-accent", hex);
    style.setProperty("--dc-accent-hover", `rgb(${hr}, ${hg}, ${hb})`);
    style.setProperty("--dc-accent-ink", hex);
    style.setProperty("--dc-accent-fg", fg);
    style.setProperty("--dc-accent-soft", `rgba(${r}, ${g}, ${b}, 0.08)`);
    style.setProperty("--dc-accent-soft-2", `rgba(${r}, ${g}, ${b}, 0.14)`);
    style.setProperty("--dc-accent-line", `rgba(${r}, ${g}, ${b}, 0.28)`);
    style.setProperty("--dc-accent-wash", `rgba(${r}, ${g}, ${b}, 0.12)`);
    style.setProperty("--teal", hex);
    style.setProperty("--teal-wash", `rgba(${r}, ${g}, ${b}, 0.12)`);
    style.setProperty("--teal-line", `rgba(${r}, ${g}, ${b}, 0.3)`);
    document.documentElement.dataset.customAccent = "true";
  } else {
    for (const key of [
      "--dc-accent",
      "--dc-accent-hover",
      "--dc-accent-ink",
      "--dc-accent-fg",
      "--dc-accent-soft",
      "--dc-accent-soft-2",
      "--dc-accent-line",
      "--dc-accent-wash",
      "--teal",
      "--teal-wash",
      "--teal-line",
    ]) {
      style.removeProperty(key);
    }
    delete document.documentElement.dataset.customAccent;
  }
}

export const state = reactive<ShellState>({
  surface: "overview",
  table: "",
  lang: saved.lang ?? "zh",
  theme: saved.theme ?? "light",
  systemDark: Boolean(window.matchMedia?.("(prefers-color-scheme: dark)").matches),
  density: saved.density ?? "comfort",
  railOpen: false,
  railCollapsed: typeof localStorage !== "undefined" && localStorage.getItem("dbcanon.v3.railCollapsed") === "1",
  settingsOpen: false,
  settingsSection: "",
  exportOpen: false,
  connOpen: false,
  piiTriageOpen: false,
  connEditId: "",
  cmdkOpen: false,
  shortcutsOpen: false,
  busy: "",
  toast: "",
  toastState: null,
  error: "",
  aiRequestsVersion: 0,
});

export function persistPreferences(): void {
  localStorage.setItem(
    STORAGE,
    JSON.stringify({ lang: state.lang, theme: state.theme, density: state.density, prefs }),
  );
}

export const resolvedTheme = computed<"light" | "dark">(() =>
  state.theme === "system" ? (state.systemDark ? "dark" : "light") : state.theme,
);

export function t(key: string, ...args: unknown[]): string {
  return translate(state.lang, key, ...args);
}

export function setLang(lang: Lang): void {
  state.lang = lang;
  persistPreferences();
}

export function setTheme(theme: ThemeChoice): void {
  state.theme = theme;
  persistPreferences();
  applyDocumentAttrs();
}

export function applyDocumentAttrs(): void {
  const root = document.documentElement;
  root.dataset.theme = resolvedTheme.value;
  root.dataset.density = state.density === "compact" ? "compact" : "comfortable";
  root.lang = htmlLang(state.lang);
  applyPrefs();
}

export type ToastTone = "info" | "success" | "warn" | "error";

export interface ToastAction {
  label: string;
  onClick: () => void;
}

export interface ToastState {
  message: string;
  tone: ToastTone;
  action?: ToastAction;
}

export interface ShowToastOptions {
  tone?: ToastTone;
  action?: ToastAction;
  duration?: number;
}

export const TOAST_DURATION_MS = 2600;
export const TOAST_ACTION_DURATION_MS = 8000;

export function toastDuration(options: ShowToastOptions = {}): number {
  if (typeof options.duration === "number") return options.duration;
  return options.action ? TOAST_ACTION_DURATION_MS : TOAST_DURATION_MS;
}

let toastTimer: number | undefined;
let toastRemaining = 0;
let toastStartedAt = 0;
let toastPaused = false;

function stopToastTimer(): void {
  if (toastTimer !== undefined) window.clearTimeout(toastTimer);
  toastTimer = undefined;
}

function startToastTimer(): void {
  stopToastTimer();
  toastStartedAt = Date.now();
  toastTimer = window.setTimeout(() => {
    toastTimer = undefined;
    clearToast();
  }, toastRemaining);
}

export function clearToast(): void {
  stopToastTimer();
  toastPaused = false;
  toastRemaining = 0;
  state.toast = "";
  state.toastState = null;
}

export function showToast(message: string, options: ShowToastOptions = {}): void {
  stopToastTimer();
  toastPaused = false;
  toastRemaining = toastDuration(options);
  state.toast = message;
  state.toastState = { message, tone: options.tone ?? "info", action: options.action };
  startToastTimer();
}

export function toast(message: string): void {
  showToast(message);
}

export function pauseToast(): void {
  if (toastTimer === undefined || toastPaused) return;
  stopToastTimer();
  toastPaused = true;
  toastRemaining = Math.max(0, toastRemaining - (Date.now() - toastStartedAt));
}

export function resumeToast(): void {
  if (!toastPaused) return;
  toastPaused = false;
  startToastTimer();
}

export function runToastAction(): boolean {
  const action = state.toastState?.action;
  if (!action) return false;
  clearToast();
  action.onClick();
  return true;
}

export interface NavHistoryEntry {
  surface: Surface;
  table?: string;
  lineageFocus?: string;
}

const MAX_NAV_HISTORY = 30;
const historyStack = ref<NavHistoryEntry[]>([{ surface: "overview" }]);
const historyIndex = ref(0);

export const canGoBack = computed(() => historyIndex.value > 0);
export const canGoForward = computed(() => historyIndex.value < historyStack.value.length - 1);

function applyHistoryEntry(entry: NavHistoryEntry): void {
  state.surface = entry.surface;
  state.table = entry.table ?? "";
  lineageFocusTable.value = entry.lineageFocus ?? "";
}

export function go(surface: Surface, table = "", lineageFocus?: string): void {
  const nextFocus = surface === "lineage" ? (lineageFocus ?? lineageFocusTable.value) : "";
  if (
    state.surface === surface &&
    state.table === table &&
    (surface !== "lineage" || lineageFocusTable.value === nextFocus)
  ) {
    return;
  }
  const next = historyStack.value.slice(0, historyIndex.value + 1);
  const entry: NavHistoryEntry = { surface };
  if (table) entry.table = table;
  if (surface === "lineage" && nextFocus) entry.lineageFocus = nextFocus;
  next.push(entry);
  if (next.length > MAX_NAV_HISTORY) {
    next.splice(0, next.length - MAX_NAV_HISTORY);
  }
  historyStack.value = next;
  historyIndex.value = next.length - 1;
  applyHistoryEntry(entry);
  state.railOpen = false;
}

export function goBack(): void {
  if (!canGoBack.value) return;
  historyIndex.value -= 1;
  applyHistoryEntry(historyStack.value[historyIndex.value]);
}

export function goForward(): void {
  if (!canGoForward.value) return;
  historyIndex.value += 1;
  applyHistoryEntry(historyStack.value[historyIndex.value]);
}

export const connections = ref<ConnectionRecord[]>([]);

export interface ConnectionMetaState {
  connection_id: string;
  color: string;
  group: string;
  schemas: string[];
  excluded_tables: string[];
}

export const connectionMeta = ref<Record<string, ConnectionMetaState>>({});

export async function loadConnectionMeta(): Promise<void> {
  try {
    const rows = await invoke<ConnectionMetaState[]>("connection_meta_list");
    const map: Record<string, ConnectionMetaState> = {};
    for (const row of rows) map[row.connection_id] = row;
    connectionMeta.value = map;
  } catch {
    connectionMeta.value = {};
  }
}
export const activeConnectionId = ref<string>(
  localStorage.getItem("dbcanon.v3.connection") ?? "",
);
export const connectionCatalog = ref<Awaited<ReturnType<typeof api.connectionCatalog>>>([]);

export const activeConnection = computed(
  () => connections.value.find((item) => item.id === activeConnectionId.value) ?? null,
);

export const projectRoot = computed(() => activeConnection.value?.project_root ?? "");

export const projectStatus = ref<api.ProjectStatusView | null>(null);
export const gateReport = ref<api.GateReportView | null>(null);
export const ledger = ref<api.LedgerPointView[]>([]);

export async function loadLedger(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    ledger.value = [];
    return;
  }
  try {
    const rows = await api.patrolLedger(root);
    ledger.value = Array.isArray(rows) ? rows : [];
  } catch {
    ledger.value = [];
  }
}

export async function loadGateStatus(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    gateReport.value = null;
    return;
  }
  try {
    gateReport.value = await api.gateStatus(root);
  } catch {
    gateReport.value = null;
  }
}

export async function loadProjectStatus(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    projectStatus.value = null;
    gateReport.value = null;
    return;
  }
  try {
    projectStatus.value = await api.projectStatus(root);
  } catch {
    projectStatus.value = null;
  }
  void loadGateStatus();
}

export const overview = ref<CatalogOverview | null>(null);
export const overviewLoading = ref(false);
export const overviewError = ref("");

export const detail = ref<TableDetail | null>(null);
export const detailLoading = ref(false);
export const detailError = ref("");

export const inventory = ref<ExportInventory | null>(null);

export interface Workload {
  decide: number;
  prefill: number;
  none: number;
  prefillFields: number;
}

export const workload = ref<Workload | null>(null);

export async function refreshConnections(): Promise<void> {
  try {
    connections.value = await invoke<ConnectionRecord[]>("connection_list");
    void loadConnectionMeta();
    if (!connections.value.some((item) => item.id === activeConnectionId.value)) {
      activeConnectionId.value = connections.value[0]?.id ?? "";
    }
  } catch (reason) {
    const message = describe(reason);
    state.error = message;
    showToast(message, { tone: "error" });
  }
  const root = projectRoot.value;
  if (root) void ensureRegistry(root).catch(() => undefined);
  void loadProjectStatus();
}

let loadedRegistryRoot = "";
let pendingRegistryRoot = "";
let pendingRegistry: Promise<void> | null = null;

export function ensureRegistry(root: string): Promise<void> {
  if (!root) return Promise.resolve();
  if (loadedRegistryRoot === root) return Promise.resolve();
  if (pendingRegistry && pendingRegistryRoot === root) return pendingRegistry;
  const load = api.loadRegistry(root).then(() => {
    loadedRegistryRoot = root;
  });
  pendingRegistryRoot = root;
  pendingRegistry = load
    .catch((reason) => {
      throw reason;
    })
    .finally(() => {
      if (pendingRegistry === load) {
        pendingRegistry = null;
        pendingRegistryRoot = "";
      }
    });
  return pendingRegistry;
}

export interface ScanTableDiffEntry {
  name: string;
  colDelta: number;
  commentedDelta: number;
}

export interface ScanDiffSummary {
  addedTables: string[];
  removedTables: string[];
  changedTables: ScanTableDiffEntry[];
  timestamp: number;
  hadBaseline: boolean;
}

export const lastScanDiff = ref<ScanDiffSummary | null>(null);

export function dismissScanDiff(): void {
  lastScanDiff.value = null;
}

interface TableBaselineEntry {
  columns: number;
  commented: number;
}

function snapshotOverviewBaseline(data: CatalogOverview | null): Map<string, TableBaselineEntry> | null {
  if (!data || !data.ready || !Array.isArray(data.tables)) return null;
  const map = new Map<string, TableBaselineEntry>();
  for (const table of data.tables) {
    map.set(table.name, {
      columns: table.column_count,
      commented: Math.max(0, table.column_count - table.missing_count),
    });
  }
  return map;
}

function computeScanDiff(
  before: Map<string, TableBaselineEntry> | null,
  after: CatalogOverview | null,
  hadBaseline: boolean,
): ScanDiffSummary {
  if (!hadBaseline || !before || !after || !after.ready || !Array.isArray(after.tables)) {
    return {
      addedTables: [],
      removedTables: [],
      changedTables: [],
      timestamp: Date.now(),
      hadBaseline: false,
    };
  }
  const addedTables: string[] = [];
  const removedTables: string[] = [];
  const changedTables: ScanTableDiffEntry[] = [];
  const seen = new Set<string>();
  for (const table of after.tables) {
    seen.add(table.name);
    const prev = before.get(table.name);
    const nextCommented = Math.max(0, table.column_count - table.missing_count);
    if (!prev) {
      addedTables.push(table.name);
      continue;
    }
    const colDelta = table.column_count - prev.columns;
    const commentedDelta = nextCommented - prev.commented;
    if (colDelta !== 0 || commentedDelta !== 0) {
      changedTables.push({ name: table.name, colDelta, commentedDelta });
    }
  }
  for (const name of before.keys()) {
    if (!seen.has(name)) removedTables.push(name);
  }
  addedTables.sort((a, b) => a.localeCompare(b));
  removedTables.sort((a, b) => a.localeCompare(b));
  changedTables.sort((a, b) => {
    const da = Math.abs(a.colDelta) + Math.abs(a.commentedDelta);
    const db = Math.abs(b.colDelta) + Math.abs(b.commentedDelta);
    return db - da || a.name.localeCompare(b.name);
  });
  return {
    addedTables,
    removedTables,
    changedTables,
    timestamp: Date.now(),
    hadBaseline: true,
  };
}

export function selectConnection(id: string): void {
  activeConnectionId.value = id;
  try { localStorage.setItem("dbcanon.v3.connection", id); } catch { undefined; }
  overview.value = null;
  detail.value = null;
  inventory.value = null;
  workload.value = null;
  lastScanDiff.value = null;
  state.piiTriageOpen = false;
  if (state.surface === "table") {
    state.surface = "overview";
    state.table = "";
  }
  historyStack.value = [{ surface: state.surface }];
  historyIndex.value = 0;
  const root = projectRoot.value;
  if (root) void ensureRegistry(root).catch(() => undefined);
  void loadProjectStatus();
  void loadOverview();
}

export async function loadOverview(): Promise<void> {
  const root = projectRoot.value;
  if (!root) {
    overview.value = null;
    return;
  }
  void loadLedger();
  overviewLoading.value = true;
  overviewError.value = "";
  try {
    overview.value = await catalogOverview(root);
    if (!overview.value.ready && overview.value.message) {
      overviewError.value = overview.value.message;
    }
    await ensureRegistry(root);
    const registry = await registrySummary(root);
    const facets = registry.group_facets;
    if (facets) {
      workload.value = {
        decide: facets.conflict_groups,
        prefill: facets.prefill_groups,
        none: facets.none_groups,
        prefillFields: facets.prefill_fields,
      };
    }
  } catch (reason) {
    overviewError.value = describe(reason);
    overview.value = null;
  } finally {
    overviewLoading.value = false;
  }
}

export function openTable(name: string): void {
  rememberTable(name);
  go("table", name);
}

export async function loadTable(name: string, includeIgnored = false): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  detailLoading.value = true;
  detailError.value = "";
  detail.value = null;
  try {
    detail.value = await tableDetail(root, name, includeIgnored);
  } catch (reason) {
    detailError.value = describe(reason);
  } finally {
    detailLoading.value = false;
  }
}

export async function loadInventory(): Promise<void> {
  const root = projectRoot.value;
  if (!root) return;
  try {
    inventory.value = await exportInventory(root);
  } catch (reason) {
    const message = describe(reason);
    state.error = message;
    showToast(message, { tone: "error" });
  }
}

export async function runScan(trigger: "manual" | "auto" = "manual"): Promise<boolean> {
  const connection = activeConnection.value;
  if (!connection || state.busy) return false;
  const baseline = snapshotOverviewBaseline(overview.value);
  const hadBaseline = baseline !== null;
  state.busy = "scan";
  scanProgress.value = { phase: "connect", current: 0, total: 1, percent: 1, detail: null };
  let polling = true;
  const poll = async (): Promise<void> => {
    try {
      const next = await api.scanProgress();
      if (polling && next) scanProgress.value = next;
    } catch {
      return;
    }
  };
  const timer = window.setInterval(() => {
    void poll();
  }, 120);
  try {
    const form = {
      project_root: connection.project_root,
      driver: connection.type_key,
      sqlite_path: connection.sqlite_path ?? "",
      host: connection.host ?? "",
      port: connection.port ?? "",
      database: connection.database ?? "",
      username: connection.username ?? "",
      sql_directory: connection.sql_directory ?? "",
      with_profile: false,
    };
    await api.scan(form, connection.id);
    await api.loadRegistry(connection.project_root);
    loadedRegistryRoot = connection.project_root;
    await loadProjectStatus();
    await loadOverview();
    if (activeConnectionId.value === connection.id) {
      lastScanDiff.value = hadBaseline ? computeScanDiff(baseline, overview.value, true) : null;
    }
    if (state.surface === "table" && state.table) await loadTable(state.table);
    saveScanStatus({
      lastScanAt: new Date().toISOString(),
      lastScanOk: true,
      lastScanError: "",
      lastScanTrigger: trigger,
    });
    if (trigger === "manual") showToast(t("queueFresh"), { tone: "success" });
    return true;
  } catch (reason) {
    const message = describe(reason);
    state.error = message;
    showToast(message, { tone: "error" });
    saveScanStatus({
      lastScanAt: new Date().toISOString(),
      lastScanOk: false,
      lastScanError: message,
      lastScanTrigger: trigger,
    });
    return false;
  } finally {
    polling = false;
    window.clearInterval(timer);
    scanProgress.value = null;
    state.busy = "";
  }
}

export async function runDemoWorkspace(): Promise<void> {
  if (state.busy) return;
  state.busy = "demo";
  try {
    const res = await demoWorkspaceInit();
    await refreshConnections();
    const targetId =
      connections.value.find((item) => item.id === res.connection_id)?.id ??
      connections.value.find((item) => item.project_root === res.project_root)?.id ??
      res.connection_id;
    selectConnection(targetId);
    await Promise.all([loadOverview(), loadProjectStatus()]);
    go("overview");
    showToast(
      state.lang === "en"
        ? `Built-in warehouse demo ready (${res.table_count} tables, ${res.metric_count} metrics)`
        : `内置数仓 Demo 已就绪（${res.table_count} 张表，${res.metric_count} 个指标）`,
      { tone: "success" },
    );
  } catch (reason) {
    const message = describe(reason);
    state.error = message;
    showToast(message, { tone: "error" });
  } finally {
    state.busy = "";
  }
}

export async function runDemo(): Promise<void> {
  if (state.busy) return;
  state.busy = "demo";
  try {
    const result = await api.bootstrapDemo(state.lang);
    await refreshConnections();
    const match = connections.value.find(
      (item) => item.project_root === result.project_root || item.name === "messy-demo",
    );
    if (match) selectConnection(match.id);
    else await loadOverview();
  } catch (reason) {
    const message = describe(reason);
    state.error = message;
    showToast(message, { tone: "error" });
  } finally {
    state.busy = "";
  }
}

export function describe(reason: unknown): string {
  if (typeof reason === "string") return reason;
  if (reason instanceof Error) return reason.message;
  if (reason && typeof reason === "object") {
    const message = (reason as { message?: unknown }).message;
    if (typeof message === "string" && message) return message;
  }
  return String(reason);
}

export function columnKey(row: CatalogColumn): string {
  return `${row.table}.${row.name}`;
}

export function fieldPage(input: Parameters<typeof catalogFields>[0]) {
  return catalogFields(input);
}

export const treeQuery = ref("");
export const treeGroupBy = ref<"prefix" | "kind" | "schema">(prefs.navGroup);
export const treeFilter = ref<"all" | "issues" | "missing">("all");
export const expandedGroups = reactive<Record<string, boolean>>({});

const RECENT_KEY = "dbcanon.v3.recent";

type TreeTable = NonNullable<CatalogOverview>["tables"][number];

export interface TableGroup {
  key: string;
  label: string;
  mono: boolean;
  items: TreeTable[];
}

function readRecent(): string[] {
  try {
    const raw = localStorage.getItem(RECENT_KEY);
    const parsed = raw ? (JSON.parse(raw) as unknown) : [];
    return Array.isArray(parsed) ? parsed.filter((item): item is string => typeof item === "string") : [];
  } catch {
    return [];
  }
}

export const recentTables = ref<string[]>(readRecent());

export function rememberTable(name: string): void {
  if (!name) return;
  const next = [name, ...recentTables.value.filter((item) => item !== name)].slice(0, 20);
  recentTables.value = next;
  try { localStorage.setItem(RECENT_KEY, JSON.stringify(next)); } catch { undefined; }
}

export const tableHaystack = computed(() => {
  const map = new Map<string, string>();
  for (const table of overview.value?.tables ?? []) {
    map.set(table.name, `${table.name} ${table.schema} ${table.comment ?? ""}`.toLowerCase());
  }
  return map;
});

export const filteredTables = computed(() => {
  const needle = treeQuery.value.trim().toLowerCase();
  const filter = treeFilter.value;
  const haystack = tableHaystack.value;
  const rows: TreeTable[] = [];
  for (const table of overview.value?.tables ?? []) {
    if (!prefs.showTemp && (table.kind === "temp" || table.kind === "bak")) continue;
    if (filter === "issues" && table.issue_count === 0) continue;
    if (filter === "missing" && table.missing_count === 0) continue;
    if (needle && !(haystack.get(table.name) ?? "").includes(needle)) continue;
    rows.push(table);
  }
  return rows;
});

export function groupTables(tables: TreeTable[]): TableGroup[] {
  if (treeGroupBy.value === "kind") {
    const buckets: { key: string; label: string; match: (kind: string) => boolean }[] = [
      { key: "kind:table", label: t("treeGroupTables"), match: (kind) => kind !== "view" && kind !== "temp" && kind !== "bak" },
      { key: "kind:view", label: t("treeGroupViews"), match: (kind) => kind === "view" },
      { key: "kind:temp", label: t("treeGroupTemp"), match: (kind) => kind === "temp" || kind === "bak" },
    ];
    return buckets
      .map((bucket) => ({
        key: bucket.key,
        label: bucket.label,
        mono: false,
        items: tables.filter((table) => bucket.match(table.kind)),
      }))
      .filter((group) => group.items.length > 0);
  }
  const map = new Map<string, TreeTable[]>();
  for (const table of tables) {
    const key = treeGroupBy.value === "schema" ? table.schema || "main" : table.prefix || "";
    const list = map.get(key);
    if (list) list.push(table);
    else map.set(key, [table]);
  }
  if (treeGroupBy.value === "schema") {
    return [...map.entries()]
      .sort(([left], [right]) => left.localeCompare(right))
      .map(([schema, items]) => ({ key: `schema:${schema}`, label: schema, mono: true, items }));
  }
  const groups = [...map.entries()]
    .filter(([prefix]) => prefix)
    .sort(([left], [right]) => left.localeCompare(right))
    .map(([prefix, items]) => ({ key: `prefix:${prefix}`, label: prefix, mono: true, items }));
  const unprefixed = map.get("") ?? [];
  if (unprefixed.length) {
    groups.push({ key: "prefix:none", label: t("treeUnprefixed"), mono: false, items: unprefixed });
  }
  return groups;
}

export const treeGroups = computed(() => groupTables(filteredTables.value));

export const recentRows = computed(() => {
  const byName = new Map<string, TreeTable>();
  for (const table of overview.value?.tables ?? []) byName.set(table.name, table);
  const rows: TreeTable[] = [];
  for (const name of recentTables.value) {
    const table = byName.get(name);
    if (table) rows.push(table);
  }
  return rows;
});

export function tableState(table: { issue_count: number; missing_count: number }): "issue" | "missing" | "complete" {
  if (table.issue_count > 0) return "issue";
  if (table.missing_count > 0) return "missing";
  return "complete";
}

export function toggleRailCollapsed(): void {
  state.railCollapsed = !state.railCollapsed;
  if (typeof localStorage !== "undefined") {
    try { localStorage.setItem("dbcanon.v3.railCollapsed", state.railCollapsed ? "1" : "0"); } catch { undefined; }
  }
}

export function bumpAiRequests(): void {
  state.aiRequestsVersion += 1;
}
