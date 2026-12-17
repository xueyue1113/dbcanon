export const commands = {
  scan: "scan",
  scanProgress: "scan_progress",
  semanticAudit: "semantic_audit",
  semanticFields: "semantic_fields",
  semanticSampleFields: "semantic_sample_fields",
  semanticAuditProgress: "semantic_audit_progress",
  semanticAuditCancel: "semantic_audit_cancel",
  semanticReport: "semantic_report",
  semanticChecklistText: "semantic_checklist_text",
  semanticResolve: "semantic_resolve",
  semanticReopen: "semantic_reopen",
  semanticResolveBatch: "semantic_resolve_batch",
  semanticReopenBatch: "semantic_reopen_batch",
  appRestart: "app_restart",
  loadRegistry: "load_registry",
  confirmConcept: "confirm_concept",
  confirmMappingsBatch: "confirm_mappings_batch",
  resolveIssue: "resolve_issue",
  publishDictionary: "publish_dictionary",
  confirmContract: "confirm_contract",
  sqlDraft: "sql_draft",
  compareChanges: "compare_changes",
  scanChanges: "scan_changes",
  exportReport: "export_report",
  assetsGenerate: "assets_generate",
  assetsImportKb: "assets_import_kb",
  assetsLoad: "assets_load",
  contextPreview: "context_preview",
  bootstrapDemo: "bootstrap_demo",
  projectStatus: "project_status",
  gateStatus: "gate_status",
  patrolLedger: "patrol_ledger",
  openPath: "open_path",
  openUrl: "open_url",
  runLogTail: "run_log_tail",
  pathCheck: "path_check",
  connectionCatalog: "connection_catalog",
  connectionList: "connection_list",
  connectionSave: "connection_save",
  connectionDelete: "connection_delete",
  connectionTest: "connection_test",
  connectionTestDraft: "connection_test_draft",
  connectionImportLegacy: "connection_import_legacy",
  queryExecute: "query_execute",
  queryCancel: "query_cancel",
  queryHistoryList: "query_history_list",
  savedSqlList: "saved_sql_list",
  savedSqlSave: "saved_sql_save",
  savedSqlOpen: "saved_sql_open",
} as const;

export interface ConnectionForm {
  project_root: string;
  driver: string;
  sqlite_path: string;
  host: string;
  port: number | string;
  database: string;
  username: string;
  sql_directory: string;
  with_profile: boolean;
}

export interface ConnectionInput {
  project_root: string;
  driver: string;
  sqlite_path: string | null;
  host: string | null;
  port: number | null;
  database: string | null;
  username: string | null;
  sql_directory: string | null;
  with_profile: boolean;
  connection_id: string | null;
}

export interface ProjectRootInput {
  project_root: string;
}

export interface ConfirmConceptInput {
  project_root: string;
  table: string;
  column: string;
  concept_id: string;
  note: string | null;
}

export interface ScanArgs {
  input: ConnectionInput;
}

export interface LoadRegistryArgs {
  input: ProjectRootInput;
}

export interface ConfirmConceptArgs {
  input: ConfirmConceptInput;
}

export interface ExportReportArgs {
  input: ProjectRootInput;
}

import type {
  ConnectionTarget,
  QueryCancelInput,
  QueryExecuteInput,
  QueryHistoryListInput,
  SavedSqlListInput,
  SavedSqlOpenInput,
  SavedSqlSaveInput,
} from "./types";

export interface QueryExecuteArgs {
  input: QueryExecuteInput;
}

export interface QueryCancelArgs {
  input: QueryCancelInput;
}

export interface QueryHistoryListArgs {
  input: QueryHistoryListInput;
}

export interface SavedSqlListArgs {
  input: SavedSqlListInput;
}

export interface SavedSqlSaveArgs {
  input: SavedSqlSaveInput;
}

export interface SavedSqlOpenArgs {
  input: SavedSqlOpenInput;
}

const MAX_PORT = 65535;

function text(value: string): string {
  return value.trim();
}

function nullableText(value: string | null | undefined): string | null {
  if (value === null || value === undefined) return null;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

export function nullablePort(value: number | string | null | undefined): number | null {
  if (value === null || value === undefined) return null;
  const parsed = typeof value === "number" ? value : Number(value.trim());
  if (!Number.isInteger(parsed) || parsed <= 0 || parsed > MAX_PORT) {
    return null;
  }
  return parsed;
}

export function scanArgs(form: ConnectionForm, connectionId?: string | null): ScanArgs {
  const driver = form.driver.trim().toLowerCase();
  const sqlite = driver === "sqlite";
  return {
    input: {
      project_root: text(form.project_root),
      driver,
      sqlite_path: sqlite ? nullableText(form.sqlite_path) : null,
      host: sqlite ? null : nullableText(form.host),
      port: sqlite ? null : nullablePort(form.port),
      database: sqlite ? null : nullableText(form.database),
      username: sqlite ? null : nullableText(form.username),
      sql_directory: nullableText(form.sql_directory),
      connection_id: nullableText(connectionId ?? null),
      with_profile: Boolean(form.with_profile),
    },
  };
}

export function loadRegistryArgs(projectRoot: string): LoadRegistryArgs {
  return { input: { project_root: text(projectRoot) } };
}

export function confirmConceptArgs(
  projectRoot: string,
  table: string,
  column: string,
  conceptId: string,
  note: string | null,
): ConfirmConceptArgs {
  return {
    input: {
      project_root: text(projectRoot),
      table: text(table),
      column: text(column),
      concept_id: text(conceptId),
      note: note === null ? null : text(note),
    },
  };
}

export function exportReportArgs(projectRoot: string): ExportReportArgs {
  return { input: { project_root: text(projectRoot) } };
}

export function connectionTarget(form: ConnectionForm): ConnectionTarget {
  const dbType = form.driver.trim().toLowerCase();
  const network = dbType !== "sqlite";
  return {
    db_type: dbType,
    connection_name: network ? nullableText(form.database) ?? nullableText(form.host) ?? dbType : nullableText(form.sqlite_path) ?? dbType,
    database: network ? nullableText(form.database) : null,
    sqlite_path: network ? null : nullableText(form.sqlite_path),
    host: network ? nullableText(form.host) : null,
    port: network ? nullablePort(form.port) : null,
    username: network ? nullableText(form.username) : null,
  };
}

function positive(value: number, fallback: number): number {
  return Number.isInteger(value) && value > 0 ? value : fallback;
}

export function queryExecuteArgs(
  executionId: string,
  target: ConnectionTarget,
  sql: string,
  limits: { max_rows: number; timeout_seconds: number; max_result_bytes: number },
  source: "adhoc" | "saved_sql" | "semantic_check",
  projectRoot?: string | null,
  sqlFile?: string | null,
): QueryExecuteArgs {
  return {
    input: {
      execution_id: text(executionId),
      target: { ...target },
      sql,
      limits: {
        max_rows: positive(limits.max_rows, 200),
        timeout_seconds: positive(limits.timeout_seconds, 30),
        max_result_bytes: positive(limits.max_result_bytes, 1048576),
      },
      source,
      project_root: nullableText(projectRoot),
      sql_file: nullableText(sqlFile),
    },
  };
}

export function queryCancelArgs(executionId: string): QueryCancelArgs {
  return { input: { execution_id: text(executionId) } };
}

export function queryHistoryListArgs(limit: number, cursor?: string | null): QueryHistoryListArgs {
  return {
    input: {
      limit: positive(limit, 50),
      cursor: nullableText(cursor),
    },
  };
}

export function savedSqlListArgs(projectRoot: string): SavedSqlListArgs {
  return { input: { project_root: text(projectRoot) } };
}

export function savedSqlSaveArgs(
  projectRoot: string,
  target: ConnectionTarget,
  sql: string,
  includeInGovernance: boolean,
  path?: string | null,
): SavedSqlSaveArgs {
  return {
    input: {
      project_root: text(projectRoot),
      target: { ...target },
      path: nullableText(path),
      sql,
      include_in_governance: Boolean(includeInGovernance),
    },
  };
}

export function savedSqlOpenArgs(projectRoot: string, path: string): SavedSqlOpenArgs {
  return { input: { project_root: text(projectRoot), path: text(path) } };
}

const FORBIDDEN = /\b(INSERT|UPDATE|DELETE|CREATE|ALTER|DROP|TRUNCATE|REPLACE|GRANT|REVOKE|ATTACH|DETACH|VACUUM|PRAGMA|BEGIN|COMMIT|ROLLBACK|KILL|CALL|EXEC|EXECUTE|COPY|LOAD|EXPORT|IMPORT|SET|SHOW|USE|WITH\s+RECURSIVE)\b/i;

export interface SqlValidation {
  ok: boolean;
  reason: string | null;
  statements: string[];
}

export function validateSql(raw: string): SqlValidation {
  const stripped = raw
    .replace(new RegExp(String.raw`${String.fromCharCode(47)}${String.fromCharCode(92)}${String.fromCharCode(42)}[\s\S]*?${String.fromCharCode(92)}${String.fromCharCode(42)}${String.fromCharCode(47)}`, "g"), " ");
  const parts = stripped.split(";").map((part) => part.trim()).filter((part) => part.length > 0);
  if (!parts.length) return { ok: false, reason: "SQL 为空", statements: [] };
  if (parts.length > 1) return { ok: false, reason: "仅支持单条语句", statements: parts };
  const statement = parts[0];
  if (!/^(SELECT|WITH)\b/i.test(statement)) {
    return { ok: false, reason: "仅支持只读 SELECT 或 WITH 查询", statements: parts };
  }
  if (FORBIDDEN.test(statement)) {
    return { ok: false, reason: "包含禁止的写入或危险语句", statements: parts };
  }
  return { ok: true, reason: null, statements: [statement] };
}

export function selectedStatement(sql: string, start: number, end: number): string {
  const slice = start === end ? sql : sql.slice(start, end);
  const validation = validateSql(slice);
  if (validation.ok) return validation.statements[0];
  const whole = validateSql(sql);
  return whole.ok ? whole.statements[0] : sql.trim();
}

export function describeError(reason: unknown): string {
  if (typeof reason === "string") {
    return reason;
  }
  if (reason instanceof Error) {
    return reason.message;
  }
  if (reason !== null && typeof reason === "object") {
    const message = (reason as { message?: unknown }).message;
    if (typeof message === "string" && message.length > 0) {
      return message;
    }
    try {
      return JSON.stringify(reason);
    } catch {
      return String(reason);
    }
  }
  return String(reason);
}

export interface AssetsGenerateInput {
  snapshot_path: string | null;
  out_dir: string;
  driver: string | null;
  sqlite_path: string | null;
  host: string | null;
  port: number | null;
  database: string | null;
  username: string | null;
  name: string | null;
  sql_directory: string | null;
  with_profile: boolean;
  connection_id: string | null;
}

export interface AssetsGenerateArgs {
  input: AssetsGenerateInput;
}

export interface AssetsImportInput {
  kb_dir: string;
  out_dir: string;
}

export interface AssetsImportArgs {
  input: AssetsImportInput;
}

export function assetsImportArgs(
  kbDir: string,
  outDir: string,
): AssetsImportArgs {
  return {
    input: {
      kb_dir: text(kbDir),
      out_dir: text(outDir),
    },
  };
}

export function assetsGenerateArgs(form: ConnectionForm, outDir: string, connectionId?: string | null): AssetsGenerateArgs {
  const driver = form.driver.trim().toLowerCase();
  const sqlite = driver === "sqlite";
  return {
    input: {
      snapshot_path: null,
      out_dir: text(outDir),
      driver,
      sqlite_path: sqlite ? nullableText(form.sqlite_path) : null,
      host: sqlite ? null : nullableText(form.host),
      port: sqlite ? null : nullablePort(form.port),
      database: sqlite ? null : nullableText(form.database),
      username: sqlite ? null : nullableText(form.username),
      name: null,
      sql_directory: nullableText(form.sql_directory),
      with_profile: Boolean(form.with_profile),
      connection_id: nullableText(connectionId ?? null),
    },
  };
}

export interface ConnectionFieldSpec {
  key: string;
  label: string;
  kind: "text" | "number" | "password" | "switch" | "path" | "select";
  required: boolean;
  default: string | null;
  secret: boolean;
  placeholder: string | null;
}

export interface ConnectionTypeDescriptor {
  key: string;
  label: string;
  default_port: number | null;
  form_kind: "standard" | "file" | "jdbc" | "mq" | "mqtt" | "nacos";
  runtime_mode: "native" | "file" | "agent" | "external";
  support_level: "connect" | "browse" | "understand" | "operate";
  local_file: boolean;
  required_fields: string[];
  fields: ConnectionFieldSpec[];
  capabilities: string[];
  enabled: boolean;
  note: string | null;
}

export interface ConnectionRecord {
  id: string;
  name: string;
  type_key: string;
  project_root: string;
  host: string | null;
  port: number | null;
  database: string | null;
  username: string | null;
  sqlite_path: string | null;
  sql_directory: string | null;
  ssl: boolean;
  read_only: boolean;
  save_password: boolean;
  has_password: boolean;
  created_at: string;
  updated_at: string;
}

export interface ConnectionTestResult {
  ok: boolean;
  status: string;
  message: string;
  info?: { product: string; version?: string | null; database?: string | null } | null;
}

export interface ConnectionSaveInput {
  id: string | null;
  name: string;
  driver: string;
  project_root: string;
  host: string | null;
  port: number | null;
  database: string | null;
  username: string | null;
  sqlite_path: string | null;
  sql_directory: string | null;
  password: string | null;
}

export interface ConnectionSaveArgs {
  input: ConnectionSaveInput;
}

export interface ConnectionIdArgs {
  input: { connection_id: string };
}

export interface ConnectionImportArgs {
  input: { profiles: unknown[] };
}

export function connectionSaveArgs(
  form: ConnectionForm,
  name: string,
  id: string | null,
  password: string | null,
): ConnectionSaveArgs {
  const driver = form.driver.trim().toLowerCase();
  const sqlite = driver === "sqlite";
  return {
    input: {
      id: id && id.trim() ? id.trim() : null,
      name: text(name),
      driver,
      project_root: text(form.project_root),
      host: sqlite ? null : nullableText(form.host),
      port: sqlite ? null : nullablePort(form.port),
      database: sqlite ? null : nullableText(form.database),
      username: sqlite ? null : nullableText(form.username),
      sqlite_path: sqlite ? nullableText(form.sqlite_path) : null,
      sql_directory: nullableText(form.sql_directory),
      password: password === null ? null : (password.trim() ? password : null),
    },
  };
}

