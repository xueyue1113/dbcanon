import { invoke } from "../../tauri";

export interface AiReadinessScoreView {
  score: number;
  grade: string;
  comment_coverage_pct: number;
  classification_coverage_pct: number;
  owner_coverage_pct: number;
  glossary_coverage_pct: number;
  metric_count: number;
  top_blockers: string[];
}

export interface FinopsBucketView {
  key: string;
  table_count: number;
  column_count: number;
  wide_table_count: number;
  temp_table_count: number;
  wide_ratio_pct: number;
  temp_ratio_pct: number;
  relative_weight_pct: number;
}

export interface FinopsReportView {
  total_tables: number;
  total_columns: number;
  wide_table_count: number;
  temp_table_count: number;
  by_domain: FinopsBucketView[];
  by_owner: FinopsBucketView[];
  by_layer: FinopsBucketView[];
}

export type ComplianceStatusValue = "pass" | "partial" | "fail";

export interface ComplianceControlResultView {
  id: string;
  clause: string;
  title: string;
  check_kind: string;
  status: ComplianceStatusValue;
  evidence: string;
  remediation: string;
}

export interface ComplianceReportView {
  pack_id: string;
  pack_name: string;
  version: string;
  jurisdiction: string;
  controls: ComplianceControlResultView[];
  pass_count: number;
  partial_count: number;
  fail_count: number;
  coverage_pct: number;
  summary: string;
}

export interface DsarColumnMatchView {
  table: string;
  column: string;
  match_reason: string;
  security_level?: string | null;
  pii_category?: string | null;
  has_owner: boolean;
  owner?: string | null;
  retention_hint?: string | null;
}

export interface DsarMapReportView {
  subject_key: string;
  tables_impacted: number;
  subject_key_tables: string[];
  columns: DsarColumnMatchView[];
  unclassified_personal_count: number;
}

export interface BackfillDagPlanView {
  root_table: string;
  waves: string[][];
  total_tables: number;
  has_cycle: boolean;
  cycle_nodes: string[];
}

export interface WorkspaceProfileView {
  schema_version: number;
  id: string;
  role: string;
  title: string;
  default_surface: string;
  max_visible_level: string;
  compact_rail: boolean;
  hidden_surfaces: string[];
}

export function enterpriseAiReadiness(
  projectDir: string,
): Promise<AiReadinessScoreView> {
  return invoke<AiReadinessScoreView>("enterprise_ai_readiness", {
    projectDir,
  });
}

export function enterpriseFinopsAttribution(
  projectDir: string,
): Promise<FinopsReportView> {
  return invoke<FinopsReportView>("enterprise_finops_attribution", {
    projectDir,
  });
}

export function enterpriseComplianceCheck(
  projectDir: string,
  packId?: string | null,
): Promise<ComplianceReportView[]> {
  return invoke<ComplianceReportView[]>("enterprise_compliance_check", {
    projectDir,
    packId: packId ?? null,
  });
}

export function enterpriseDsarMap(
  projectDir: string,
  subjectKey: string,
): Promise<DsarMapReportView> {
  return invoke<DsarMapReportView>("enterprise_dsar_map", {
    projectDir,
    subjectKey,
  });
}

export function enterpriseEntityCodegen(
  projectDir: string,
  table: string,
  lang: string,
): Promise<string> {
  return invoke<string>("enterprise_entity_codegen", {
    projectDir,
    table,
    lang,
  });
}

export function enterpriseBackfillPlan(
  projectDir: string,
  table: string,
): Promise<BackfillDagPlanView> {
  return invoke<BackfillDagPlanView>("enterprise_backfill_plan", {
    projectDir,
    table,
  });
}

export function enterpriseProfilesList(): Promise<WorkspaceProfileView[]> {
  return invoke<WorkspaceProfileView[]>("enterprise_profiles_list");
}

export function enterprisePortalHtml(
  projectDir: string,
  maxLevel?: string | null,
): Promise<string> {
  return invoke<string>("enterprise_portal_html", {
    projectDir,
    maxLevel: maxLevel ?? null,
  });
}
