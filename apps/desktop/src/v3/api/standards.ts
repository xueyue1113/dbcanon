import { invoke } from "../../tauri";

export interface StandardsBundleView {
  glossary: Record<string, unknown>;
  codesets: Record<string, unknown>;
  metrics: Record<string, unknown>;
  layers: Record<string, unknown>;
  relations: Record<string, unknown>;
  owners: Record<string, unknown>;
}

export interface StandardLintReportView {
  root_compliance_pct: number;
  codeset_match_pct: number;
  metric_valid_pct: number;
  field_score_pct: number;
  by_rule: Record<string, number>;
  findings: Array<{
    severity: string;
    rule_code: string;
    table: string;
    column: string;
    message: string;
    suggestion?: string | null;
  }>;
}

export interface WarehouseAuditReportView {
  layer_health: Array<{
    layer: string;
    table_count: number;
    column_count: number;
    comment_rate_pct: number;
    violation_count: number;
  }>;
  layer_violations: string[];
  cycle_paths: string[][];
  orphan_tables: string[];
  naming_issues: Array<{
    severity: string;
    rule_code: string;
    table: string;
    column?: string | null;
    message: string;
    suggestion?: string | null;
  }>;
  max_hop_depth: number;
  hop_depth_risk: boolean;
  bus_matrix: Array<{
    process_or_fact: string;
    dimension: string;
    linked: boolean;
    via_column?: string | null;
  }>;
  unlayered_tables: string[];
}

export interface GovernanceScorecardView {
  dimensions: Array<{
    key: string;
    label: string;
    score: number;
    weight: number;
    detail: string;
  }>;
  total: number;
}

export interface TableModelingView {
  table: string;
  role: {
    table: string;
    role: string;
    confidence: number;
    reason: string;
  } | null;
  grain_columns: string[];
  confirmed_relations: Array<Record<string, unknown>>;
  inferred_relations: Array<Record<string, unknown>>;
  findings: Array<{
    severity: string;
    rule_code: string;
    table: string;
    column?: string | null;
    message: string;
    suggestion?: string | null;
  }>;
}

export function getStandardsBundle(projectRoot: string): Promise<StandardsBundleView> {
  return invoke<StandardsBundleView>("get_standards_bundle", {
    input: { project_root: projectRoot },
  });
}

export function saveGlossary(projectRoot: string, glossary: Record<string, unknown>): Promise<string> {
  return invoke<string>("save_glossary", {
    input: { project_root: projectRoot, glossary },
  });
}

export function saveCodesets(projectRoot: string, codesets: Record<string, unknown>): Promise<string> {
  return invoke<string>("save_codesets", {
    input: { project_root: projectRoot, codesets },
  });
}

export function initStandardsPack(projectRoot: string, pack: string): Promise<string[]> {
  return invoke<string[]>("init_standards_pack", {
    input: { project_root: projectRoot, pack },
  });
}

export function runStandardLint(projectRoot: string): Promise<StandardLintReportView> {
  return invoke<StandardLintReportView>("run_standard_lint", {
    input: { project_root: projectRoot },
  });
}

export function getWarehouseAudit(projectRoot: string): Promise<WarehouseAuditReportView> {
  return invoke<WarehouseAuditReportView>("get_warehouse_audit", {
    input: { project_root: projectRoot },
  });
}

export function getGovernanceScorecard(projectRoot: string): Promise<GovernanceScorecardView> {
  return invoke<GovernanceScorecardView>("get_governance_scorecard", {
    input: { project_root: projectRoot },
  });
}

export function getTableModeling(projectRoot: string, table: string): Promise<TableModelingView> {
  return invoke<TableModelingView>("get_table_modeling", {
    input: { project_root: projectRoot, table },
  });
}

export function confirmLogicalRelation(input: {
  project_root: string;
  from_table: string;
  from_column: string;
  to_table: string;
  to_column: string;
  cardinality?: string;
  status: "confirmed" | "rejected";
  note?: string;
}): Promise<Record<string, unknown>> {
  return invoke<Record<string, unknown>>("confirm_logical_relation", { input });
}

export function exportModelDiagram(input: {
  project_root: string;
  format: "mermaid" | "dbml";
  layer?: string;
  domain?: string;
}): Promise<string> {
  return invoke<string>("export_model_diagram", { input });
}
