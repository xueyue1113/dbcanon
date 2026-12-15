import type { ConnectionForm } from "./ipc";

export interface Evidence {
  kind: string;
  summary: string;
  source: string | null;
  score: number | null;
  data_verified: boolean;
}

export interface Concept {
  id: string;
  name: string;
  kind: string;
  entity: string | null;
  definition: string | null;
  aliases: string[];
  status: string;
  confidence: number | null;
}

export interface FieldMapping {
  field: { table: string; column: string };
  concept_id: string | null;
  status: string;
  confidence: number | null;
  evidence: Evidence[];
}

export interface Issue {
  id: string;
  kind: string;
  severity: string;
  evidence: Evidence[];
  status: string;
  source: string | null;
}

export interface Metric {
  id: string;
  name: string;
  definition: string | null;
  expression: string;
  sources: string[];
  status: string;
  confidence: number | null;
}

export interface LoadRegistryOutcome {
  project_root: string;
  status: "ready" | "missing_registry";
  message: string;
  registry: Registry | null;
  db_type: string | null;
  has_snapshot: boolean;
}

export interface Registry {
  schema_version: string;
  concepts: Concept[];
  field_mappings: FieldMapping[];
  metrics: Metric[];
  issues: Issue[];
  sources: { name: string; status: string; note: string | null }[];
  coverage: {
    covered_tables: string[];
    uncovered: { subject: string; reason: string; source: string | null }[];
    failures: { subject: string; reason: string; source: string | null }[];
  };
}

export interface SnapshotSummary {
  tables: number;
  views: number;
  routines: number;
  profiles: number;
  sql_files: number;
  failed_sql_files: number;
}

export interface ScanResult {
  project_root: string;
  registry: Registry;
  available_drivers: string[];
  notes: string[];
  snapshot: SnapshotSummary;
}

export interface ExportResult {
  project_root: string;
  directory: string;
  files: string[];
}

export type Selection =
  | { type: "concept"; id: string }
  | { type: "mapping"; table: string; column: string }
  | { type: "metric"; id: string }
  | { type: "issue"; id: string }
  | null;

export type BusyTask = "scan" | "load" | "confirm" | "export" | null;

export type ThemeMode = "light" | "dark" | "system";

export type WorkbenchTab = "triage" | "overview" | "assets" | "concepts" | "mappings" | "metrics" | "issues" | "settings" | "drivers" | "export" | "query" | "dictionary" | "ask";

export type WorkbenchMode = "query" | "assets" | "semantic" | "settings";

export interface ConnectionTarget {
  db_type: string;
  connection_name: string;
  connection_id?: string | null;
  database: string | null;
  sqlite_path: string | null;
  host: string | null;
  port: number | null;
  username: string | null;
}

export interface QueryLimits {
  max_rows: number;
  timeout_seconds: number;
  max_result_bytes: number;
}

export type QuerySource = "adhoc" | "saved_sql" | "semantic_check";

export interface QueryExecuteInput {
  execution_id: string;
  target: ConnectionTarget;
  sql: string;
  limits: QueryLimits;
  source: QuerySource;
  project_root?: string | null;
  sql_file?: string | null;
}

export interface QueryCancelInput {
  execution_id: string;
}

export interface QueryHistoryListInput {
  limit: number;
  cursor?: string | null;
}

export interface SavedSqlSaveInput {
  project_root: string;
  target: ConnectionTarget;
  path?: string | null;
  sql: string;
  include_in_governance: boolean;
}

export interface SavedSqlOpenInput {
  project_root: string;
  path: string;
}

export interface SavedSqlListInput {
  project_root: string;
}

export type CellValue =
  | { kind: "null" }
  | { kind: "text"; value: string }
  | { kind: "number"; value: number | string }
  | { kind: "boolean"; value: boolean }
  | { kind: "binary"; value: string };

export interface QueryColumn {
  name: string;
  data_type: string;
}

export interface QueryResultView {
  columns: QueryColumn[];
  rows: CellValue[][];
  truncation: "none" | "max_rows" | "max_bytes" | "timeout";
  elapsed_ms: number;
  has_more: boolean;
}

export type TruncationReason = QueryResultView["truncation"];

export interface QueryError {
  kind: string;
  message: string;
  code?: string | null;
  suggestion?: string | null;
}
export interface QueryAuditEntry {
  id: string;
  executed_at: string;
  execution_id: string;
  db_type: string;
  connection_name: string;
  database: string | null;
  sql: string;
  sql_digest: string;
  source: QuerySource;
  success: boolean;
  error_kind: string | null;
  rows_returned: number;
  truncation: QueryResultView["truncation"] | null;
  elapsed_ms: number;
}

export interface QueryOutcome {
  execution_id: string;
  status: "succeeded" | "failed" | "cancelled";
  result?: QueryResultView | null;
  error?: QueryError | null;
  audit: QueryAuditEntry;
}

export interface QueryCancelResult {
  requested: boolean;
  terminal: boolean;
  database_terminal: boolean | null;
}

export interface SavedSqlEntry {
  path: string;
  title: string;
  updated_at: string;
  target: ConnectionTarget;
}

export interface SavedSqlOpenResult {
  path: string;
  title: string;
  sql: string;
  target: ConnectionTarget;
}

export interface SavedSqlSaveResult {
  path: string;
}

export interface QueryHistoryListResult {
  entries: QueryAuditEntry[];
  next_cursor: string | null;
}

export type QueryTabStatus = "editing" | "validating" | "running" | "cancelling" | "succeeded" | "failed" | "cancelled";

export interface QueryTab {
  id: string;
  title: string;
  target: ConnectionTarget;
  sql: string;
  original_sql: string;
  dirty: boolean;
  status: QueryTabStatus;
  execution_id: string | null;
  result: QueryResultView | null;
  error: QueryError | null;
  saved_path: string | null;
  created_at: number;
  updated_at: number;
  cancellation: QueryCancelResult | null;
  audit: QueryAuditEntry | null;
  selectedRow: number | null;
}

export type { ConnectionForm };

export interface AssetCounts {
  tables: number;
  views: number;
  fields: number;
  commented_fields: number;
  missing_field_comments: number;
  commented_tables: number;
  missing_table_comments: number;
  distinct_field_names: number;
  cross_table_field_names: number;
  concepts: number;
  metrics: number;
  issues: number;
  gaps: number;
}

export interface AssetFile {
  path: string;
  bytes: number;
}

export interface AssetSource {
  kind: string;
  label: string;
  dialect: string;
}

export interface UnrepresentableItem {
  kind: string;
  subject: string;
  reason: string;
}

export interface AssetManifest {
  schema_version: string;
  tool_version: string;
  generated_at: string;
  elapsed_ms: number;
  source: AssetSource;
  counts: AssetCounts;
  files: AssetFile[];
  unrepresentable: UnrepresentableItem[];
  notes: string[];
}

export interface GapEntry {
  id: string;
  kind: string;
  severity: string;
  actionability: string;
  subject: string;
  detail: string;
  count: number;
  related: string[];
}

export interface GapSummary {
  missing_table_comments: number;
  missing_column_comments: number;
  duplicate_table_names: number;
  cross_table_field_names: number;
  parse_failures: number;
  source_failures: number;
  metric_conflicts: number;
  semantic_issues: number;
  total: number;
}

export interface GapReport {
  schema_version: string;
  headline: number;
  summary: GapSummary;
  actionable: GapEntry[];
  review: GapEntry[];
}

export interface AssetsGenerateResult {
  out_dir: string;
  manifest: AssetManifest;
  files: string[];
  gaps?: GapReport;
}

export interface AssetsImportResult {
  out_dir: string;
  manifest: AssetManifest;
  files: string[];
}

export type AssetsStatus = "idle" | "running" | "success" | "error" | "cancelled" | "timeout";

export type AssetsSection = "generate" | "fields" | "gaps" | "knowledge";

export interface ContextPreviewFile {
  key: string;
  path: string;
  label: string;
  content: string;
  bytes: number;
  estimated_tokens: number;
}

export interface ContextPreviewResult {
  out_dir: string;
  files: ContextPreviewFile[];
}

export interface PublishResult {
  directory: string;
  files: string[];
  confirmed_fields: number;
  resolved_issues: number;
  open_issues: number;
  notes: string[];
}

export interface ChangeEntry {
  kind: string;
  subject: string;
  detail: string;
}

export interface ChangeSet {
  schema_version?: string;
  added_tables?: string[];
  removed_tables?: string[];
  added_columns?: string[];
  removed_columns?: string[];
  modified_columns?: string[];
  entries?: ChangeEntry[];
  summary?: string;
  [key: string]: unknown;
}

export interface ScanChangesResult {
  changes: ChangeSet;
  suppressed: number;
  has_previous: boolean;
  notes: string[];
}

export interface DemoBootstrapResult {
  project_root: string;
  sqlite_path: string;
  sql_directory: string;
  scan: ScanResult;
  assets: AssetsGenerateResult;
  preview: ContextPreviewResult;
}

export interface ConfirmContractResult {
  project_root: string;
  contract_path: string;
  confirmed: number;
  added: string[];
  changed: string[];
  unknown_fields: string[];
  only_in_registry: string[];
  notes: string[];
}

export interface SqlDraftResult {
  draft_path: string;
  prompt_path: string;
  fields: number;
  dialect: string;
}

export interface CompareChangesResult {
  changes: ChangeSet;
  suppressed: number;
  has_previous: boolean;
  notes: string[];
  report_path?: string | null;
}