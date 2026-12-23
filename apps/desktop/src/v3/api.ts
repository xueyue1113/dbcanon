import { invoke } from "../tauri";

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

export interface TableGovernanceResult {
  security_level?: string | null;
  owner?: string | null;
  domain?: string | null;
  tags?: string[];
}

export interface EffectiveColumnGovernanceResult {
  security_level?: string | null;
  pii_state?: string | null;
  pii_category?: string | null;
  mask_policy: string;
  owner?: string | null;
  domain?: string | null;
}

export function governanceSaveTable(input: {
  project_root: string;
  table: string;
  security_level: string | null;
  owner: string | null;
  domain: string | null;
  tags: string[];
}): Promise<TableGovernanceResult> {
  return invoke<TableGovernanceResult>("governance_save_table", { input });
}

export function governanceSaveColumn(input: {
  project_root: string;
  table: string;
  column: string;
  security_level: string | null;
  pii_state: string | null;
  pii_category: string | null;
  mask_policy: string | null;
  reviewed_by?: string | null;
}): Promise<EffectiveColumnGovernanceResult> {
  return invoke<EffectiveColumnGovernanceResult>("governance_save_column", { input });
}

export interface ArtifactInfo {
  key: string;
  group: "report" | "knowledge";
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

export interface ExportInput {
  project_root: string;
  lang?: string;
  keys?: string[];
  prefixes?: string[] | null;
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

export type AiErrorCode =
  | "canceled"
  | "unauthorized"
  | "forbidden"
  | "not_found"
  | "rate_limited"
  | "timeout"
  | "network"
  | "bad_response"
  | "rejected"
  | "not_configured"
  | "invalid_input"
  | "feature_disabled"
  | "request_failed"
  | "internal";

export interface AiErrorPayload {
  code: AiErrorCode;
  message: string;
  hint_key: string;
}

export function parseAiError(reason: unknown): AiErrorPayload | null {
  const raw =
    typeof reason === "string" ? reason : reason instanceof Error ? reason.message : "";
  const text = raw.trim();
  if (!text.startsWith("{")) {
    return null;
  }
  try {
    const parsed = JSON.parse(text) as Partial<AiErrorPayload>;
    if (typeof parsed.code !== "string" || typeof parsed.message !== "string") {
      return null;
    }
    return {
      code: parsed.code as AiErrorCode,
      message: parsed.message,
      hint_key: typeof parsed.hint_key === "string" ? parsed.hint_key : "",
    };
  } catch {
    return null;
  }
}

export interface AiConfigView {
  feature_enabled: boolean;
  kind: string;
  base_url: string | null;
  model: string | null;
  has_key: boolean;
  key_hint: string;
  lineage_enabled: boolean;
  config_warning: string | null;
}

export function aiConfigGet(): Promise<AiConfigView> {
  return invoke<AiConfigView>("ai_config_get", {});
}

export function aiConfigSave(input: {
  kind: string;
  base_url: string | null;
  model: string | null;
  api_key: string | null;
  lineage_enabled: boolean;
}): Promise<AiConfigView> {
  return invoke<AiConfigView>("ai_config_save", { input });
}

export interface AiProbeView {
  ok: boolean;
  provider: string;
  model: string;
  latency_ms: number;
  reply: string;
}

export interface AiModelsView {
  models: string[];
  provider: string;
}

export function aiModels(): Promise<AiModelsView> {
  return invoke<AiModelsView>("ai_models", {});
}

export function aiModelsDraft(input: AiProbeDraftInput): Promise<AiModelsView> {
  return invoke<AiModelsView>("ai_models_draft", { input });
}

export function aiProbe(): Promise<AiProbeView> {
  return invoke<AiProbeView>("ai_probe", {});
}

export interface AiProbeDraftInput {
  kind: string;
  base_url: string | null;
  model: string | null;
  api_key: string | null;
}

export function aiProbeDraft(input: AiProbeDraftInput): Promise<AiProbeView> {
  return invoke<AiProbeView>("ai_probe_draft", { input });
}

export interface LineageEdgeView {
  source: string;
  target: string;
  relation: string;
  evidence: string;
  confidence: number | null;
  note: string;
}

export interface LineageNodeView {
  name: string;
  role: string;
  note: string;
}

export interface LineageFileView {
  name: string;
  chars: number;
  truncated: boolean;
}

export interface AiLineageView {
  summary: string;
  edges: LineageEdgeView[];
  nodes: LineageNodeView[];
  warnings: string[];
  files: LineageFileView[];
  truncated: boolean;
  provider: string;
  model: string;
}

export function aiLineageAnalyze(input: {
  files: { name: string; content: string }[];
}): Promise<AiLineageView> {
  return invoke<AiLineageView>("ai_lineage_analyze", { input });
}

export interface AiExplainView {
  explanation: string;
  suggested_action: string;
  confidence: number | null;
  provider: string;
  model: string;
}

export function aiExplainIssue(input: {
  project_root: string;
  field_name: string;
  kind?: string | null;
  severity?: string | null;
  issue_id?: string | null;
}): Promise<AiExplainView> {
  return invoke<AiExplainView>("ai_explain_issue", {
    input: {
      project_root: input.project_root,
      field_name: input.field_name,
      kind: input.kind ?? null,
      severity: input.severity ?? null,
      issue_id: input.issue_id ?? null,
    },
  });
}

export interface AiDraftView {
  table: string;
  column: string;
  comment: string;
  basis: string;
  confidence: number | null;
  status: string;
}

export interface AiDraftResult {
  drafts: AiDraftView[];
  skipped: number;
  provider: string;
  model: string;
  requested: number;
}

export function aiDraftComments(input: {
  project_root: string;
  table?: string | null;
  limit?: number;
}): Promise<AiDraftResult> {
  return invoke<AiDraftResult>("ai_draft_comments", {
    input: { project_root: input.project_root, table: input.table ?? null, limit: input.limit ?? 20 },
  });
}

export interface AiAcceptView {
  note: string;
  table: string;
  column: string;
}

export function aiDraftAccept(input: {
  project_root: string;
  table: string;
  column: string;
}): Promise<AiAcceptView> {
  return invoke<AiAcceptView>("ai_draft_accept", { input });
}

export interface AiAcceptBatchView {
  accepted: number;
  skipped: number;
  tables: string[];
}

export function aiDraftAcceptBatch(input: {
  project_root: string;
  table?: string | null;
  limit?: number;
}): Promise<AiAcceptBatchView> {
  return invoke<AiAcceptBatchView>("ai_draft_accept_batch", { input });
}

export function aiDraftReject(input: { project_root: string; table: string; column: string }): Promise<number> {
  return invoke<number>("ai_draft_reject", { input });
}

export interface TriggerPolicyView {
  send_on_new_issues: boolean;
  send_on_structural_changes: boolean;
  send_on_first_run: boolean;
}

export interface PatrolView {
  enabled: boolean;
  interval_hours: number;
  retain: number;
  archive_dir: string;
  git_commit: boolean;
  git_template: string;
  policy: TriggerPolicyView;
  entries: number;
  latest_at: string | null;
  next_run_at: string | null;
}

export function patrolConfigGet(projectRoot: string): Promise<PatrolView> {
  return invoke<PatrolView>("patrol_config_get", { input: { project_root: projectRoot, lang: null } });
}

export function patrolConfigSave(input: {
  project_root: string;
  enabled: boolean;
  interval_hours: number;
  retain: number;
  archive_dir: string | null;
  git_commit: boolean;
  git_template: string | null;
  policy: TriggerPolicyView;
}): Promise<PatrolView> {
  return invoke<PatrolView>("patrol_config_save", { input });
}

export interface DownstreamImpactView {
  source_table: string;
  affected_table: string;
  layer: string;
  hops: number;
  path: string[];
}

export interface ArchiveEntryView {
  id: string;
  created_at: string;
  starred: boolean;
  table_count: number;
  column_count: number;
  issue_count: number;
  issue_ids: string[];
  change_total: number;
  downstream_impact?: DownstreamImpactView[];
}

export interface PatrolRunResultView {
  entry: ArchiveEntryView;
  new_issues: number;
  structural_changes: number;
  change_total: number;
  pruned: string[];
  git: string;
  git_committed: boolean;
  notify_decision: string;
  notify_channels: string[];
  first_run: boolean;
}

export function patrolRunNow(input: { project_root: string; lang?: string }): Promise<PatrolRunResultView> {
  return invoke<PatrolRunResultView>("patrol_run_now", {
    input: { project_root: input.project_root, lang: input.lang ?? null },
  });
}

export interface PatrolHistoryView {
  archive_dir: string;
  entries: ArchiveEntryView[];
  latest_at: string | null;
  next_run_at: string | null;
}

export function patrolHistoryList(projectRoot: string): Promise<PatrolHistoryView> {
  return invoke<PatrolHistoryView>("patrol_history_list", {
    input: { project_root: projectRoot, lang: null },
  });
}

export interface PatrolDetailView {
  entry: ArchiveEntryView;
  issues_markdown: string;
}

export function patrolEntryDetail(input: { project_root: string; id: string }): Promise<PatrolDetailView> {
  return invoke<PatrolDetailView>("patrol_entry_detail", { input });
}

export interface PatrolDiffView {
  from: string;
  to: string;
  markdown: string;
}

export function patrolDiffEntries(input: {
  project_root: string;
  from: string;
  to: string;
  lang?: string;
}): Promise<PatrolDiffView> {
  return invoke<PatrolDiffView>("patrol_diff_entries", {
    input: { ...input, lang: input.lang ?? null },
  });
}

export function patrolPinEntry(input: { project_root: string; id: string; pinned: boolean }): Promise<PatrolView> {
  return invoke<PatrolView>("patrol_pin_entry", { input });
}

export interface PatrolScriptView {
  file_name: string;
  content: string;
  written_path: string;
}

export function patrolScheduleScript(input: {
  project_root: string;
  os: string;
  cli_path?: string | null;
}): Promise<PatrolScriptView> {
  return invoke<PatrolScriptView>("patrol_schedule_script", {
    input: { project_root: input.project_root, os: input.os, cli_path: input.cli_path ?? null },
  });
}

export interface SmtpView {
  host: string;
  port: number | null;
  security: string;
  username: string | null;
  from: string;
  to: string[];
  has_password: boolean;
}

export interface WebhookView {
  id: string | null;
  kind: string;
  name: string | null;
  url_masked: string;
}

export interface NotifyView {
  smtp: SmtpView | null;
  webhooks: WebhookView[];
  policy: TriggerPolicyView;
  retry: { attempts: number; base_delay_ms: number };
  configured: boolean;
}

export function notifyConfigGet(): Promise<NotifyView> {
  return invoke<NotifyView>("notify_config_get", {});
}

export function notifyConfigSave(input: {
  smtp: {
    host: string;
    port: number | null;
    security: string;
    username: string | null;
    from: string;
    to: string[];
    password: string | null;
    clear: boolean;
  } | null;
  webhooks: { id: string | null; kind: string; name: string | null; url: string | null; remove: boolean }[];
  policy: TriggerPolicyView | null;
}): Promise<NotifyView> {
  return invoke<NotifyView>("notify_config_save", { input });
}

export interface ChannelView {
  channel: string;
  ok: boolean;
  message: string;
}

export interface DispatchView {
  results: ChannelView[];
  all_ok: boolean;
}

export function notifySendTest(lang?: string): Promise<DispatchView> {
  return invoke<DispatchView>("notify_send_test", { input: { lang: lang ?? null } });
}

export interface DigestPreviewView {
  title: string;
  text: string;
  html: string;
  send_decision: string;
  new_issues: number;
  total_issues: number;
  structural_changes: number;
}

export function notifyPreviewDigest(input: { project_root: string; lang?: string }): Promise<DigestPreviewView> {
  return invoke<DigestPreviewView>("notify_preview_digest", {
    input: { project_root: input.project_root, lang: input.lang ?? null },
  });
}

export interface AgentEnvView {
  cli_path: string | null;
  cli_version: string | null;
  project_root: string;
  hint: string;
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
}

export function agentConfig(input: {
  project_root: string;
  target: string;
  allow_readonly_query: boolean;
}): Promise<AgentConfigView> {
  return invoke<AgentConfigView>("agent_config", {
    input: {
      project_root: input.project_root,
      target: input.target,
      allow_readonly_query: input.allow_readonly_query,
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

export interface LineageAnalyzeInput {
  project_root: string;
  files: LineageFileInput[];
  use_ai?: boolean;
}

export interface LineageAnalyzeView {
  graph: LineageGraph;
  ai_used: boolean;
  ai_error: string | null;
  ai_prompt_version: string | null;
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

export interface StaleColumnRef {
  table: string;
  column: string;
}

export interface UnconfirmedPiiEntry {
  table: string;
  column: string;
  category: string | null;
  mask_policy: string;
}

export interface SecurityLevelCounts {
  l1: number;
  l2: number;
  l3: number;
  l4: number;
  unclassified: number;
}

export interface GovernanceAuditReport {
  total_tables: number;
  governed_tables: number;
  security_levels: SecurityLevelCounts;
  confirmed_pii_columns: number;
  suspected_pii_columns: number;
  dismissed_pii_columns: number;
  unconfirmed_pii: UnconfirmedPiiEntry[];
  unowned_sensitive_tables: string[];
  stale_tables: string[];
  stale_columns: StaleColumnRef[];
}

export interface PruneStaleResult {
  removed_tables: string[];
  removed_columns: StaleColumnRef[];
  changed: boolean;
}

export interface ExportStandardContractResult {
  format: string;
  output_path: string;
  count: number;
}

export function governanceAudit(project_root: string): Promise<GovernanceAuditReport> {
  return invoke<GovernanceAuditReport>("governance_audit", { input: { project_root } });
}

export function governancePruneStale(project_root: string): Promise<PruneStaleResult> {
  return invoke<PruneStaleResult>("governance_prune_stale", { input: { project_root } });
}

export interface GovernanceBatchTriageInput {
  project_root: string;
  action: "confirm_pii" | "dismiss_pii" | "assign_owner" | "prune_stale";
  columns?: { table: string; column: string }[];
  tables?: string[];
  owner?: string;
  domain?: string;
  security_level?: string;
  mask_policy?: string;
  reviewed_by?: string;
}

export interface GovernanceBatchTriageResult {
  action: string;
  updated_columns: number;
  updated_tables: number;
  pruned_tables: number;
  pruned_columns: number;
  report: GovernanceAuditReport;
}

export function governanceBatchTriage(
  input: GovernanceBatchTriageInput,
): Promise<GovernanceBatchTriageResult> {
  return invoke<GovernanceBatchTriageResult>("governance_batch_triage", { input });
}

export interface GovernanceConflict {
  severity: string;
  rule: string;
  target: string;
  detail: string;
}

export interface GovernanceAuditEntry {
  action: string;
  affected_count: number;
  summary: string;
  actor?: string | null;
  timestamp?: string | null;
}

export interface GovernanceAuditLogView {
  pii_ignore: string[];
  audit_log: GovernanceAuditEntry[];
}

export function governanceConflicts(project_root: string): Promise<GovernanceConflict[]> {
  return invoke<GovernanceConflict[]>("governance_conflicts", { input: { project_root } });
}

export function governanceAuditLog(project_root: string): Promise<GovernanceAuditLogView> {
  return invoke<GovernanceAuditLogView>("governance_audit_log", { input: { project_root } });
}

export function governanceAddPiiIgnore(
  project_root: string,
  pattern: string,
): Promise<GovernanceAuditLogView> {
  return invoke<GovernanceAuditLogView>("governance_add_pii_ignore", {
    input: { project_root, pattern },
  });
}

export function governanceRemovePiiIgnore(
  project_root: string,
  pattern: string,
): Promise<GovernanceAuditLogView> {
  return invoke<GovernanceAuditLogView>("governance_remove_pii_ignore", {
    input: { project_root, pattern },
  });
}

export function exportStandardContract(input: {
  project_root: string;
  format: "odcs" | "dbt" | "sarif";
  source_name?: string;
}): Promise<ExportStandardContractResult> {
  return invoke<ExportStandardContractResult>("export_standard_contract", { input });
}

export interface ExportAiKbResult {
  output_dir: string;
  max_security_level: string;
  included_tables: number;
  excluded_tables_by_security: number;
  total_chunks: number;
  total_tokens: number;
  eval_pair_count: number;
  profiled_enum_columns: number;
  metric_chunks: number;
  lineage_linked_tables: number;
}

export function exportAiKb(input: {
  project_root: string;
  max_security_level?: "L1" | "L2" | "L3" | "L4";
  lang?: "zh" | "en";
}): Promise<ExportAiKbResult> {
  return invoke<ExportAiKbResult>("export_ai_kb", { input });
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

export function cancelRunningTask(taskId: string): Promise<boolean> {
  return invoke<boolean>("cancel_running_task", { taskId });
}
