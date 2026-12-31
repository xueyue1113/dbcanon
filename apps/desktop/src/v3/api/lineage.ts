import { invoke } from "../../tauri";

export type LineageFileKind = "sql" | "excel" | "csv" | "markdown" | "text" | "unsupported";

export type LineageNodeKind = "table" | "view" | "dataset" | "file" | "report" | "job" | "custom";

export type LineageFieldOrigin = "parsed" | "declared" | "unknown";

export type LineageRelationType =
  | "read"
  | "write"
  | "field_mapping"
  | "rename"
  | "transform"
  | "aggregate"
  | "join"
  | "document_reference"
  | "other";

export type LineageTransformType = "passthrough" | "rename" | "transform" | "aggregate" | "unknown";

export type LineageEvidenceType =
  | "parser_ast"
  | "formula_reference"
  | "explicit_mapping"
  | "document_reference"
  | "ai_inference"
  | "human_verified"
  | "runtime_observation";

export type LineageVerificationStatus =
  | "parsed"
  | "inferred"
  | "review_required"
  | "accepted"
  | "rejected"
  | "superseded";

export type LineageConfidenceLevel = "high" | "medium" | "low";

export type LineageIssueSeverity = "info" | "warning" | "error";

export type LineageGraphStatus = "draft" | "saved";

export type LineageStaleChange = "changed" | "missing";

export type LineageReviewAction = "accept" | "reject" | "reopen";

export interface LineageFileRef {
  file_id: string;
  name: string;
  sha256: string;
  chars: number;
  kind: LineageFileKind;
  parser: string;
}

export interface LineageField {
  id: string;
  name: string;
  data_type: string | null;
  description: string | null;
  origin: LineageFieldOrigin;
}

export interface EvidenceRef {
  file_id: string;
  file_version: string;
  start_line: number;
  end_line: number;
  quote: string;
}

export interface LineageNode {
  id: string;
  kind: LineageNodeKind;
  name: string;
  display_name: string | null;
  schema: string | null;
  description: string | null;
  fields: LineageField[];
  evidence_refs: EvidenceRef[];
}

export interface LineageEdge {
  id: string;
  source_node_id: string;
  target_node_id: string;
  source_field_id: string | null;
  target_field_id: string | null;
  relation_type: LineageRelationType;
  transform_type: LineageTransformType | null;
  expression: string | null;
  evidence_type: LineageEvidenceType;
  evidence_refs: EvidenceRef[];
  source_expression: string | null;
  parser_name: string | null;
  parser_version: string | null;
  ai_model: string | null;
  analysis_run_id: string;
  verification_status: LineageVerificationStatus;
  inference_reason: string | null;
  confidence_level: LineageConfidenceLevel;
  created_at: string;
  reviewed_by: string | null;
  reviewed_at: string | null;
  review_note: string | null;
}

export interface LineageIssue {
  id: string;
  severity: LineageIssueSeverity;
  code: string;
  message: string;
  file_id: string | null;
  line: number | null;
  edge_id: string | null;
}

export interface QualityReport {
  files_total: number;
  files_parsed: number;
  files_unparsed: number;
  edges_parsed: number;
  edges_inferred: number;
  edges_review_required: number;
  edges_rejected: number;
  issues_count: number;
  conflicts: number;
  ambiguities: number;
  coverage_note: string;
}

export interface LineageGraph {
  schema_version: string;
  id: string;
  name: string;
  created_at: string;
  updated_at: string;
  analysis_run_id: string;
  files: LineageFileRef[];
  nodes: LineageNode[];
  edges: LineageEdge[];
  issues: LineageIssue[];
  quality: QualityReport;
  status: LineageGraphStatus;
  kb_ref: string | null;
}

export interface LineageIndexFile {
  name: string;
  sha256: string;
  kind: LineageFileKind;
}

export interface LineageIndexEntry {
  id: string;
  name: string;
  created_at: string;
  updated_at: string;
  status: LineageGraphStatus;
  files: LineageIndexFile[];
  node_count: number;
  edge_count: number;
  issue_count: number;
  edges_parsed: number;
  edges_inferred: number;
  edges_review_required: number;
  coverage_note: string;
  previous_id?: string | null;
}

export interface LineageFileChange {
  name: string;
  recorded_sha256: string;
  current_sha256: string | null;
  change: LineageStaleChange;
}

export interface LineageStaleInfo {
  id: string;
  name: string;
  stale: boolean;
  changed_files: LineageFileChange[];
  checked_at: string;
}

export interface LineageFileInput {
  name: string;
  content: string;
}

export interface NormalizedColumnMappingView {
  source_table: string;
  source_column?: string | null;
  target_column?: string | null;
  transform_type?: string | null;
  expression?: string | null;
}

export interface NormalizedLineageTaskView {
  task_name: string;
  target_table: string;
  target_kind: string;
  cleaned_sql?: string | null;
  source_tables: string[];
  column_mappings: NormalizedColumnMappingView[];
  evidence_file: string;
  evidence_quote: string;
  notes: string;
  confidence?: number | null;
}

export interface LineageAnalyzeInput {
  project_root: string;
  files: LineageFileInput[];
  dialect?: string | null;
  use_ai?: boolean;
  custom_format_hint?: string;
  ai_first?: boolean;
}

export interface LineageAnalyzeView {
  graph: LineageGraph;
  ai_used: boolean;
  ai_error: string | null;
  ai_prompt_version: string | null;
  detected_format?: string | null;
  ai_cleaning_summary?: string | null;
  normalized_tasks?: NormalizedLineageTaskView[];
  ai_batch_total?: number | null;
  ai_batch_succeeded?: number | null;
  ai_batch_fallback?: number | null;
  ai_dropped_segments?: number | null;
}

export interface LineageSaveInput {
  project_root: string;
  name: string;
  graph: LineageGraph;
}

export interface LineageReviewInput {
  project_root: string;
  id: string;
  edge_id: string;
  action: LineageReviewAction;
  actor: string;
  note?: string | null;
  source_field?: string | null;
  target_field?: string | null;
  expression?: string | null;
}

export interface LineageBatchReviewInput {
  project_root: string;
  graph_id: string;
  edge_ids: string[];
  decision: "accept" | "reject";
  note?: string;
}

export interface LineageBatchReviewResult {
  graph: LineageGraph;
  updated_count: number;
}

export interface LineageCatalogSqlSummary {
  view_count: number;
  routine_count: number;
  total: number;
}

export function lineageCatalogSqlCount(project_root: string): Promise<LineageCatalogSqlSummary> {
  return invoke<LineageCatalogSqlSummary>("lineage_catalog_sql_count", { input: { project_root } });
}

export function lineageAutoFromCatalog(
  project_root: string,
  dialect?: string | null,
  use_ai?: boolean,
): Promise<LineageAnalyzeView> {
  return invoke<LineageAnalyzeView>("lineage_auto_from_catalog", {
    input: { project_root, dialect: dialect ?? null, use_ai: use_ai === true },
  });
}

export function lineageAnalyze(input: LineageAnalyzeInput): Promise<LineageAnalyzeView> {
  return invoke<LineageAnalyzeView>("lineage_analyze", { input });
}

export function lineageSave(input: LineageSaveInput): Promise<LineageIndexEntry> {
  return invoke<LineageIndexEntry>("lineage_save", { input });
}

export function lineageList(input: { project_root: string }): Promise<LineageIndexEntry[]> {
  return invoke<LineageIndexEntry[]>("lineage_list", { input });
}

export function lineageGet(input: { project_root: string; id: string }): Promise<LineageGraph> {
  return invoke<LineageGraph>("lineage_get", { input });
}

export function lineageDelete(input: { project_root: string; id: string }): Promise<boolean> {
  return invoke<boolean>("lineage_delete", { input });
}

export function lineageReview(input: LineageReviewInput): Promise<LineageGraph> {
  return invoke<LineageGraph>("lineage_review", { input });
}

export function lineageBatchReview(input: LineageBatchReviewInput): Promise<LineageBatchReviewResult> {
  return invoke<LineageBatchReviewResult>("lineage_batch_review", { input });
}

export function lineageSearch(input: { project_root: string; query: string }): Promise<LineageIndexEntry[]> {
  return invoke<LineageIndexEntry[]>("lineage_search", { input });
}

export function lineageStaleness(input: { project_root: string }): Promise<LineageStaleInfo[]> {
  return invoke<LineageStaleInfo[]>("lineage_staleness", { input });
}

export interface DomainClusterSummary {
  domain: string;
  table_count: number;
  inbound_edges: number;
  outbound_edges: number;
  sample_tables: string[];
}

export interface DomainFlowEdge {
  from_domain: string;
  to_domain: string;
  edge_count: number;
  sample_edges: string[];
}

export type WarehouseLayer = "ods" | "dim" | "dwd" | "dws" | "ads" | "view" | "other";
export type RiskTier = "low" | "medium" | "high" | "critical";

export interface LayerDistributionItem {
  layer: WarehouseLayer;
  table_count: number;
  inbound_edges: number;
  outbound_edges: number;
}

export interface LayerViolation {
  source: string;
  source_layer: WarehouseLayer;
  target: string;
  target_layer: WarehouseLayer;
  relation: string;
}

export interface PiiPropagationAlert {
  target_table: string;
  target_layer: WarehouseLayer;
  target_security_level: string;
  inherited_level: string;
  source_tables: string[];
  sample_columns: string[];
  min_hops: number;
}

export interface ArchitectureHealth {
  orphan_count: number;
  dead_end_count: number;
  cycle_count: number;
  cycle_node_count: number;
  reverse_layer_count: number;
  pii_unclassified_downstream_count: number;
  sample_orphans?: string[];
  sample_cycles?: string[][];
  sample_reverse_layers?: LayerViolation[];
}

export interface HubTableRank {
  table: string;
  domain: string;
  kind: string;
  comment: string | null;
  upstream_count: number;
  downstream_count: number;
  blast_radius: number;
  layer?: WarehouseLayer;
  risk_tier?: RiskTier;
  has_pii_risk?: boolean;
}

export interface CatalogLineageOverview {
  total_tables: number;
  total_edges: number;
  is_large_catalog: boolean;
  recommended_mode: string;
  domains: DomainClusterSummary[];
  domain_flows: DomainFlowEdge[];
  hub_tables: HubTableRank[];
  layer_distribution?: LayerDistributionItem[];
  health?: ArchitectureHealth;
  pii_propagation_alerts?: PiiPropagationAlert[];
}

export interface EgoLineageResult {
  focus_table: string;
  matched_nodes: number;
  rendered_nodes: number;
  truncated_nodes: number;
  truncated_edges: number;
  max_depth: number;
  max_nodes: number;
  graph: LineageGraph;
  focus_layer?: WarehouseLayer;
  risk_tier?: RiskTier;
  pii_alerts?: PiiPropagationAlert[];
  reverse_layer_violations?: LayerViolation[];
  impact_brief_markdown?: string;
}

export function lineageCatalogOverview(project_root: string): Promise<CatalogLineageOverview> {
  return invoke<CatalogLineageOverview>("lineage_catalog_overview", { input: { project_root } });
}

export function lineageEgoGraph(input: {
  project_root: string;
  focus_table: string;
  direction?: "both" | "upstream" | "downstream";
  max_depth?: number;
  max_nodes?: number;
}): Promise<EgoLineageResult> {
  return invoke<EgoLineageResult>("lineage_ego_graph", { input });
}

export function lineageExportFile(input: {
  project_root: string;
  file_name: string;
  content: string;
}): Promise<string> {
  return invoke<string>("lineage_export_file", { input });
}

export interface LineageAiRepairInput {
  project_root: string;
  graph_id: string;
  file_id: string;
  sql_text: string;
}

export interface LineageAiRepairCandidate {
  edge: LineageEdge;
  change_kind: "added" | "modified";
  diff_summary: string;
}

export interface LineageAiRepairResult {
  file_id: string;
  candidates: LineageAiRepairCandidate[];
  quarantined_count: number;
  summary: string;
  prompt_version: string | null;
}

export function lineageAiRepairScript(input: LineageAiRepairInput): Promise<LineageAiRepairResult> {
  return invoke<LineageAiRepairResult>("lineage_ai_repair_script", { input });
}

export interface ColumnImpactNode {
  table: string;
  column: string;
  layer: string;
  hops: number;
  path: string[];
  file_name: string | null;
  line: number | null;
  sensitive_propagation: boolean;
}

export interface ColumnImpactReport {
  source_table: string;
  source_column: string;
  max_depth: number;
  impacted: ColumnImpactNode[];
  dws_ads_count: number;
  sensitive_count: number;
}

export function lineageColumnImpact(input: {
  project_root: string;
  table: string;
  column: string;
  max_depth?: number;
}): Promise<ColumnImpactReport> {
  return invoke<ColumnImpactReport>("lineage_column_impact", { input });
}

export interface LineageCommentSuggestion {
  target_table: string;
  target_column: string;
  suggested_meaning: string;
  source_table: string;
  source_column: string;
  confidence: string;
  path: string[];
}

export interface LineageSensitivitySuggestion {
  target_table: string;
  target_column: string | null;
  current_level: string;
  suggested_level: string;
  propagate_pii: boolean;
  source_table: string;
  source_column: string | null;
  path: string[];
}

export interface LineageTableProfile {
  table: string;
  layer: string;
  upstream_count: number;
  downstream_count: number;
  dws_ads_downstream_count: number;
  role: string;
}

export interface LineageFeedbackPlan {
  comment_suggestions: LineageCommentSuggestion[];
  sensitivity_suggestions: LineageSensitivitySuggestion[];
  table_profiles: LineageTableProfile[];
  summary: string;
}

export interface LineageFeedbackPreviewInput {
  project_root: string;
  table?: string;
}

export interface LineageFeedbackApplyInput {
  project_root: string;
  apply_comments: boolean;
  apply_sensitivity: boolean;
  overwrite_comments?: boolean;
  actor?: string;
}

export interface FeedbackApplyResult {
  applied_comments: number;
  skipped_comments: number;
  applied_sensitivity: number;
  skipped_sensitivity: number;
}

export interface TableQualityProbePlanInput {
  project_root: string;
  table: string;
  dialect?: string;
  sample_limit?: number;
  max_columns?: number;
}

export interface TableProbeSqlPlan {
  dialect: string;
  table: string;
  sample_limit: number;
  freshness_column: string | null;
  pk_columns: string[];
  sql: string;
}

export interface ColumnQualityMetric {
  column: string;
  null_count: number;
  null_rate: number;
  distinct_count: number;
  distinct_ratio: number;
  health: "healthy" | "warning" | "critical";
}

export interface TableQualityProbeReport {
  table: string;
  sampled_rows: number;
  freshness_column: string | null;
  latest_freshness: string | null;
  pk_duplicate_count: number | null;
  columns: ColumnQualityMetric[];
  health: "healthy" | "warning" | "critical";
  warnings: string[];
}

export interface TableQualityProbeRunInput {
  project_root: string;
  connection_id: string;
  table: string;
  sample_limit?: number;
  max_columns?: number;
}

export function lineageFeedbackPreview(
  input: LineageFeedbackPreviewInput,
): Promise<LineageFeedbackPlan> {
  return invoke<LineageFeedbackPlan>("lineage_feedback_preview", { input });
}

export function lineageFeedbackApply(
  input: LineageFeedbackApplyInput,
): Promise<FeedbackApplyResult> {
  return invoke<FeedbackApplyResult>("lineage_feedback_apply", { input });
}

export function tableQualityProbePlan(
  input: TableQualityProbePlanInput,
): Promise<TableProbeSqlPlan> {
  return invoke<TableProbeSqlPlan>("table_quality_probe_plan", { input });
}

export function tableQualityProbeRun(
  input: TableQualityProbeRunInput,
): Promise<TableQualityProbeReport> {
  return invoke<TableQualityProbeReport>("table_quality_probe_run", { input });
}

export interface LineageProgressEvent {
  phase: "preparing" | "ai_cleaning" | "ast_merging" | "catalog_align" | "done" | "fallback" | string;
  current_batch: number;
  total_batches: number;
  total_files: number;
  processed_files: number;
  cleaned_tasks: number;
  percent: number;
  elapsed_ms: number;
  message: string;
}

export interface LineageCleaningRuleItem {
  id: string;
  name: string;
  hint: string;
  updated_at?: string;
}

export interface LineageCleaningRulesStore {
  active_rule_id: string | null;
  last_hint: string;
  rules: LineageCleaningRuleItem[];
}

export interface LineageCleaningRulesSaveInput {
  project_root: string;
  active_rule_id: string | null;
  last_hint: string;
  rules: LineageCleaningRuleItem[];
}

export function lineageCleaningRulesGet(
  projectRoot: string,
): Promise<LineageCleaningRulesStore> {
  return invoke<LineageCleaningRulesStore>("lineage_cleaning_rules_get", {
    input: { project_root: projectRoot },
  });
}

export function lineageCleaningRulesSave(
  input: LineageCleaningRulesSaveInput,
): Promise<LineageCleaningRulesStore> {
  return invoke<LineageCleaningRulesStore>("lineage_cleaning_rules_save", { input });
}
