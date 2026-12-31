import { invoke } from "../../tauri";

export interface CatalogColumn {
  table: string;
  schema: string;
  table_kind: string;
  name: string;
  data_type: string;
  nullable: boolean;
  primary_key: boolean;
  unique: boolean;
  source_comment: string | null;
  comment_source: string | null;
  concept_id: string | null;
  concept_name: string | null;
  status: string;
  draft_state: string;
  draft_comment: string | null;
  confirmed_note: string | null;
  meaning: string;
  missing: boolean;
  security_level?: string | null;
  pii_state?: string | null;
  pii_category?: string | null;
  mask_policy?: string;
  note_updated_at?: string | null;
  note_updated_by?: string | null;
}

export interface CatalogTable {
  name: string;
  schema: string;
  kind: string;
  comment: string | null;
  prefix: string;
  column_count: number;
  confirmed_count: number;
  missing_count: number;
  issue_count: number;
  security_level?: string | null;
  owner?: string | null;
  domain?: string | null;
  tags?: string[];
  pii_confirmed_count?: number;
  pii_suspected_count?: number;
}

export interface CatalogCounts {
  tables: number;
  views: number;
  fields: number;
  confirmed_fields: number;
  covered_fields: number;
  coverage_pct: number;
  raw_comment_fields?: number;
  raw_comment_coverage_pct?: number;
  issues: number;
  drafts_pending: number;
}

export interface CatalogOverview {
  ready: boolean;
  message: string;
  db_type: string | null;
  tables: CatalogTable[];
  counts: CatalogCounts;
}

export interface CatalogFieldPage {
  total: number;
  matched: number;
  offset: number;
  limit: number;
  rows: CatalogColumn[];
}

export interface RelatedColumn {
  name: string;
  role: string;
  declared: boolean;
  meaning: string;
}

export interface RelatedTable {
  name: string;
  kind: string;
  shared: string[];
  source: string;
  direction: string;
  columns: RelatedColumn[];
  decision: string;
  strength: number;
}

export interface TableIssue {
  id: string;
  kind: string;
  severity: string;
  summary: string;
}

export interface SqlReference {
  path: string;
  line: number;
  snippet: string;
}

export interface TableDetail {
  table: CatalogTable;
  columns: CatalogColumn[];
  related: RelatedTable[];
  downstream_views: string[];
  downstream_sql: SqlReference[];
  issues: TableIssue[];
  relation_ignored: number;
  table_note?: string | null;
}

export interface TableNoteSaveResult {
  note: string | null;
  updated_at: string | null;
  updated_by: string | null;
}

export function tableNoteSave(input: {
  project_root: string;
  table: string;
  note: string | null;
  actor?: string | null;
}): Promise<TableNoteSaveResult> {
  return invoke<TableNoteSaveResult>("table_note_save", {
    input: {
      project_root: input.project_root,
      table: input.table,
      note: input.note,
      actor: input.actor ?? null,
    },
  });
}

export interface InventoryFile {
  path: string;
  group: string;
  bytes: number;
  preview: string | null;
}

export interface ExportInventory {
  ready: boolean;
  message: string;
  files: InventoryFile[];
}

export interface AnnotationSaveResult {
  note: string | null;
  updated_at?: string | null;
  updated_by?: string | null;
  counts: CatalogCounts;
}

export function annotationSave(input: {
  project_root: string;
  table: string;
  column: string;
  note: string | null;
  actor?: string | null;
}): Promise<AnnotationSaveResult> {
  return invoke<AnnotationSaveResult>("annotation_save", {
    input: {
      project_root: input.project_root,
      table: input.table,
      column: input.column,
      note: input.note,
      actor: input.actor ?? null,
    },
  });
}

export interface ArtifactInfo {
  key: string;
  group: "report" | "knowledge" | "preset";
  path: string;
  relative: string;
  bytes: number;
  exists: boolean;
  preview: string;
}

export interface ExportBundleResult {
  directory: string;
  files: ArtifactInfo[];
}

export type ExportPreset =
  | "html_portal"
  | "kb_wiki"
  | "kb_rag"
  | "kb_feishu_notion"
  | "csv_bundle";

export type ExportAudience = "full" | "business_safe";

export type WikiLinkStyle = "relative" | "wikilink";

export interface ExportInput {
  project_root: string;
  lang?: string;
  keys?: string[];
  prefixes?: string[] | null;
  preset?: ExportPreset;
  audience?: ExportAudience;
  wiki_link_style?: WikiLinkStyle;
}

export interface ExportPrefixGroup {
  prefix: string;
  tables: number;
  fields: number;
}

export function exportPrefixGroups(projectRoot: string): Promise<ExportPrefixGroup[]> {
  return invoke<ExportPrefixGroup[]>("export_prefix_groups", {
    input: { project_root: projectRoot }
  });
}

export function exportStatus(input: ExportInput): Promise<ExportBundleResult> {
  return invoke<ExportBundleResult>("export_status", {
    input: {
      project_root: input.project_root,
      lang: input.lang ?? null,
      keys: input.keys ?? [],
      prefixes: input.prefixes ?? null,
      preset: input.preset ?? "html_portal",
      audience: input.audience ?? "full",
      wiki_link_style: input.wiki_link_style ?? "relative",
    },
  });
}

export function exportBundle(input: ExportInput): Promise<ExportBundleResult> {
  return invoke<ExportBundleResult>("export_bundle", {
    input: {
      project_root: input.project_root,
      lang: input.lang ?? null,
      keys: input.keys ?? [],
      prefixes: input.prefixes ?? null,
      preset: input.preset ?? "html_portal",
      audience: input.audience ?? "full",
      wiki_link_style: input.wiki_link_style ?? "relative",
    },
  });
}

export function exportArtifact(input: {
  project_root: string;
  key: string;
  lang?: string;
  prefixes?: string[] | null;
}): Promise<ArtifactInfo> {
  return invoke<ArtifactInfo>("export_artifact", {
    input: {
      project_root: input.project_root,
      key: input.key,
      lang: input.lang ?? null,
      prefixes: input.prefixes ?? null,
    },
  });
}

export interface RemediationEntry {
  id: string;
  table: string;
  column: string | null;
  kind: string;
  local_text: string;
  suggestion: string;
  issue_kind: string | null;
  fields: string[];
  reason: string | null;
  verified: boolean;
  verified_at: string | null;
}

export interface RemediationPreview {
  items: RemediationEntry[];
  markdown: string;
  sql_draft: string;
  generated_at: string;
  total: number;
  supplement: number;
  resolutions: number;
  cleanup: number;
}

export function remediationPreview(input: ExportInput): Promise<RemediationPreview> {
  return invoke<RemediationPreview>("remediation_preview", {
    input: { project_root: input.project_root, lang: input.lang ?? null, keys: [] },
  });
}

export interface RemediationResolved {
  items: RemediationEntry[];
  markdown: string;
  has_previous: boolean;
  note: string;
}

export function remediationResolved(input: ExportInput): Promise<RemediationResolved> {
  return invoke<RemediationResolved>("remediation_resolved_list", {
    input: { project_root: input.project_root, lang: input.lang ?? null, keys: [] },
  });
}

export function catalogOverview(projectRoot: string): Promise<CatalogOverview> {
  return invoke<CatalogOverview>("catalog_overview", { input: { project_root: projectRoot } });
}

export function catalogFields(input: {
  project_root: string;
  q?: string;
  table?: string | null;
  status?: string | null;
  offset?: number;
  limit?: number;
}): Promise<CatalogFieldPage> {
  return invoke<CatalogFieldPage>("catalog_fields", {
    input: {
      project_root: input.project_root,
      q: input.q ?? "",
      table: input.table ?? null,
      status: input.status ?? null,
      offset: input.offset ?? 0,
      limit: input.limit ?? 60,
    },
  });
}

export function tableDetail(
  projectRoot: string,
  table: string,
  includeIgnored = false,
): Promise<TableDetail> {
  return invoke<TableDetail>("table_detail", {
    input: { project_root: projectRoot, table, include_ignored: includeIgnored },
  });
}

export function relationMark(input: {
  project_root: string;
  table: string;
  other: string;
  status: string;
  include_ignored: boolean;
}): Promise<TableDetail> {
  return invoke<TableDetail>("relation_mark", { input });
}

export function exportInventory(projectRoot: string): Promise<ExportInventory> {
  return invoke<ExportInventory>("export_inventory", { input: { project_root: projectRoot } });
}

export interface AgentEnvView {
  cli_path: string | null;
  cli_version: string | null;
  cli_source?: "bundled" | "env" | "path" | "missing";
  app_version?: string;
  cli_in_path?: boolean;
  bundled_available?: boolean;
  project_root: string;
  hint: string;
}

export interface AgentInstallPathResult {
  ok: boolean;
  cli_path: string;
  added_dir: string;
  already_present: boolean;
  message: string;
}

export function agentInstallCliPath(): Promise<AgentInstallPathResult> {
  return invoke<AgentInstallPathResult>("agent_install_cli_path");
}

export function agentEnv(input: { project_root: string; target?: string; allow_readonly_query: boolean }): Promise<AgentEnvView> {
  return invoke<AgentEnvView>("agent_env", {
    input: {
      project_root: input.project_root,
      target: input.target ?? null,
      allow_readonly_query: input.allow_readonly_query,
    },
  });
}

export interface AgentConfigView {
  target: string;
  format: string;
  suggested_path: string;
  content: string;
  command: string;
  note: string;
  writable: boolean;
  written_path: string | null;
  merged?: boolean;
}

export function agentConfig(input: {
  project_root: string;
  target: string;
  allow_readonly_query: boolean;
  write?: boolean;
}): Promise<AgentConfigView> {
  return invoke<AgentConfigView>("agent_config", {
    input: {
      project_root: input.project_root,
      target: input.target,
      allow_readonly_query: input.allow_readonly_query,
      write: input.write ?? false,
    },
  });
}

export interface AgentVerifyMcpView {
  ok: boolean;
  cli_path: string | null;
  cli_version: string | null;
  cli_source: string;
  tool_count: number;
  resource_count: number;
  prompt_count: number;
  table_count: number;
  lineage_graph_count: number;
  cleaning_rule_count: number;
  saved_sql_count: number;
  open_ai_request_count: number;
  waiver_count: number;
  patrol_run_count: number;
  semantic_mismatch_count: number;
  warnings: string[];
  error: string | null;
}

export function agentVerifyMcp(input: {
  project_root: string;
  target?: string | null;
  allow_readonly_query: boolean;
}): Promise<AgentVerifyMcpView> {
  return invoke<AgentVerifyMcpView>("agent_verify_mcp", {
    input: {
      project_root: input.project_root,
      target: input.target ?? null,
      allow_readonly_query: input.allow_readonly_query,
    },
  });
}

export interface WorkspaceFingerprintView {
  fingerprint: string;
  areas: string[];
  open_ai_requests: number;
  saved_sql_count: number;
  lineage_graph_count: number;
}

export function workspaceFingerprint(input: {
  project_root: string;
}): Promise<WorkspaceFingerprintView> {
  return invoke<WorkspaceFingerprintView>("workspace_fingerprint", {
    input: {
      project_root: input.project_root,
    },
  });
}

export function openUrl(url: string): Promise<void> {
  return invoke<void>("open_url", { input: { url } });
}

export interface ConnectionMetaView {
  connection_id: string;
  color: string;
  group: string;
  schemas: string[];
  excluded_tables: string[];
}

export function connectionMetaList(): Promise<ConnectionMetaView[]> {
  return invoke<ConnectionMetaView[]>("connection_meta_list", {});
}

export function connectionMetaSave(input: {
  connection_id: string;
  color: string;
  group: string;
  schemas: string[];
  excluded_tables: string[];
}): Promise<ConnectionMetaView> {
  return invoke<ConnectionMetaView>("connection_meta_save", { input });
}

export function cancelRunningTask(taskId: string): Promise<boolean> {
  return invoke<boolean>("cancel_running_task", { taskId });
}

export interface DemoWorkspaceView {
  project_root: string;
  connection_id: string;
  connection_name: string;
  db_path: string;
  table_count: number;
  saved_sql_count: number;
  lineage_graph_count: number;
  metric_count: number;
  open_ai_requests: number;
}

export function demoWorkspaceInit(input?: {
  target_dir?: string | null;
}): Promise<DemoWorkspaceView> {
  return invoke<DemoWorkspaceView>("demo_workspace_init", {
    input: { target_dir: input?.target_dir ?? null },
  });
}

export interface StaticPortalResultView {
  path: string;
  bytes: number;
  table_count: number;
  column_count: number;
  lineage_edges: number;
  metric_count: number;
  glossary_count: number;
  saved_sql_count: number;
  has_query_heat: boolean;
}

export function exportStaticPortal(input: {
  project_root: string;
  out_path?: string | null;
}): Promise<StaticPortalResultView> {
  return invoke<StaticPortalResultView>("export_static_portal", {
    input: {
      project_root: input.project_root,
      out_path: input.out_path ?? null,
    },
  });
}

export interface QueryHeatTableView {
  table: string;
  query_count: number;
  select_count: number;
  write_count: number;
  join_count: number;
  heat_score: number;
  tier: string;
  last_seen?: string | null;
}

export interface QueryHeatJoinView {
  left_table: string;
  right_table: string;
  join_columns: string[];
  frequency: number;
}

export interface QueryHeatLineageEdgeView {
  source_table: string;
  target_table: string;
  frequency: number;
}

export interface QueryHeatReportView {
  generated_at: string;
  source_format: string;
  total_queries_parsed: number;
  hot_count: number;
  warm_count: number;
  cold_count: number;
  zombie_count: number;
  tables: QueryHeatTableView[];
  frequent_joins: QueryHeatJoinView[];
  inferred_lineage: QueryHeatLineageEdgeView[];
  zombie_tables: string[];
  warnings: string[];
}

export function queryHeatImport(input: {
  project_root: string;
  content: string;
  format?: string | null;
  filename?: string | null;
}): Promise<QueryHeatReportView> {
  return invoke<QueryHeatReportView>("query_heat_import", {
    input: {
      project_root: input.project_root,
      content: input.content,
      format: input.format ?? null,
      filename: input.filename ?? null,
    },
  });
}

export function queryHeatGet(input: {
  project_root: string;
}): Promise<QueryHeatReportView | null> {
  return invoke<QueryHeatReportView | null>("query_heat_get", {
    input: {
      project_root: input.project_root,
    },
  });
}

export interface CompiledMetricSqlView {
  metric_name: string;
  display_name: string;
  sql: string;
  source_tables: string[];
  dimensions: string[];
  formula: string;
  grain?: string | null;
  warnings: string[];
}

export function metricCompileSql(input: {
  project_root: string;
  metric: string;
  dimensions?: string[];
  date_from?: string | null;
  date_to?: string | null;
  limit?: number | null;
  dialect?: string | null;
}): Promise<CompiledMetricSqlView> {
  return invoke<CompiledMetricSqlView>("metric_compile_sql", {
    input: {
      project_root: input.project_root,
      metric: input.metric,
      dimensions: input.dimensions ?? [],
      date_from: input.date_from ?? null,
      date_to: input.date_to ?? null,
      limit: input.limit ?? null,
      dialect: input.dialect ?? null,
    },
  });
}

export interface GoldenEvalCaseView {
  id: string;
  question: string;
  source: string;
  expected_tables: string[];
  baseline_hits: string[];
  dbcanon_hits: string[];
  baseline_recall: number;
  dbcanon_recall: number;
  synonym_boosted: boolean;
  passed: boolean;
}

export interface GoldenEvalReportView {
  generated_at: string;
  total_cases: number;
  passed_cases: number;
  baseline_avg_recall: number;
  dbcanon_avg_recall: number;
  recall_gain_pct: number;
  governance_readiness_score: number;
  overall_score: number;
  cases: GoldenEvalCaseView[];
  summary: string;
}

export function evalGoldenRun(input: {
  project_root: string;
}): Promise<GoldenEvalReportView> {
  return invoke<GoldenEvalReportView>("eval_golden_run", {
    input: {
      project_root: input.project_root,
    },
  });
}

export interface CatalogIndexStatusView {
  ready: boolean;
  index_path: string;
  table_count: number;
  column_count: number;
  build_ms: number;
  cached: boolean;
  bytes: number;
}

export function catalogIndexStatus(input: {
  project_root: string;
  rebuild?: boolean;
}): Promise<CatalogIndexStatusView> {
  return invoke<CatalogIndexStatusView>("catalog_index_status", {
    input: {
      project_root: input.project_root,
      rebuild: Boolean(input.rebuild),
    },
  });
}

export interface CatalogIndexHitView {
  entity_type: string;
  table_name: string;
  column_name: string | null;
  data_type: string | null;
  comment: string | null;
  note: string | null;
  rank: number;
}

export interface CatalogFtsSearchResultView {
  hits: CatalogIndexHitView[];
  elapsed_ms: number;
  indexed: boolean;
}

export function catalogFtsSearch(input: {
  project_root: string;
  query: string;
  limit?: number;
}): Promise<CatalogFtsSearchResultView> {
  return invoke<CatalogFtsSearchResultView>("catalog_fts_search", {
    input: {
      project_root: input.project_root,
      query: input.query,
      limit: input.limit ?? 24,
    },
  });
}
