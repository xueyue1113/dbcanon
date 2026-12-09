import type {
  CellValue,
  ConnectionTarget,
  QueryAuditEntry,
  QueryCancelResult,
  QueryHistoryListResult,
  QueryOutcome,
  QueryResultView,
  SavedSqlEntry,
  SavedSqlOpenResult,
  SavedSqlSaveResult,
} from "../types.ts";
import type { QueryBackend, QueryExecuteRequest } from "./query-backend.ts";

export interface MockQueryBackend extends QueryBackend {
  calls: { command: string; args: unknown }[];
  history(limit: number, cursor?: string | null): Promise<QueryHistoryListResult>;
  setOutcome(executionId: string, outcome: QueryOutcome): void;
  setCancelResult(executionId: string, result: QueryCancelResult): void;
  reset(): void;
}

function digest(sql: string): string {
  let hash = 0;
  const normalized = sql.replace(/\s+/g, " ").trim().toLowerCase();
  for (let index = 0; index < normalized.length; index += 1) {
    hash = ((hash << 5) - hash + normalized.charCodeAt(index)) | 0;
  }
  return `sha256:${Math.abs(hash).toString(16).padStart(8, "0")}`;
}

function cell(value: unknown): CellValue {
  if (value === null || value === undefined) return { kind: "null" };
  if (typeof value === "boolean") return { kind: "boolean", value };
  if (typeof value === "number") return { kind: "number", value };
  if (typeof value === "string") return { kind: "text", value };
  return { kind: "binary", value: String(value) };
}

function makeAudit(request: QueryExecuteRequest, outcome: QueryOutcome): QueryAuditEntry {
  return {
    id: outcome.execution_id,
    executed_at: new Date().toISOString(),
    execution_id: outcome.execution_id,
    db_type: request.target.db_type,
    connection_name: request.target.connection_name,
    database: request.target.database,
    sql: request.sql,
    sql_digest: digest(request.sql),
    source: request.source,
    success: outcome.status === "succeeded",
    error_kind: outcome.error?.kind ?? null,
    rows_returned: outcome.result?.rows.length ?? 0,
    truncation: outcome.result?.truncation ?? null,
    elapsed_ms: outcome.result?.elapsed_ms ?? 0,
  };
}

export function createMockQueryBackend(): MockQueryBackend {
  const calls: { command: string; args: unknown }[] = [];
  const outcomes = new Map<string, QueryOutcome>();
  const cancels = new Map<string, QueryCancelResult>();
  const history: QueryAuditEntry[] = [];
  const saved = new Map<string, SavedSqlOpenResult>();
  let pending: { id: string; resolve: (outcome: QueryOutcome) => void; request: QueryExecuteRequest } | null = null;

  return {
    calls,
    setOutcome(executionId, outcome) {
      outcomes.set(executionId, outcome);
      const waiting = pending;
      if (waiting && waiting.id === executionId) {
        pending = null;
        const full = { ...outcome, audit: outcome.audit ?? makeAudit(waiting.request, outcome) };
        history.unshift(full.audit);
        waiting.resolve(full);
      }
    },
    setCancelResult(executionId, result) {
      cancels.set(executionId, result);
    },
    reset() {
      calls.length = 0;
      outcomes.clear();
      cancels.clear();
      history.length = 0;
      saved.clear();
      pending = null;
    },
    async execute(request) {
      calls.push({ command: "query_execute", args: { input: { ...request } } });
      const configured = outcomes.get(request.execution_id);
      if (configured) {
        const full = { ...configured, audit: configured.audit ?? makeAudit(request, configured) };
        history.unshift(full.audit);
        return full;
      }
      return new Promise<QueryOutcome>((resolve) => {
        pending = { id: request.execution_id, resolve, request };
      });
    },
    async cancel(executionId) {
      calls.push({ command: "query_cancel", args: { input: { execution_id: executionId } } });
      return cancels.get(executionId) ?? { requested: true, terminal: false, database_terminal: null };
    },
    async history(limit, cursor) {
      calls.push({ command: "query_history_list", args: { input: { limit, cursor: cursor ?? null } } });
      const start = cursor ? Number(cursor) || 0 : 0;
      const entries = history.slice(start, start + limit);
      const next = start + limit < history.length ? String(start + limit) : null;
      return { entries, next_cursor: next };
    },
    async savedList(projectRoot) {
      calls.push({ command: "saved_sql_list", args: { input: { project_root: projectRoot } } });
      return [...saved.values()].map((item) => ({
        path: item.path,
        title: item.title,
        updated_at: new Date().toISOString(),
        target: item.target,
      }));
    },
    async savedSave(projectRoot, target, sql, includeInGovernance, path) {
      const finalPath = path ?? `queries/query-${saved.size + 1}.sql`;
      calls.push({
        command: "saved_sql_save",
        args: {
          input: { project_root: projectRoot, target, path: finalPath, sql, include_in_governance: includeInGovernance },
        },
      });
      saved.set(finalPath, { path: finalPath, title: finalPath.split("/").pop() ?? finalPath, sql, target });
      return { path: finalPath };
    },
    async savedOpen(projectRoot, path) {
      calls.push({ command: "saved_sql_open", args: { input: { project_root: projectRoot, path } } });
      const entry = saved.get(path);
      if (!entry) throw new Error(`saved sql not found: ${path}`);
      return { ...entry };
    },
  };
}

function outcomeWithAudit(request: QueryExecuteRequest, partial: Omit<QueryOutcome, "audit">): QueryOutcome {
  const outcome = partial as QueryOutcome;
  outcome.audit = makeAudit(request, outcome);
  return outcome;
}

export function outcomeSucceeded(request: QueryExecuteRequest, result: QueryResultView): QueryOutcome {
  return outcomeWithAudit(request, {
    execution_id: request.execution_id,
    status: "succeeded",
    result,
    error: null,
  });
}

export function outcomeFailed(request: QueryExecuteRequest, kind: string, message: string): QueryOutcome {
  return outcomeWithAudit(request, {
    execution_id: request.execution_id,
    status: "failed",
    result: null,
    error: { kind, message },
  });
}

export function outcomeCancelled(request: QueryExecuteRequest): QueryOutcome {
  return outcomeWithAudit(request, {
    execution_id: request.execution_id,
    status: "cancelled",
    result: null,
    error: { kind: "cancelled", message: "查询已取消" },
  });
}

export function defaultMockResult(request: QueryExecuteRequest): QueryResultView {
  const limit = request.limits.max_rows;
  const rows: CellValue[][] = [];
  for (let index = 0; index < Math.min(limit, 3); index += 1) {
    rows.push([
      cell(index + 1),
      cell(index === 1 ? "" : `row-${index + 1}`),
      cell(index === 0 ? null : "value"),
      cell(index === 2 ? false : true),
    ]);
  }
  return {
    columns: [
      { name: "id", data_type: "INTEGER" },
      { name: "label", data_type: "TEXT" },
      { name: "note", data_type: "TEXT" },
      { name: "active", data_type: "BOOLEAN" },
    ],
    rows,
    truncation: "none",
    elapsed_ms: 12,
    has_more: false,
  };
}

export function targetFromForm(form: {
  driver: string;
  sqlite_path: string;
  database: string;
  host: string;
  port: number | string;
  username: string;
}): ConnectionTarget {
  const dbType = form.driver.trim().toLowerCase();
  const doris = dbType === "doris";
  return {
    db_type: dbType,
    connection_name: doris ? form.database.trim() || form.host.trim() || dbType : form.sqlite_path.trim() || dbType,
    database: doris ? form.database.trim() || null : null,
    sqlite_path: doris ? null : form.sqlite_path.trim() || null,
    host: doris ? form.host.trim() || null : null,
    port: doris ? Number(form.port) || null : null,
    username: doris ? form.username.trim() || null : null,
  };
}
