import { invoke } from "../../tauri";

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
