import { invoke } from "../../tauri";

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

export type AiRequestStatus = "open" | "resolved" | "dismissed";

export type AiRequestKind =
  | "missing_meaning"
  | "conflicting_metric"
  | "field_standard"
  | "ambiguous_lineage"
  | "masking_decision"
  | "custom";

export type AiRequestPriority = "high" | "medium" | "low";

export interface AiGovernanceRequest {
  id: string;
  status: AiRequestStatus;
  kind: AiRequestKind;
  priority: AiRequestPriority;
  table: string;
  column: string | null;
  question: string;
  context: string | null;
  candidates: string[];
  requested_by: string;
  resolution: string | null;
  resolved_by: string | null;
  resolved_at: string | null;
  hit_count: number;
  created_at: string;
  last_seen_at: string;
}

export interface AiRequestCounts {
  open: number;
  resolved: number;
  dismissed: number;
  total: number;
  high_open?: number;
}

export interface AiRequestsListView {
  items: AiGovernanceRequest[];
  counts: AiRequestCounts;
}

export function aiRequestsList(input: {
  project_root: string;
  status?: AiRequestStatus | null;
  kind?: AiRequestKind | null;
  table?: string | null;
}): Promise<AiRequestsListView> {
  return invoke<AiRequestsListView>("ai_requests_list", {
    input: {
      project_root: input.project_root,
      status: input.status ?? null,
      kind: input.kind ?? null,
      table: input.table ?? null,
    },
  });
}

export function aiRequestResolve(input: {
  project_root: string;
  id: string;
  resolution: string;
  resolved_by?: string | null;
  apply_note?: boolean;
}): Promise<AiGovernanceRequest> {
  return invoke<AiGovernanceRequest>("ai_request_resolve", {
    input: {
      project_root: input.project_root,
      id: input.id,
      resolution: input.resolution,
      resolved_by: input.resolved_by ?? null,
      apply_note: input.apply_note ?? false,
    },
  });
}

export function aiRequestDismiss(input: {
  project_root: string;
  id: string;
  reason?: string | null;
  resolved_by?: string | null;
}): Promise<AiGovernanceRequest> {
  return invoke<AiGovernanceRequest>("ai_request_dismiss", {
    input: {
      project_root: input.project_root,
      id: input.id,
      reason: input.reason ?? null,
      resolved_by: input.resolved_by ?? null,
    },
  });
}

export type FieldStandardSeverity = "error" | "warning" | "info";

export interface FieldStandardFinding {
  severity: FieldStandardSeverity;
  rule_code: string;
  table: string;
  column: string;
  data_type: string;
  message: string;
  suggestion: string | null;
}

export interface FieldStandardReport {
  total_tables?: number;
  total_columns: number;
  finding_count?: number;
  score_pct: number;
  by_rule: Record<string, number>;
  findings: FieldStandardFinding[];
}

export function fieldStandardsAudit(input: {
  project_root: string;
  rule_code?: string | null;
  table?: string | null;
  limit?: number;
}): Promise<FieldStandardReport> {
  return invoke<FieldStandardReport>("field_standards_audit", {
    input: {
      project_root: input.project_root,
      rule_code: input.rule_code ?? null,
      table: input.table ?? null,
      limit: input.limit ?? 500,
    },
  });
}

export interface PolicyRuleViolation {
  rule_id: string;
  rule_name: string;
  severity: "info" | "warning" | "error";
  table: string;
  column: string | null;
  message: string;
  suggestion: string | null;
}

export interface PolicyRulesCheckView {
  found: boolean;
  rules_dir: string;
  evaluated_rules: number;
  error_count: number;
  warning_count: number;
  info_count: number;
  passed: boolean;
  violations: PolicyRuleViolation[];
  markdown: string;
}

export interface PolicyCheckRulesInput {
  project_root: string;
  rules_path?: string | null;
}

export function policyCheckRules(input: PolicyCheckRulesInput): Promise<PolicyRulesCheckView> {
  return invoke<PolicyRulesCheckView>("policy_check_rules", {
    input: {
      project_root: input.project_root,
      rules_path: input.rules_path ?? null,
    },
  });
}

export interface WeeklyReportExportResult {
  output_path: string;
  format: string;
  coverage_pct: number;
  total_tables: number;
  open_issues: number;
  preview_markdown: string;
}

export interface ExportWeeklyReportInput {
  project_root: string;
  format: "html" | "markdown";
  lang?: "zh" | "en";
  out_path?: string | null;
}

export function exportWeeklyReport(input: ExportWeeklyReportInput): Promise<WeeklyReportExportResult> {
  return invoke<WeeklyReportExportResult>("export_weekly_report", {
    input: {
      project_root: input.project_root,
      format: input.format,
      lang: input.lang ?? "zh",
      out_path: input.out_path ?? null,
    },
  });
}

export type PolicyPreset = "dw" | "finance" | "ecommerce" | "pii";

export interface GovernanceSplitStatusView {
  has_single_file: boolean;
  single_file_path: string;
  single_file_tables: number;
  split_dir: string;
  split_file_count: number;
  split_tables: number;
  conflicts: string[];
}

export interface GovernanceSplitApplyView {
  split_dir: string;
  written_files: number;
  tables_exported: number;
  removed_single_file?: boolean;
  conflicts?: string[];
  message?: string;
}

export interface GovernanceMergeApplyView {
  output_path: string;
  merged_tables: number;
  source_files: number;
  conflicts?: string[];
  message?: string;
}

export interface PolicyInitRulesView {
  preset: PolicyPreset | string;
  rules_dir: string;
  created_files: string[];
  skipped_files: string[];
  overwritten_files?: string[];
}

export interface FederationColumnDrift {
  column: string;
  kind: string;
  from_type?: string | null;
  to_type?: string | null;
  detail?: string | null;
}

export interface FederationTableDrift {
  table: string;
  added_columns: string[];
  removed_columns: string[];
  modified_columns: FederationColumnDrift[];
}

export interface FederationEnvDiffView {
  from_label: string;
  to_label: string;
  from_project_root: string;
  to_project_root: string;
  added_tables: string[];
  removed_tables: string[];
  modified_tables: FederationTableDrift[];
  summary: string;
  markdown: string;
}

export function governanceSplitStatus(input: {
  project_root: string;
}): Promise<GovernanceSplitStatusView> {
  return invoke<GovernanceSplitStatusView>("governance_split_status", {
    input: {
      project_root: input.project_root,
    },
  });
}

export function governanceSplitApply(input: {
  project_root: string;
}): Promise<GovernanceSplitApplyView> {
  return invoke<GovernanceSplitApplyView>("governance_split_apply", {
    input: {
      project_root: input.project_root,
    },
  });
}

export function governanceMergeApply(input: {
  project_root: string;
}): Promise<GovernanceMergeApplyView> {
  return invoke<GovernanceMergeApplyView>("governance_merge_apply", {
    input: {
      project_root: input.project_root,
    },
  });
}

export function policyInitRules(input: {
  project_root: string;
  preset: PolicyPreset;
  overwrite?: boolean;
}): Promise<PolicyInitRulesView> {
  return invoke<PolicyInitRulesView>("policy_init_rules", {
    input: {
      project_root: input.project_root,
      preset: input.preset,
      overwrite: input.overwrite ?? false,
    },
  });
}

export function federationDiffEnvs(input: {
  from_project_root: string;
  to_project_root: string;
  from_label?: string;
  to_label?: string;
}): Promise<FederationEnvDiffView> {
  return invoke<FederationEnvDiffView>("federation_diff_envs", {
    input: {
      from_project_root: input.from_project_root,
      to_project_root: input.to_project_root,
      from_label: input.from_label ?? null,
      to_label: input.to_label ?? null,
    },
  });
}

export interface AiSqlAssistInput {
  project_root: string;
  prompt?: string;
  current_sql?: string;
  error_message?: string;
  dialect?: string;
  focus_table?: string;
}

export interface AiSqlAssistView {
  sql: string;
  explanation: string;
  provider: string;
  model: string;
  readonly_verified?: boolean;
  readonly_warning?: string | null;
}

export function aiSqlAssist(input: AiSqlAssistInput): Promise<AiSqlAssistView> {
  return invoke<AiSqlAssistView>("ai_sql_assist", {
    input: {
      project_root: input.project_root,
      prompt: input.prompt ?? "",
      current_sql: input.current_sql ?? "",
      error_message: input.error_message ?? "",
      dialect: input.dialect ?? "",
      focus_table: input.focus_table ?? "",
    },
  });
}
