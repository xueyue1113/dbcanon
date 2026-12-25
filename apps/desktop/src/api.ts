import { invoke } from "./tauri";
import {
  commands,
  assetsGenerateArgs,
  assetsImportArgs,
  confirmConceptArgs,
  connectionSaveArgs,
  describeError,
  exportReportArgs,
  loadRegistryArgs,
  scanArgs,
  type ConnectionForm,
  type ConnectionTestResult,
  type ConnectionTypeDescriptor,
  type ConnectionRecord,
} from "./ipc";
import type {
  AssetsGenerateResult,
  AssetsImportResult,
  ContextPreviewResult,
  DemoBootstrapResult,
  ExportResult,
  LoadRegistryOutcome,
  PublishResult,
  Registry,
  SavedSqlEntry,
  ScanChangesResult,
  ScanResult,
  CompareChangesResult,
  ConfirmContractResult,
  SqlDraftResult,
} from "./types";

export type { ConnectionForm } from "./ipc";
export { describeError };

export async function scan(form: ConnectionForm, connectionId?: string | null): Promise<ScanResult> {
  return invoke<ScanResult>(commands.scan, scanArgs(form, connectionId));
}

export interface ScanProgressView {
  phase: string;
  current: number;
  total: number;
  percent: number;
  detail: string | null;
}

export async function scanProgress(): Promise<ScanProgressView | null> {
  return invoke<ScanProgressView | null>(commands.scanProgress);
}

export interface ProjectStatusView {
  project_root: string;
  has_snapshot: boolean;
  scanned_at: string | null;
  snapshot_bytes: number;
  registry_bytes: number;
  annotations_bytes: number;
}

export interface LedgerPointView {
  id: string;
  created_at: string;
  starred: boolean;
  change_total: number;
  issue_count: number;
  tables: number;
  views: number;
  columns: number;
  documented_columns: number;
  comment_coverage_pct: number;
  missing_columns: number;
  missing_tables: number;
  missing_views: number;
  conflicts: number | null;
  open_issues: number | null;
  estimated: boolean;
}

export async function patrolLedger(projectRoot: string): Promise<LedgerPointView[]> {
  return invoke<LedgerPointView[]>(commands.patrolLedger, {
    input: { project_root: projectRoot, lang: null },
  });
}

export interface GateCheckView {
  id: string;
  passed: boolean;
  actual: string;
  required: string;
}

export interface GateMetricsView {
  total_tables: number;
  total_views: number;
  total_columns: number;
  documented_columns: number;
  comment_coverage_pct: number;
  missing_columns: number;
  missing_tables: number;
  missing_views: number;
  conflicts: number;
  open_issues: number;
  open_semantic_mismatches: number;
  stale_days: number | null;
  scanned_at: string | null;
  unconfirmed_pii_columns?: number;
  confirmed_pii_columns?: number;
  sensitive_tables?: number;
  unowned_sensitive_tables?: number;
}

export interface GateReportView {
  passed: boolean;
  metrics: GateMetricsView;
  checks: GateCheckView[];
}

export async function gateStatus(projectRoot: string): Promise<GateReportView> {
  return invoke<GateReportView>(commands.gateStatus, {
    input: { project_root: projectRoot },
  });
}

export async function projectStatus(projectRoot: string): Promise<ProjectStatusView> {
  return invoke<ProjectStatusView>(commands.projectStatus, {
    input: { project_root: projectRoot },
  });
}

export async function loadRegistry(projectRoot: string): Promise<LoadRegistryOutcome> {
  return invoke<LoadRegistryOutcome>(commands.loadRegistry, loadRegistryArgs(projectRoot));
}

export async function confirmConcept(
  projectRoot: string,
  table: string,
  column: string,
  conceptId: string,
  note: string | null,
): Promise<Registry> {
  return invoke<Registry>(commands.confirmConcept, confirmConceptArgs(projectRoot, table, column, conceptId, note));
}

export async function exportReport(projectRoot: string): Promise<ExportResult> {
  return invoke<ExportResult>(commands.exportReport, exportReportArgs(projectRoot));
}

export async function assetsGenerate(
  form: ConnectionForm,
  outDir: string,
  connectionId?: string | null,
  lang?: "en" | "zh",
): Promise<AssetsGenerateResult> {
  const args = assetsGenerateArgs(form, outDir, connectionId);
  const input = lang
    ? { ...args.input, lang, targets: ["cursor", "claude", "agents"] }
    : args.input;
  return invoke<AssetsGenerateResult>(commands.assetsGenerate, { input });
}

export async function contextPreview(outDir: string): Promise<ContextPreviewResult> {
  return invoke<ContextPreviewResult>(commands.contextPreview, { input: { out_dir: outDir } });
}

export async function bootstrapDemo(lang?: "en" | "zh"): Promise<DemoBootstrapResult> {
  return invoke<DemoBootstrapResult>(commands.bootstrapDemo, { input: { lang: lang ?? "en" } });
}

export async function confirmMappingsBatch(
  projectRoot: string,
  confirmations: { table: string; column: string; concept_id: string; note: string | null }[],
): Promise<Registry> {
  return invoke<Registry>(commands.confirmMappingsBatch, {
    input: { project_root: projectRoot, confirmations },
  });
}

export async function resolveIssue(
  projectRoot: string,
  issueId: string,
  choice: string,
  note: string | null,
): Promise<Registry> {
  return invoke<Registry>(commands.resolveIssue, {
    input: { project_root: projectRoot, issue_id: issueId, choice, note },
  });
}

export async function publishDictionary(projectRoot: string): Promise<PublishResult> {
  return invoke<PublishResult>(commands.publishDictionary, {
    input: { project_root: projectRoot },
  });
}

export async function confirmContract(projectRoot: string): Promise<ConfirmContractResult> {
  return invoke<ConfirmContractResult>(commands.confirmContract, {
    input: { project_root: projectRoot },
  });
}

export async function sqlDraft(projectRoot: string, dialect?: string): Promise<SqlDraftResult> {
  return invoke<SqlDraftResult>(commands.sqlDraft, {
    input: { project_root: projectRoot, dialect: dialect ?? null },
  });
}

export async function compareChanges(projectRoot: string): Promise<CompareChangesResult> {
  return invoke<CompareChangesResult>(commands.compareChanges, {
    input: { project_root: projectRoot },
  });
}

export async function scanChanges(form: ConnectionForm, connectionId?: string | null): Promise<ScanChangesResult> {
  return invoke<ScanChangesResult>(commands.scanChanges, scanArgs(form, connectionId));
}

export async function assetsImportKb(
  form: ConnectionForm,
  kbDir: string,
  outDir: string,
): Promise<AssetsImportResult> {
  return invoke<AssetsImportResult>(
    commands.assetsImportKb,
    assetsImportArgs(kbDir, outDir)
  );
}

export async function assetsLoad(outDir: string): Promise<AssetsGenerateResult> {
  return invoke<AssetsGenerateResult>(commands.assetsLoad, { input: { out_dir: outDir } });
}

export async function openPath(path: string): Promise<void> {
  return invoke<void>(commands.openPath, { input: { path } });
}

export async function openUrl(url: string): Promise<void> {
  return invoke<void>(commands.openUrl, { input: { url } });
}

export async function connectionCatalog(): Promise<ConnectionTypeDescriptor[]> {
  return invoke<ConnectionTypeDescriptor[]>(commands.connectionCatalog);
}

export async function connectionList(): Promise<ConnectionRecord[]> {
  return invoke<ConnectionRecord[]>(commands.connectionList);
}

export async function connectionSave(
  form: ConnectionForm,
  name: string,
  id: string | null,
  password: string | null,
): Promise<{ connection: ConnectionRecord }> {
  return invoke<{ connection: ConnectionRecord }>(commands.connectionSave, connectionSaveArgs(form, name, id, password));
}

export async function connectionDelete(connectionId: string): Promise<void> {
  return invoke<void>(commands.connectionDelete, { input: { connection_id: connectionId } });
}

export async function connectionTest(connectionId: string): Promise<ConnectionTestResult> {
  return invoke<ConnectionTestResult>(commands.connectionTest, { input: { connection_id: connectionId } });
}

export async function connectionTestDraft(
  form: ConnectionForm,
  name: string,
  password: string | null,
): Promise<ConnectionTestResult> {
  return invoke<ConnectionTestResult>(commands.connectionTestDraft, connectionSaveArgs(form, name, null, password));
}

export async function connectionImportLegacy(profiles: unknown[]): Promise<number> {
  return invoke<number>(commands.connectionImportLegacy, { input: { profiles } });
}

export interface SemanticEnumDeclaration {
  value: string;
  label: string;
}

export interface SemanticObservedValue {
  value: string;
  count: number;
}

export interface SemanticFieldStats {
  sampled: number;
  non_null: number;
  nulls: number;
  empty: number;
  distinct: number;
  duplicates: number;
  min_value: string | null;
  max_value: string | null;
  min_length: number | null;
  max_length: number | null;
}

export interface SemanticCheckRow {
  table: string;
  column: string;
  data_type: string;
  comment: string;
  source: string;
  declared: SemanticEnumDeclaration[];
  observed: SemanticObservedValue[];
  null_samples: number;
  unexpected: string[];
  missing: string[];
  status: string;
  note: string | null;
  rules?: string[];
  rule_issues?: string[];
  stats?: SemanticFieldStats;
  issue_key?: string;
  signature?: string;
  resolved?: string | null;
}

export interface SemanticCheckReport {
  project_root: string;
  generated_at: string;
  sample_rows: number;
  full_table?: boolean;
  concurrency?: number;
  timeout_seconds?: number;
  batch_columns?: number;
  pause_ms?: number;
  max_tables: number;
  queries: number;
  sampled_tables: number;
  checked_fields: number;
  skipped_fields?: number;
  auto_skipped_fields?: number;
  mismatch_fields: number;
  partial_fields?: number;
  resolved_fields?: number;
  ok_fields: number;
  info_fields?: number;
  unknown_fields: number;
  rows: SemanticCheckRow[];
}

export interface SemanticAuditResult {
  report: SemanticCheckReport;
  markdown: string;
  ai_prompt: string;
  directory: string;
  markdown_path: string;
  csv_path: string;
  changes?: SemanticChanges;
}

export interface SemanticChanges {
  new_keys: string[];
  gone_keys: string[];
}

export interface SemanticAuditView {
  report: SemanticCheckReport;
  changes: SemanticChanges;
}

export interface SemanticAuditOptions {
  sampleRows?: number;
  maxTables?: number;
  concurrency?: number;
  timeoutSeconds?: number;
  batchColumns?: number;
  pauseMs?: number;
  tables?: string[] | null;
  fields?: SemanticFieldRef[] | null;
}

export interface SemanticFieldRef {
  table: string;
  column: string;
}

export interface SemanticFieldPreview {
  table: string;
  column: string;
  data_type: string;
  comment: string;
  source: string;
  rules: string[];
  primary_key?: boolean;
  skip_reason?: string | null;
}

export interface SemanticAuditProgress {
  phase: string;
  current: number;
  total: number;
  percent: number;
  detail: string | null;
}

export async function semanticAuditProgress(): Promise<SemanticAuditProgress | null> {
  return invoke<SemanticAuditProgress | null>(commands.semanticAuditProgress);
}

export async function semanticAuditCancel(): Promise<boolean> {
  return invoke<boolean>(commands.semanticAuditCancel);
}

export async function restartApp(): Promise<void> {
  return invoke<void>(commands.appRestart);
}

export async function semanticFields(
  projectRoot: string,
  connectionId?: string | null,
): Promise<SemanticFieldPreview[]> {
  return invoke<SemanticFieldPreview[]>(commands.semanticFields, {
    input: { project_root: projectRoot, connection_id: connectionId ?? null },
  });
}

export async function semanticAudit(
  form: ConnectionForm,
  connectionId?: string | null,
  options: SemanticAuditOptions = {},
): Promise<SemanticAuditResult> {
  const args = scanArgs(form, connectionId);
  const tables =
    options.tables && options.tables.length > 0 ? options.tables : undefined;
  const fields =
    options.fields && options.fields.length > 0 ? options.fields : undefined;
  return invoke<SemanticAuditResult>(commands.semanticAudit, {
    input: {
      ...args.input,
      sample_rows: options.sampleRows ?? 200,
      max_tables: options.maxTables ?? 30,
      concurrency: options.concurrency ?? 1,
      timeout_seconds: options.timeoutSeconds ?? 30,
      batch_columns: options.batchColumns ?? 60,
      pause_ms: options.pauseMs ?? 0,
      ...(tables ? { tables } : {}),
      ...(fields ? { fields } : {}),
    },
  });
}

export interface SemanticChecklistText {
  markdown: string;
  csv: string;
  ai_prompt: string;
  directory: string;
  markdown_path: string;
  csv_path: string;
}

export async function semanticChecklistText(projectRoot: string): Promise<SemanticChecklistText> {
  return invoke<SemanticChecklistText>(commands.semanticChecklistText, {
    input: { project_root: projectRoot },
  });
}

export interface RunLogView {
  path: string;
  dir: string;
  text: string;
  lines: number;
}

export async function runLogTail(limit = 300): Promise<RunLogView> {
  return invoke<RunLogView>(commands.runLogTail, { input: { limit } });
}

export interface PathCheckView {
  exists: boolean;
  is_dir: boolean;
  writable: boolean;
}

export async function pathCheck(path: string): Promise<PathCheckView> {
  return invoke<PathCheckView>(commands.pathCheck, { input: { path } });
}

export async function semanticSampleFields(
  form: ConnectionForm,
  connectionId: string | null | undefined,
  fields: { table: string; column: string }[],
  sampleRows = 200,
): Promise<SemanticCheckRow[]> {
  const args = scanArgs(form, connectionId);
  return invoke<SemanticCheckRow[]>(commands.semanticSampleFields, {
    input: {
      ...args.input,
      sample_rows: sampleRows,
      fields,
    },
  });
}

export async function semanticReport(projectRoot: string): Promise<SemanticAuditView | null> {
  return invoke<SemanticAuditView | null>(commands.semanticReport, {
    input: { project_root: projectRoot },
  });
}

export async function semanticResolve(input: {
  project_root: string;
  table: string;
  column: string;
  action: "confirmed" | "ignored";
  note?: string | null;
  actor?: string | null;
}): Promise<SemanticAuditView> {
  return invoke<SemanticAuditView>(commands.semanticResolve, { input });
}

export async function semanticReopen(input: {
  project_root: string;
  table: string;
  column: string;
}): Promise<SemanticAuditView> {
  return invoke<SemanticAuditView>(commands.semanticReopen, { input });
}

export interface SemanticFieldKey {
  table: string;
  column: string;
}

export async function semanticResolveBatch(input: {
  project_root: string;
  items: SemanticFieldKey[];
  action: "confirmed" | "ignored";
  note?: string | null;
  actor?: string | null;
}): Promise<SemanticAuditView> {
  return invoke<SemanticAuditView>(commands.semanticResolveBatch, {
    input: { note: null, actor: null, ...input },
  });
}

export async function semanticReopenBatch(input: {
  project_root: string;
  items: SemanticFieldKey[];
}): Promise<SemanticAuditView> {
  return invoke<SemanticAuditView>(commands.semanticReopenBatch, { input });
}

export async function savedSqlRename(
  projectRoot: string,
  path: string,
  name: string,
): Promise<SavedSqlEntry> {
  return invoke<SavedSqlEntry>("saved_sql_rename", {
    input: { project_root: projectRoot, path, name },
  });
}

export async function savedSqlDelete(
  projectRoot: string,
  path: string,
): Promise<boolean> {
  return invoke<boolean>("saved_sql_delete", {
    input: { project_root: projectRoot, path },
  });
}