import { computed, reactive, ref, shallowRef } from "vue";
import * as api from "../api";
import { describeError } from "../api";
import { createQuerySession } from "./query-session";
import { createRegistryViewStore } from "../data/registry-view";
import { createAssetsStore } from "./assets";
import { buildInspector } from "../lib/evidence";
import { translate, type UiLang } from "../lib/i18n";
import { appVersion, displayVersion } from "../lib/update";
import {
  defaultSettings,
  parseSettings,
  resolvedTheme,
  serializeSettings,
  type WorkbenchSettings,
} from "../lib/settings";
import type {
  BusyTask,
  ExportResult,
  PublishResult,
  Registry,
  ScanChangesResult,
  ScanResult,
  Selection,
  SnapshotSummary,
  WorkbenchMode,
  WorkbenchTab,
} from "../types";
import type { ConnectionTestResult, ConnectionTypeDescriptor } from "../ipc";
import {
  ACTIVE_CONNECTION_KEY,
  CONNECTIONS_KEY,
  LEGACY_ACTIVE_CONNECTION_KEY,
  LEGACY_CONNECTIONS_KEY,
  defaultConnectionForm,
  defaultProfileName,
  fallbackConnectionCatalog,
  normalizeForm,
  recordToProfile,
  sanitizeProfileDraft,
  type ConnectionForm,
  type ConnectionProfile,
} from "../lib/connections";

const SETTINGS_KEY = "dbcanon.desktop.settings";
const LEGACY_SETTINGS_KEY = "gov.desktop.settings";
const CONNECTION_DRAFT_KEY = "dbcanon.desktop.connection";
const LEGACY_CONNECTION_DRAFT_KEY = "gov.desktop.connection";
const SEMANTIC_TABS: WorkbenchTab[] = ["triage", "overview", "concepts", "mappings", "metrics", "issues"];

function readStorage(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function readStorageWithFallback(primaryKey: string, legacyKey: string): string | null {
  return readStorage(primaryKey) ?? readStorage(legacyKey);
}

function writeStorage(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch {
    return;
  }
}

function removeStorage(key: string): void {
  try {
    localStorage.removeItem(key);
  } catch {
    return;
  }
}

function readConnection(): ConnectionForm {
  const raw = readStorageWithFallback(CONNECTION_DRAFT_KEY, LEGACY_CONNECTION_DRAFT_KEY);
  if (!raw) return { ...defaultConnectionForm };
  try {
    const value = JSON.parse(raw) as Partial<ConnectionForm>;
    return sanitizeProfileDraft({ ...defaultConnectionForm, ...value });
  } catch {
    return { ...defaultConnectionForm };
  }
}

function makeProfileId(): string {
  return `conn-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
}

function parseLegacyProfiles(): ConnectionProfile[] {
  const raw = readStorageWithFallback(CONNECTIONS_KEY, LEGACY_CONNECTIONS_KEY);
  if (!raw) return [];
  try {
    const parsed = JSON.parse(raw) as unknown;
    if (!Array.isArray(parsed)) return [];
    const profiles: ConnectionProfile[] = [];
    for (const value of parsed) {
      if (!value || typeof value !== "object") continue;
      const source = value as Record<string, unknown>;
      const form = normalizeForm(source.form ?? source);
      if (!form.project_root) continue;
      profiles.push({
        id: String(source.id ?? `conn-${profiles.length + 1}`),
        name: String(source.name ?? defaultProfileName(form)),
        form,
        hasPassword: false,
        lastStatus: "尚未读取",
        updatedAt: String(source.updatedAt ?? ""),
      });
    }
    return profiles;
  } catch {
    return [];
  }
}

function legacyImportPayload(): unknown[] {
  const raw = readStorageWithFallback(CONNECTIONS_KEY, LEGACY_CONNECTIONS_KEY);
  if (!raw) return [];
  try {
    const parsed = JSON.parse(raw) as unknown;
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter((value): value is Record<string, unknown> => Boolean(value) && typeof value === "object")
      .map((value) => {
        const form = (value.form ?? {}) as Record<string, unknown>;
        return {
          id: value.id,
          name: value.name,
          form: {
            driver: form.driver,
            project_root: form.project_root,
            sqlite_path: form.sqlite_path,
            host: form.host,
            port: typeof form.port === "number" ? form.port : null,
            database: form.database,
            username: form.username,
            sql_directory: form.sql_directory,
            credential_env: value.credentialEnv,
          },
        };
      });
  } catch {
    return [];
  }
}

export interface ConnectionSavePayload {
  id: string | null;
  name: string;
  form: ConnectionForm;
  password: string | null;
}

export interface ConnectionSaveOutcome {
  ok: boolean;
  id?: string;
  error?: string;
}

const CANON_TABS = ["dictionary", "ask", "publish", "fresh", "settings"];
const verifyNotice = ref("");

export function createWorkbenchStore() {
  const form = reactive<ConnectionForm>(readConnection());
  const registry = shallowRef<Registry | null>(null);
  const snapshot = ref<SnapshotSummary | null>(null);
  const availableDrivers = ref<string[]>([]);
  const notes = ref<string[]>([]);
  const exportResult = ref<ExportResult | null>(null);
  const publishResult = ref<PublishResult | null>(null);
  const changesResult = ref<ScanChangesResult | null>(null);
  const busy = ref<BusyTask>(null);
  const error = ref("");
  const projectStatus = ref<"ready" | "missing_registry" | "">("");
  const projectNotice = ref("");
  const canRecover = ref(false);
  const versionLabel = ref("");
  const selection = ref<Selection>(null);
  const activeTab = ref<WorkbenchTab>("assets");
  const conceptFilter = ref("");
  const mappingFilter = ref("");
  const metricFilter = ref("");
  const issueFilter = ref("");
  const connectionProfiles = ref<ConnectionProfile[]>([]);
  const connectionCatalog = ref<ConnectionTypeDescriptor[]>([]);
  const backendReady = ref(false);
  const activeConnectionId = ref<string | null>(
    readStorageWithFallback(ACTIVE_CONNECTION_KEY, LEGACY_ACTIVE_CONNECTION_KEY) || null,
  );
  const connectionEditId = ref<string | null>(null);
  const settings = ref<WorkbenchSettings>(parseSettings(readStorageWithFallback(SETTINGS_KEY, LEGACY_SETTINGS_KEY)));
  const systemDark = ref(false);
  const connectionDialogOpen = ref(false);
  const aiPanelOpen = ref(false);
  const confirmDraft = ref("");
  const confirmTarget = ref<{ table: string; column: string; conceptId: string | null } | null>(null);
  const querySession = createQuerySession();
  let registrySource = "";
  const assets = createAssetsStore(
    () => form,
    () => activeConnectionId.value,
    () => settings.value.lang,
    async (outDir: string) => {
      const root = form.project_root.trim();
      if (root && registrySource === root) return;
      try {
        applyRegistryOutcome(await api.loadRegistry(outDir));
        selection.value = null;
      } catch {
        return;
      }
    },
  );
  const media = typeof window !== "undefined" && typeof window.matchMedia === "function"
    ? window.matchMedia("(prefers-color-scheme: dark)")
    : null;

  const isLive = computed(() => registry.value !== null);
  const concepts = computed(() => registry.value?.concepts ?? []);
  const mappings = computed(() => registry.value?.field_mappings ?? []);
  const metrics = computed(() => registry.value?.metrics ?? []);
  const issues = computed(() => registry.value?.issues ?? []);
  const inspector = computed(() =>
    buildInspector(selection.value, concepts.value, metrics.value, issues.value, mappings.value),
  );
  const theme = computed(() => resolvedTheme(settings.value.theme, systemDark.value));
  const statusText = computed(() => {
    if (busy.value) return "正在处理";
    if (error.value) return "操作失败";
    if (isLive.value) return "已连接";
    return "尚未读取";
  });
  const projectLabel = computed(() => form.project_root.trim() || "未选择项目");
  const projectRoot = computed(() => assets.result?.out_dir?.trim() || form.project_root.trim());
  const activeMode = computed<WorkbenchMode>(() => {
    if (activeTab.value === "query") return "query";
    if (activeTab.value === "assets" || activeTab.value === "export") return "assets";
    if (activeTab.value === "settings" || activeTab.value === "drivers") return "settings";
    return "semantic";
  });

  function syncTheme(): void {
    if (typeof document === "undefined") return;
    document.documentElement.dataset.theme = theme.value;
    document.documentElement.dataset.density = settings.value.density;
    document.documentElement.dataset.wrap = settings.value.wrapLongText ? "true" : "false";
  }

  function applySystemTheme(dark: boolean): void {
    systemDark.value = dark;
    syncTheme();
  }

  function persistSettings(): void {
    writeStorage(SETTINGS_KEY, serializeSettings(settings.value));
    syncTheme();
  }

  function updateSettings(patch: Partial<WorkbenchSettings>): void {
    settings.value = { ...settings.value, ...patch };
    persistSettings();
  }

  function resetSettings(): void {
    settings.value = { ...defaultSettings };
    persistSettings();
  }

  function persistActive(status?: ConnectionProfile["lastStatus"]): void {
    const id = activeConnectionId.value;
    if (id) {
      const profile = connectionProfiles.value.find((item) => item.id === id);
      if (profile) {
        profile.form = { ...form };
        if (status) profile.lastStatus = status;
        profile.updatedAt = new Date().toISOString();
      }
    }
    writeStorage(ACTIVE_CONNECTION_KEY, activeConnectionId.value ?? "");
  }

  function resetWorkspace(): void {
    registry.value = null;
    snapshot.value = null;
    notes.value = [];
    assets.reset();
  }

  async function refreshProfiles(): Promise<void> {
    const records = await api.connectionList();
    connectionProfiles.value = records.map(recordToProfile);
  }

  async function migrateLegacy(): Promise<boolean> {
    const payload = legacyImportPayload();
    if (!payload.length) return false;
    try {
      const imported = await api.connectionImportLegacy(payload);
      if (imported > 0) {
        removeStorage(CONNECTIONS_KEY);
        removeStorage(LEGACY_CONNECTIONS_KEY);
        removeStorage(CONNECTION_DRAFT_KEY);
        removeStorage(LEGACY_CONNECTION_DRAFT_KEY);
        return true;
      }
    } catch {
      return false;
    }
    return false;
  }

  async function hydrate(): Promise<void> {
    void registryView.loadSummary();
    try {
      const catalog = await api.connectionCatalog();
      if (Array.isArray(catalog) && catalog.length > 0) {
        connectionCatalog.value = catalog;
        backendReady.value = true;
      }
    } catch {
      connectionCatalog.value = [];
    }
    if (connectionCatalog.value.length === 0) {
      connectionCatalog.value = fallbackConnectionCatalog();
    }
    if (backendReady.value) {
      try {
        let records = await api.connectionList();
        if (!records.length) {
          const migrated = await migrateLegacy();
          if (migrated) records = await api.connectionList();
        }
        connectionProfiles.value = records.map(recordToProfile);
      } catch {
        backendReady.value = false;
      }
    }
    if (!backendReady.value) {
      connectionProfiles.value = parseLegacyProfiles();
    }
    const active = activeConnectionId.value;
    const profile = connectionProfiles.value.find((item) => item.id === active) ?? connectionProfiles.value[0];
    if (profile) {
      activeConnectionId.value = profile.id;
      Object.assign(form, profile.form);
      loadDeferred();
      persistActive();
      if (!CANON_TABS.includes(activeTab.value)) activeTab.value = "overview";
      if (form.project_root.trim()) await runLoad(true);
    } else {
      activeConnectionId.value = null;
    }
  }

  function select(next: Selection): void {
    selection.value = next;
  }

  function setTab(next: WorkbenchTab): void {
    activeTab.value = next;
  }

  function setMode(mode: WorkbenchMode): void {
    if (mode === "query") {
      setTab("query");
      return;
    }
    if (mode === "assets") {
      if (activeTab.value !== "assets" && activeTab.value !== "export") setTab("assets");
      return;
    }
    if (mode === "settings") {
      if (activeTab.value !== "settings" && activeTab.value !== "drivers") setTab("settings");
      return;
    }
    if (!SEMANTIC_TABS.includes(activeTab.value)) setTab("overview");
  }

  function toggleAiPanel(): void {
    aiPanelOpen.value = !aiPanelOpen.value;
  }

  function openConnectionDialog(profileId?: string): void {
    connectionEditId.value = profileId ?? null;
    connectionDialogOpen.value = true;
  }

  function closeConnectionDialog(): void {
    connectionDialogOpen.value = false;
    connectionEditId.value = null;
  }

  function uniqueProfileName(base: string): string {
    const names = new Set(connectionProfiles.value.map((item) => item.name));
    let candidate = `${base} 副本`;
    let index = 2;
    while (names.has(candidate)) {
      candidate = `${base} 副本 ${index}`;
      index += 1;
    }
    return candidate;
  }

  function uniqueDefaultName(base: string): string {
    const names = new Set(connectionProfiles.value.map((item) => item.name));
    if (!names.has(base)) return base;
    let index = 2;
    let candidate = `${base} ${index}`;
    while (names.has(candidate)) {
      index += 1;
      candidate = `${base} ${index}`;
    }
    return candidate;
  }

  function applyLocal(payload: ConnectionSavePayload): ConnectionSaveOutcome {
    const clean = sanitizeProfileDraft(payload.form);
    const providedName = payload.name.trim();
    if (providedName) {
      const clash = connectionProfiles.value.find((item) => item.name === providedName && item.id !== payload.id);
      if (clash) return { ok: false, error: "连接名称已存在，请换一个名称。" };
    }
    let profile = payload.id ? connectionProfiles.value.find((item) => item.id === payload.id) : undefined;
    if (!profile) {
      profile = {
        id: makeProfileId(),
        name: providedName || uniqueDefaultName(defaultProfileName(clean)),
        form: { ...clean },
        hasPassword: Boolean(payload.password && payload.password.trim()),
        lastStatus: "尚未读取",
        updatedAt: new Date().toISOString(),
      };
      connectionProfiles.value.push(profile);
    } else {
      if (providedName) profile.name = providedName;
      profile.form = { ...clean };
      if (payload.password && payload.password.trim()) profile.hasPassword = true;
      profile.lastStatus = "尚未读取";
      profile.updatedAt = new Date().toISOString();
    }
    activeConnectionId.value = profile.id;
    Object.assign(form, clean);
    persistActive();
    resetWorkspace();
    error.value = "";
    if (querySession.current.value) querySession.setTarget(querySession.current.value.id, form);
    return { ok: true, id: profile.id };
  }

  async function saveConnection(payload: ConnectionSavePayload): Promise<ConnectionSaveOutcome> {
    const clean = sanitizeProfileDraft(payload.form);
    if (!clean.project_root.trim()) {
      return { ok: false, error: "请填写项目目录。" };
    }
    if (!backendReady.value) {
      return applyLocal({ ...payload, form: clean });
    }
    const providedName = payload.name.trim();
    if (providedName) {
      const clash = connectionProfiles.value.find((item) => item.name === providedName && item.id !== payload.id);
      if (clash) return { ok: false, error: "连接名称已存在，请换一个名称。" };
    }
    try {
      const name = providedName || defaultProfileName(clean);
      const saved = await api.connectionSave(clean, name, payload.id, payload.password);
      await refreshProfiles();
      activeConnectionId.value = saved.connection.id;
      Object.assign(form, clean);
      persistActive();
      resetWorkspace();
      error.value = "";
      if (querySession.current.value) querySession.setTarget(querySession.current.value.id, form);
      return { ok: true, id: saved.connection.id };
    } catch (reason) {
      return { ok: false, error: describeError(reason) };
    }
  }

  async function testConnection(profileId: string): Promise<ConnectionTestResult> {
    try {
      return await api.connectionTest(profileId);
    } catch (reason) {
      return { ok: false, status: "failed", message: describeError(reason) };
    }
  }

  function activateConnection(profileId: string): void {
    const profile = connectionProfiles.value.find((item) => item.id === profileId);
    if (!profile) return;
    activeConnectionId.value = profile.id;
    Object.assign(form, profile.form);
    loadDeferred();
    persistActive(profile.lastStatus);
    error.value = "";
    resetWorkspace();
    if (!CANON_TABS.includes(activeTab.value)) activeTab.value = "overview";
    if (querySession.current.value) querySession.setTarget(querySession.current.value.id, form);
    void runLoad(true);
  }

  function duplicateConnection(profileId: string): void {
    const source = connectionProfiles.value.find((item) => item.id === profileId);
    if (!source) return;
    const copy: ConnectionProfile = {
      id: makeProfileId(),
      name: uniqueProfileName(source.name),
      form: { ...source.form },
      hasPassword: false,
      lastStatus: "尚未读取",
      updatedAt: new Date().toISOString(),
    };
    connectionProfiles.value.push(copy);
    if (backendReady.value) {
      void api.connectionSave(copy.form, copy.name, null, null).then(() => refreshProfiles()).catch(() => undefined);
    }
  }

  function removeConnection(profileId: string): void {
    connectionProfiles.value = connectionProfiles.value.filter((item) => item.id !== profileId);
    if (activeConnectionId.value === profileId) {
      activeConnectionId.value = null;
      Object.assign(form, defaultConnectionForm);
      resetWorkspace();
    }
    if (connectionEditId.value === profileId) connectionEditId.value = null;
    persistActive();
    if (backendReady.value) {
      void api.connectionDelete(profileId).catch(() => undefined);
    }
  }

  function beginConfirm(table: string, column: string, conceptId: string | null): void {
    confirmTarget.value = { table, column, conceptId };
    confirmDraft.value = conceptId ?? concepts.value[0]?.id ?? "";
  }

  function cancelConfirm(): void {
    confirmTarget.value = null;
    confirmDraft.value = "";
  }

  async function runScan(): Promise<void> {
    busy.value = "scan";
    error.value = "";
    exportResult.value = null;
    try {
      const result: ScanResult = await api.scan(form, activeConnectionId.value);
      registry.value = result.registry;
      snapshot.value = result.snapshot;
      availableDrivers.value = result.available_drivers;
      notes.value = result.notes;
      selection.value = null;
      persistActive("已加载");
      void registryView.loadSummary();
      activeTab.value = "overview";
    } catch (reason) {
      error.value = describeError(reason);
      persistActive("读取失败");
    } finally {
      busy.value = null;
    }
  }

  async function runLoad(quiet = false): Promise<void> {
    busy.value = "load";
    error.value = "";
    exportResult.value = null;
    try {
      applyRegistryOutcome(await api.loadRegistry(form.project_root));
      snapshot.value = null;
      availableDrivers.value = [];
      notes.value = [];
      selection.value = null;
      if (projectStatus.value === "ready") {
        persistActive("已加载");
      void registryView.loadSummary();
        if (!CANON_TABS.includes(activeTab.value)) activeTab.value = "overview";
      } else {
        registrySource = "";
        persistActive("缺少资产清单");
      }
    } catch (reason) {
      registrySource = "";
      if (!quiet) error.value = describeError(reason);
      persistActive("打开失败");
    } finally {
      busy.value = null;
    }
  }

  function applyRegistryOutcome(outcome: Awaited<ReturnType<typeof api.loadRegistry>>): void {
    projectStatus.value = outcome.status;
    projectNotice.value = outcome.registry ? "" : outcome.message;
    canRecover.value = !outcome.registry && outcome.project_root.trim().length > 0;
    registry.value = outcome.registry;
  }

  async function regenerateAssets(): Promise<void> {
    const root = form.project_root.trim();
    if (!root) return;
    error.value = "";
    projectNotice.value = "";
    assets.outDir = root;
    activeTab.value = "assets";
    await assets.run();
    if (assets.status === "success") {
      applyRegistryOutcome(await api.loadRegistry(root));
    } else {
      projectNotice.value = assets.error;
      canRecover.value = true;
    }
  }

  async function runConfirm(): Promise<void> {
    if (!confirmTarget.value || !confirmDraft.value.trim()) return;
    const target = confirmTarget.value;
    busy.value = "confirm";
    error.value = "";
    try {
      const updated = await api.confirmConcept(
        projectRoot.value,
        target.table,
        target.column,
        confirmDraft.value,
        "工作台人工确认",
      );
      registry.value = updated;
      const confirmed = updated.field_mappings.find(
        (item) => item.field.table === target.table && item.field.column === target.column,
      );
      selection.value = confirmed && confirmed.concept_id
        ? { type: "concept", id: confirmed.concept_id }
        : { type: "mapping", table: target.table, column: target.column };
      cancelConfirm();
    } catch (reason) {
      error.value = describeError(reason);
    } finally {
      busy.value = null;
    }
  }

  const deferred = ref<Set<string>>(new Set());

  function deferKey(kind: string, key: string): string {
    return `${kind}:${key}`;
  }

  function deferredStorageKey(): string {
    return `dbcanon.desktop.deferred:${form.project_root}`;
  }

  function legacyDeferredStorageKey(): string {
    return `gov.desktop.deferred:${form.project_root}`;
  }

  function loadDeferred(): void {
    try {
      const raw = localStorage.getItem(deferredStorageKey()) ?? localStorage.getItem(legacyDeferredStorageKey());
      deferred.value = new Set(raw ? (JSON.parse(raw) as string[]) : []);
    } catch {
      deferred.value = new Set();
    }
  }

  function isDeferred(kind: string, key: string): boolean {
    return deferred.value.has(deferKey(kind, key));
  }

  function toggleDefer(kind: string, key: string): void {
    const id = deferKey(kind, key);
    const next = new Set(deferred.value);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    deferred.value = next;
    try {
      localStorage.setItem(deferredStorageKey(), JSON.stringify([...next]));
    } catch {
      return;
    }
  }

  const lang = computed<UiLang>(() => settings.value.lang);

  const registryView = createRegistryViewStore(computed(() => form.project_root), lang);

  function t(key: string): string {
    return translate(settings.value.lang, key);
  }

  function toggleLang(): void {
    updateSettings({ lang: settings.value.lang === "en" ? "zh" : "en" });
  }

  async function confirmMapping(table: string, column: string, conceptId: string, note: string | null): Promise<void> {
    busy.value = "confirm";
    error.value = "";
    try {
      registry.value = await api.confirmConcept(projectRoot.value, table, column, conceptId, note);
    } catch (reason) {
      error.value = describeError(reason);
    } finally {
      busy.value = null;
    }
  }

  async function confirmMappingsBatch(
    confirmations: { table: string; column: string; concept_id: string; note: string | null }[],
  ): Promise<void> {
    if (!confirmations.length) return;
    busy.value = "confirm";
    error.value = "";
    try {
      registry.value = await api.confirmMappingsBatch(projectRoot.value, confirmations);
    } catch (reason) {
      error.value = describeError(reason);
    } finally {
      busy.value = null;
    }
  }

  async function resolveIssue(issueId: string, choice: string, note: string | null): Promise<void> {
    busy.value = "confirm";
    error.value = "";
    try {
      registry.value = await api.resolveIssue(projectRoot.value, issueId, choice, note);
    } catch (reason) {
      error.value = describeError(reason);
    } finally {
      busy.value = null;
    }
  }

  async function runPublish(): Promise<void> {
    busy.value = "export";
    error.value = "";
    try {
      publishResult.value = await api.publishDictionary(projectRoot.value);
      await assets.refreshPreview();
    } catch (reason) {
      error.value = describeError(reason);
    } finally {
      busy.value = null;
    }
  }

  async function runScanChanges(): Promise<void> {
    busy.value = "scan";
    error.value = "";
    try {
      changesResult.value = await api.scanChanges(form, activeConnectionId.value);
    } catch (reason) {
      error.value = describeError(reason);
    } finally {
      busy.value = null;
    }
  }

  async function runDemo(): Promise<void> {
    busy.value = "scan";
    error.value = "";
    try {
      const demo = await api.bootstrapDemo(settings.value.lang);
      Object.assign(form, {
        project_root: demo.project_root,
        driver: "sqlite",
        sqlite_path: demo.sqlite_path,
        host: "",
        port: 9030,
        database: "",
        username: "",
        sql_directory: demo.sql_directory,
        with_profile: true,
      });
      activeConnectionId.value = null;
      registry.value = demo.scan.registry;
      snapshot.value = demo.scan.snapshot;
      availableDrivers.value = demo.scan.available_drivers;
      notes.value = demo.scan.notes;
      publishResult.value = null;
      changesResult.value = null;
      assets.applyBootstrap(demo.assets, demo.preview);
      loadDeferred();
      activeTab.value = "assets";
    } catch (reason) {
      error.value = describeError(reason);
    } finally {
      busy.value = null;
    }
  }

  async function runExport(): Promise<void> {
    busy.value = "export";
    error.value = "";
    try {
      exportResult.value = await api.exportReport(form.project_root);
      activeTab.value = "export";
    } catch (reason) {
      error.value = describeError(reason);
    } finally {
      busy.value = null;
    }
  }

  async function loadVersion(): Promise<void> {
    try {
      versionLabel.value = displayVersion((await appVersion()).version);
    } catch {
      versionLabel.value = "";
    }
  }

  function mount(): () => void {
    syncTheme();
    if (media) {
      systemDark.value = media.matches;
      syncTheme();
      media.addEventListener("change", onMediaChange);
    }
    void hydrate();
    void loadVersion();
    return () => media?.removeEventListener("change", onMediaChange);
  }

  function onMediaChange(event: MediaQueryListEvent): void {
    applySystemTheme(event.matches);
  }

  return {
    form,
    registry,
    snapshot,
    availableDrivers,
    notes,
    exportResult,
    publishResult,
    changesResult,
    busy,
    error,
    selection,
    activeTab,
    querySession,
    assets,
    conceptFilter,
    mappingFilter,
    metricFilter,
    issueFilter,
    settings,
    lang,
    t,
    toggleLang,
    theme,
    statusText,
    projectLabel,
    isLive,
    concepts,
    mappings,
    metrics,
    issues,
    inspector,
    connectionProfiles,
    connectionCatalog,
    activeConnectionId,
    connectionEditId,
    connectionDialogOpen,
    aiPanelOpen,
    confirmDraft,
    confirmTarget,
    activeMode,
    mount,
    hydrate,
    updateSettings,
    resetSettings,
    applySystemTheme,
    select,
    setTab,
    setMode,
    toggleAiPanel,
    openConnectionDialog,
    closeConnectionDialog,
    saveConnection,
    testConnection,
    activateConnection,
    duplicateConnection,
    removeConnection,
    beginConfirm,
    cancelConfirm,
    runScan,
    runLoad,
    projectStatus,
    projectNotice,
    canRecover,
    regenerateAssets,
    versionLabel,
    runConfirm,
    runExport,
    runPublish,
    runScanChanges,
    runDemo,
    confirmMapping,
    confirmMappingsBatch,
    resolveIssue,
    isDeferred,
    toggleDefer,
    loadDeferred,
    registryView,
    verifyNotice,
  };
}

export const workbench = createWorkbenchStore();
