import { computed, reactive, ref } from "vue";
import { tauriQueryBackend, queryError, type QueryBackend, type QueryExecuteRequest } from "../api/query-backend.ts";
import { connectionTarget, queryExecuteArgs, selectedStatement, validateSql } from "../ipc.ts";
import type {
  ConnectionForm,
  QueryAuditEntry,
  QueryCancelResult,
  QueryHistoryListResult,
  QueryLimits,
  QueryOutcome,
  QueryResultView,
  QuerySource,
  QueryTab,
  SavedSqlEntry,
  SavedSqlOpenResult,
} from "../types.ts";

const DRAFTS_KEY = "dbcanon.desktop.query.drafts";
const LEGACY_DRAFTS_KEY = "gov.desktop.query.drafts";
const LIMITS_KEY = "dbcanon.desktop.query.limits";
const LEGACY_LIMITS_KEY = "gov.desktop.query.limits";

export const defaultLimits: QueryLimits = {
  max_rows: 200,
  timeout_seconds: 30,
  max_result_bytes: 1048576,
};

function readStorage(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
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

function now(): number {
  return Date.now();
}

function makeId(): string {
  const global = globalThis as { crypto?: { randomUUID?: () => string } };
  if (global.crypto?.randomUUID) return global.crypto.randomUUID();
  return `q-${now()}-${Math.random().toString(36).slice(2, 10)}`;
}

function emptyTarget(): ConnectionForm {
  return {
    project_root: "",
    driver: "sqlite",
    sqlite_path: "",
    host: "",
    port: 9030,
    database: "",
    username: "",
    sql_directory: "",
    with_profile: false,
  };
}

interface Draft {
  id: string;
  title: string;
  target: QueryTab["target"];
  sql: string;
  original_sql: string;
  saved_path: string | null;
  created_at: number;
  updated_at: number;
}

export interface PendingClose {
  tabId: string;
  title: string;
}

export function createQuerySession(backend: QueryBackend = tauriQueryBackend) {
  const tabs = reactive<QueryTab[]>([]);
  const activeId = ref<string | null>(null);
  const limits = reactive<QueryLimits>({ ...defaultLimits });
  const history = ref<QueryAuditEntry[]>([]);
  const historyCursor = ref<string | null>(null);
  const historyLoading = ref(false);
  const savedList = ref<SavedSqlEntry[]>([]);
  const savedLoading = ref(false);
  const pendingClose = ref<PendingClose | null>(null);
  const includeInGovernance = ref(true);
  const saveError = ref("");
  const historyError = ref("");
  const proposedSql = ref("");
  const contextMode = ref<"execution" | "evidence">("execution");

  function findTab(id: string | null): QueryTab | null {
    return tabs.find((tab) => tab.id === id) ?? null;
  }

  function activeTab(): QueryTab | null {
    return findTab(activeId.value);
  }

  function persistDrafts(): void {
    const drafts: Draft[] = tabs.map((tab) => ({
      id: tab.id,
      title: tab.title,
      target: tab.target,
      sql: tab.sql,
      original_sql: tab.original_sql,
      saved_path: tab.saved_path,
      created_at: tab.created_at,
      updated_at: tab.updated_at,
    }));
    writeStorage(DRAFTS_KEY, JSON.stringify(drafts));
  }

  function restoreDrafts(): void {
    const raw = readStorage(DRAFTS_KEY) ?? readStorage(LEGACY_DRAFTS_KEY);
    if (raw) {
      try {
        const drafts = JSON.parse(raw) as Draft[];
        for (const draft of drafts) {
          const stamp = draft.updated_at || now();
          tabs.push({
            id: draft.id,
            title: draft.title,
            target: draft.target,
            sql: draft.sql,
            original_sql: draft.original_sql,
            dirty: draft.sql !== draft.original_sql,
            status: "editing",
            execution_id: null,
            result: null,
            error: null,
            saved_path: draft.saved_path,
            created_at: draft.created_at || stamp,
            updated_at: stamp,
            cancellation: null,
            audit: null,
            selectedRow: null,
          });
        }
        activeId.value = tabs[0]?.id ?? null;
      } catch {
        removeStorage(DRAFTS_KEY);
      }
    }
    const savedLimitsRaw = readStorage(LIMITS_KEY) ?? readStorage(LEGACY_LIMITS_KEY);
    if (savedLimitsRaw) {
      try {
        const parsed = JSON.parse(savedLimitsRaw) as Partial<QueryLimits>;
        if (Number.isInteger(parsed.max_rows) && (parsed.max_rows ?? 0) > 0) limits.max_rows = parsed.max_rows!;
        if (Number.isInteger(parsed.timeout_seconds) && (parsed.timeout_seconds ?? 0) > 0) limits.timeout_seconds = parsed.timeout_seconds!;
        if (Number.isInteger(parsed.max_result_bytes) && (parsed.max_result_bytes ?? 0) > 0) limits.max_result_bytes = parsed.max_result_bytes!;
      } catch {
        removeStorage(LIMITS_KEY);
      }
    }
    if (!tabs.length) newTab();
  }

  function newTab(options: { sql?: string; title?: string; target?: QueryTab["target"]; savedPath?: string | null } = {}): QueryTab {
    const stamp = now();
    const sql = options.sql ?? "";
    const tab: QueryTab = {
      id: makeId(),
      title: options.title ?? `查询 ${tabs.length + 1}`,
      target: options.target ?? connectionTarget(emptyTarget()),
      sql,
      original_sql: sql,
      dirty: false,
      status: "editing",
      execution_id: null,
      result: null,
      error: null,
      saved_path: options.savedPath ?? null,
      created_at: stamp,
      updated_at: stamp,
      cancellation: null,
      audit: null,
      selectedRow: null,
    };
    tabs.push(tab);
    activeId.value = tab.id;
    persistDrafts();
    return tab;
  }

  function updateTab(id: string, patch: Partial<QueryTab>): void {
    const tab = findTab(id);
    if (!tab) return;
    Object.assign(tab, patch, { updated_at: now() });
  }

  function setSql(id: string, sql: string): void {
    const tab = findTab(id);
    if (!tab) return;
    tab.sql = sql;
    tab.dirty = sql !== tab.original_sql;
    tab.updated_at = now();
    if (tab.status === "succeeded" || tab.status === "failed" || tab.status === "cancelled" || tab.status === "editing") {
      tab.status = "editing";
    }
    persistDrafts();
  }

  function updateSelectedRow(id: string, index: number | null): void {
    updateTab(id, { selectedRow: index });
  }

  function setTarget(id: string, form: ConnectionForm): void {
    updateTab(id, { target: connectionTarget(form) });
    persistDrafts();
  }

  function selectTab(id: string): void {
    if (findTab(id)) activeId.value = id;
  }

  function requestCloseTab(id: string): void {
    const tab = findTab(id);
    if (!tab) return;
    if (tab.dirty || tab.status === "running" || tab.status === "cancelling") {
      pendingClose.value = { tabId: id, title: tab.title };
      return;
    }
    closeTab(id);
  }

  function closeTab(id: string): void {
    const index = tabs.findIndex((tab) => tab.id === id);
    if (index < 0) return;
    tabs.splice(index, 1);
    pendingClose.value = null;
    if (activeId.value === id) {
      activeId.value = tabs[Math.min(index, tabs.length - 1)]?.id ?? null;
    }
    persistDrafts();
  }

  function confirmClose(): void {
    if (!pendingClose.value) return;
    closeTab(pendingClose.value.tabId);
  }

  function cancelClose(): void {
    pendingClose.value = null;
  }

  function setLimits(patch: Partial<QueryLimits>): void {
    if (patch.max_rows !== undefined && patch.max_rows > 0) limits.max_rows = patch.max_rows;
    if (patch.timeout_seconds !== undefined && patch.timeout_seconds > 0) limits.timeout_seconds = patch.timeout_seconds;
    if (patch.max_result_bytes !== undefined && patch.max_result_bytes > 0) limits.max_result_bytes = patch.max_result_bytes;
    writeStorage(LIMITS_KEY, JSON.stringify({ max_rows: limits.max_rows, timeout_seconds: limits.timeout_seconds, max_result_bytes: limits.max_result_bytes }));
  }

  function applyOutcome(tabId: string, executionId: string, outcome: QueryOutcome): void {
    const tab = findTab(tabId);
    if (!tab || tab.execution_id !== executionId) return;
    updateTab(tabId, {
      status: outcome.status,
      result: outcome.result ?? null,
      error: outcome.error ?? null,
      audit: outcome.audit,
      selectedRow: null,
      cancellation: null,
    });
  }

  function requestFromTab(
    tab: QueryTab,
    sql: string,
    source: QuerySource,
    projectRoot: string,
    sqlFile?: string | null,
  ): QueryExecuteRequest {
    const args = queryExecuteArgs(
      makeId(),
      tab.target,
      sql,
      { max_rows: limits.max_rows, timeout_seconds: limits.timeout_seconds, max_result_bytes: limits.max_result_bytes },
      source,
      projectRoot,
      sqlFile ?? null,
    );
    return args.input as QueryExecuteRequest;
  }

  async function execute(options: { sql?: string; source?: QuerySource; projectRoot?: string; range?: { start: number; end: number } } = {}): Promise<void> {
    const tab = activeTab();
    if (!tab || tab.status === "running" || tab.status === "cancelling") return;
    const sql = options.sql ?? (options.range
      ? selectedStatement(tab.sql, options.range.start, options.range.end)
      : tab.sql.trim());
    const validation = validateSql(sql);
    if (!validation.ok) {
      updateTab(tab.id, {
        status: "failed",
        error: { kind: "validation", message: validation.reason ?? "SQL 不合法" },
        result: null,
      });
      return;
    }
    const request = requestFromTab(
      tab,
      validation.statements[0],
      options.source ?? "adhoc",
      options.projectRoot ?? "",
    );
    updateTab(tab.id, {
      status: "running",
      execution_id: request.execution_id,
      error: null,
      result: null,
      cancellation: null,
      selectedRow: null,
    });
    const tabId = tab.id;
    try {
      const outcome = await backend.execute(request);
      applyOutcome(tabId, request.execution_id, outcome);
    } catch (reason) {
      applyOutcome(tabId, request.execution_id, {
        execution_id: request.execution_id,
        status: "failed",
        result: null,
        error: queryError("ipc", reason),
        audit: null as never,
      });
    }
  }

  async function executeSelection(range: { start: number; end: number }, projectRoot: string): Promise<void> {
    const tab = activeTab();
    if (!tab || tab.status === "running" || tab.status === "cancelling") return;
    const sql = selectedStatement(tab.sql, range.start, range.end);
    await execute({ sql, source: "adhoc", projectRoot });
  }

  async function cancel(): Promise<void> {
    const tab = activeTab();
    if (!tab || !tab.execution_id || tab.status !== "running") return;
    const executionId = tab.execution_id;
    const tabId = tab.id;
    updateTab(tabId, { status: "cancelling" });
    try {
      const result = await backend.cancel(executionId);
      const cancellation: QueryCancelResult = {
        requested: Boolean(result.requested),
        terminal: Boolean(result.terminal),
        database_terminal: result.database_terminal === true ? true : result.database_terminal === false ? false : null,
      };
      updateTab(tabId, { cancellation });
      if (cancellation.terminal) {
        applyOutcome(tabId, executionId, {
          execution_id: executionId,
          status: "cancelled",
          result: null,
          error: { kind: "cancelled", message: "查询已取消" },
          audit: null as never,
        });
      }
    } catch (reason) {
      updateTab(tabId, { status: "running", error: queryError("cancel", reason) });
    }
  }

  async function loadHistory(limit = 50, cursor?: string | null): Promise<void> {
    historyLoading.value = true;
    historyError.value = "";
    try {
      const result: QueryHistoryListResult = await backend.history(limit, cursor);
      history.value = result.entries;
      historyCursor.value = result.next_cursor;
    } catch (reason) {
      historyError.value = typeof reason === "string" ? reason : reason instanceof Error ? reason.message : String(reason);
    } finally {
      historyLoading.value = false;
    }
  }

  function restoreHistory(entry: QueryAuditEntry): void {
    const tab = newTab({ sql: entry.sql, title: `恢复 ${entry.sql_digest.slice(-6)}` });
    tab.target = {
      db_type: entry.db_type,
      connection_name: entry.connection_name,
      database: entry.database,
      sqlite_path: entry.db_type === "sqlite" ? entry.connection_name : null,
      host: null,
      port: null,
      username: null,
    };
    tab.original_sql = entry.sql;
    tab.dirty = false;
    persistDrafts();
  }

  async function loadSaved(projectRoot: string): Promise<void> {
    savedLoading.value = true;
    saveError.value = "";
    try {
      savedList.value = await backend.savedList(projectRoot);
    } catch (reason) {
      saveError.value = typeof reason === "string" ? reason : reason instanceof Error ? reason.message : String(reason);
    } finally {
      savedLoading.value = false;
    }
  }

  async function saveSql(projectRoot: string, path?: string | null): Promise<void> {
    const tab = activeTab();
    if (!tab || !projectRoot.trim()) return;
    try {
      const result = await backend.savedSave(
        projectRoot,
        tab.target,
        tab.sql,
        includeInGovernance.value,
        path ?? tab.saved_path,
      );
      updateTab(tab.id, { saved_path: result.path, original_sql: tab.sql, dirty: false });
      persistDrafts();
      await loadSaved(projectRoot);
    } catch (reason) {
      saveError.value = typeof reason === "string" ? reason : reason instanceof Error ? reason.message : String(reason);
    }
  }

  async function openSaved(projectRoot: string, path: string): Promise<void> {
    try {
      const result: SavedSqlOpenResult = await backend.savedOpen(projectRoot, path);
      newTab({ sql: result.sql, title: result.title, target: result.target, savedPath: result.path });
    } catch (reason) {
      saveError.value = typeof reason === "string" ? reason : reason instanceof Error ? reason.message : String(reason);
    }
  }

  function insertTemplate(template: { table: string; columns?: string[]; where?: string }): void {
    const columns = template.columns?.length ? template.columns.join(", ") : "*";
    const where = template.where ? ` WHERE ${template.where}` : "";
    const sql = `SELECT ${columns}\nFROM ${template.table}${where}\nLIMIT ${limits.max_rows};`;
    proposedSql.value = sql;
    const tab = activeTab();
    if (tab && !tab.sql.trim()) {
      setSql(tab.id, sql);
      proposedSql.value = "";
    }
  }

  function applyProposed(): void {
    if (!proposedSql.value) return;
    const tab = activeTab();
    if (tab) setSql(tab.id, proposedSql.value);
    else newTab({ sql: proposedSql.value });
    proposedSql.value = "";
  }

  function setContextMode(mode: "execution" | "evidence"): void {
    contextMode.value = mode;
  }

  function cellText(value: unknown): string {
    if (value === null || value === undefined || typeof value !== "object") return String(value ?? "");
    const cell = value as { kind: string; value?: unknown };
    if (cell.kind === "null") return "NULL";
    if (cell.kind === "text") return String(cell.value ?? "");
    if (cell.kind === "number") return String(cell.value ?? "");
    if (cell.kind === "boolean") return cell.value === true ? "TRUE" : "FALSE";
    if (cell.kind === "binary") return `<binary ${String(cell.value ?? "").length} bytes>`;
    return String(cell.value ?? "");
  }

  const current = computed(() => activeTab());
  const canExecute = computed(() => {
    const tab = current.value;
    return Boolean(tab && tab.status !== "running" && tab.status !== "cancelling" && tab.sql.trim());
  });
  const canCancel = computed(() => Boolean(current.value?.status === "running" && current.value.execution_id));
  const dirtyCount = computed(() => tabs.filter((tab) => tab.dirty).length);

  restoreDrafts();

  return {
    backend,
    tabs,
    activeId,
    current,
    limits,
    history,
    historyCursor,
    historyLoading,
    historyError,
    savedList,
    savedLoading,
    pendingClose,
    includeInGovernance,
    saveError,
    proposedSql,
    contextMode,
    canExecute,
    canCancel,
    dirtyCount,
    findTab,
    activeTab,
    newTab,
    setSql,
    setTarget,
    updateSelectedRow,
    selectTab,
    requestCloseTab,
    closeTab,
    confirmClose,
    cancelClose,
    setLimits,
    execute,
    executeSelection,
    cancel,
    loadHistory,
    restoreHistory,
    loadSaved,
    saveSql,
    openSaved,
    insertTemplate,
    applyProposed,
    setContextMode,
    cellText,
    persistDrafts,
  };
}

export type QuerySession = ReturnType<typeof createQuerySession>;
