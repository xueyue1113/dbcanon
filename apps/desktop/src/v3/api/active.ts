import { invoke } from "../../tauri";

export interface QualityRuleView {
  id: string;
  kind:
    | "not_null"
    | "unique"
    | "range"
    | "enum_check"
    | "regex"
    | "row_count_band"
    | "freshness";
  column?: string | null;
  params?: Record<string, string>;
  severity: string;
  enabled: boolean;
  description?: string | null;
}

export interface TableQualitySpecView {
  table: string;
  rules: QualityRuleView[];
}

export interface QualitySpecView {
  schema_version: number;
  tables: Record<string, TableQualitySpecView>;
}

export interface ImpactedColumnView {
  table: string;
  column: string;
  hops: number;
  sanitized: boolean;
}

export interface ColumnImpactReportView {
  table: string;
  column: string;
  downstream_columns: ImpactedColumnView[];
  downstream_tables: string[];
  impacted_metrics: string[];
  risk_level: string;
}

export interface GovernanceWaiverView {
  id: string;
  rule_id: string;
  target: string;
  reason: string;
  approved_by: string;
  expires_at: string;
  created_at: string;
}

export interface WaiverSummaryView {
  active: GovernanceWaiverView[];
  expiring_within_7d: GovernanceWaiverView[];
  expired: GovernanceWaiverView[];
}

export interface WaiverSpecView {
  schema_version: number;
  waivers: GovernanceWaiverView[];
}

export interface BloatFindingView {
  table: string;
  reason: string;
  column_count: number;
  severity: string;
}

export interface ShadowCopyGroupView {
  primary_table: string;
  copies: string[];
  max_similarity: number;
  reason: string;
}

export interface BloatDiagnosticsPayloadView {
  bloat_findings: BloatFindingView[];
  shadow_copies: ShadowCopyGroupView[];
}

export interface ExtendedSensitiveHitView {
  table: string;
  column: string;
  category: string;
  suggested_level: string;
  suggested_algorithm: string;
  reason: string;
}

export interface QuasiIdentifierRiskView {
  rule_id: string;
  columns: string[];
  severity: string;
  reason: string;
}

export interface TaintedColumnView {
  table: string;
  column: string;
  level: string;
  source_table: string;
  source_column: string;
  sanitized: boolean;
  sanitizer?: string | null;
  hops: number;
}

export interface TaintReportView {
  tainted: TaintedColumnView[];
  unsanitized_leaks: TaintedColumnView[];
  blast_radius: Record<string, number>;
}

export interface SqlSecurityFindingView {
  rule_id: string;
  severity: string;
  message: string;
  snippet: string;
}

export interface ActiveSecurityAuditPayloadView {
  extended_hits: ExtendedSensitiveHitView[];
  quasi_identifiers: QuasiIdentifierRiskView[];
  taint: TaintReportView;
  sql_findings: SqlSecurityFindingView[];
}

export interface MergeConflictView {
  path: string;
  base?: string | null;
  ours?: string | null;
  theirs?: string | null;
}

export interface SemanticMergeResultView {
  merged_yaml: string;
  conflicts: MergeConflictView[];
  auto_merged_keys: number;
}

export function activeMaskingViewSql(
  projectDir: string,
  table: string,
  dialect?: string | null,
): Promise<string> {
  return invoke<string>("active_masking_view_sql", {
    projectDir,
    table,
    dialect: dialect ?? null,
  });
}

export function activeColumnImpact(
  projectDir: string,
  table: string,
  column: string,
): Promise<ColumnImpactReportView> {
  return invoke<ColumnImpactReportView>("active_column_impact", {
    projectDir,
    table,
    column,
  });
}

export function activeQualityRecommend(
  projectDir: string,
  table: string,
): Promise<QualityRuleView[]> {
  return invoke<QualityRuleView[]>("active_quality_recommend", {
    projectDir,
    table,
  });
}

export function activeQualitySaveRules(
  projectDir: string,
  table: string,
  rules: QualityRuleView[],
): Promise<QualitySpecView> {
  return invoke<QualitySpecView>("active_quality_save_rules", {
    projectDir,
    table,
    rules,
  });
}

export function activeWaiversList(
  projectDir: string,
): Promise<WaiverSummaryView> {
  return invoke<WaiverSummaryView>("active_waivers_list", {
    projectDir,
  });
}

export function activeWaiverAdd(
  projectDir: string,
  waiver: GovernanceWaiverView,
): Promise<WaiverSpecView> {
  return invoke<WaiverSpecView>("active_waiver_add", {
    projectDir,
    waiver,
  });
}

export function activeWaiverRemove(
  projectDir: string,
  waiverId: string,
): Promise<WaiverSpecView> {
  return invoke<WaiverSpecView>("active_waiver_remove", {
    projectDir,
    waiverId,
  });
}

export function activeBloatDiagnostics(
  projectDir: string,
): Promise<BloatDiagnosticsPayloadView> {
  return invoke<BloatDiagnosticsPayloadView>("active_bloat_diagnostics", {
    projectDir,
  });
}

export function activeSecurityAudit(
  projectDir: string,
  sql?: string | null,
): Promise<ActiveSecurityAuditPayloadView> {
  return invoke<ActiveSecurityAuditPayloadView>("active_security_audit", {
    projectDir,
    sql: sql ?? null,
  });
}

export function activeMergePreview(
  baseYaml: string,
  oursYaml: string,
  theirsYaml: string,
): Promise<SemanticMergeResultView> {
  return invoke<SemanticMergeResultView>("active_merge_preview", {
    baseYaml,
    oursYaml,
    theirsYaml,
  });
}
