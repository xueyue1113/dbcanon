import { invoke } from "../tauri";

export type RegistryView =
  | "groups"
  | "group_members"
  | "concepts"
  | "mappings"
  | "metrics"
  | "issues"
  | "today"
  | "gov_decision"
  | "gov_batch"
  | "gov_all"
  | "gov_concepts";

export interface RegistryHiddenCounts {
  ambiguous_name: number;
  parse_uncovered: number;
  resolved: number;
}

export interface RegistryCoverageEntry {
  subject: string;
  reason: string;
  source: string | null;
}

export interface RegistryCoverage {
  covered_tables: string[];
  uncovered: RegistryCoverageEntry[];
  failures: RegistryCoverageEntry[];
}

export interface RegistrySourceSummary {
  name: string;
  status: string;
  note: string | null;
}

export interface RegistrySnapshotCount {
  tables: number;
  views: number;
  routines: number;
  profiles: number;
  sql_files: number;
  failed_sql_files: number;
}

export interface RegistryGroupFacets {
  all_groups: number;
  all_fields: number;
  conflict_groups: number;
  conflict_fields: number;
  prefill_groups: number;
  prefill_fields: number;
  suggest_groups: number;
  suggest_fields: number;
  none_groups: number;
  none_fields: number;
  ignored_groups: number;
  ignored_fields: number;
  confirmed_groups: number;
  confirmed_fields: number;
}

export interface RegistrySummary {
  status: string;
  message: string;
  project_root: string;
  db_type: string | null;
  has_snapshot: boolean;
  total_fields: number;
  confirmed: number;
  pending: number;
  batchable: number;
  must_decide: number;
  low_count: number;
  decision_count: number;
  concepts_total: number;
  mappings_total: number;
  metrics_total: number;
  issues_total: number;
  actionable_total: number;
  concept_groups: number;
  hidden: RegistryHiddenCounts;
  coverage: RegistryCoverage;
  sources: RegistrySourceSummary[];
  ignored_groups?: number;
  ignored_fields?: number;
  snapshot?: RegistrySnapshotCount | null;
  group_facets?: RegistryGroupFacets | null;
}

export interface RegistryIgnoreInput {
  project_root: string;
  columns?: string[];
  facet?: string;
  ignored: boolean;
}

export interface RegistryClusterGroup {
  name: string;
  field_count: number;
  table_count: number;
  status: string;
}

export interface RegistrySimilarCluster {
  key: string;
  fields: number;
  groups: RegistryClusterGroup[];
}

export interface RegistrySimilarReference {
  name: string;
  status: string;
  meaning: string;
  field_count: number;
  table_count: number;
}

export interface RegistryEvidence {
  kind: string;
  summary: string;
  source: string | null;
  score: number | null;
  data_verified: boolean;
}

export interface RegistryRowMember {
  [key: string]: unknown;
}

export interface RegistryRowDraft {
  state: string;
  rule: string;
  comment: string | null;
  prefill: boolean;
  needs_translation: boolean;
}

export interface RegistryRow {
  draft?: RegistryRowDraft | null;
  table_count?: number;
  field_count?: number;
  caliber?: string;
  translation_pending?: boolean;
  suggestion?: string;
  meanings?: number;
  meaning_forms?: { forms: string[]; fields: number }[] | null;
  comment_forms?: number;
  key?: string;
  kind?: string;
  group?: string;
  title?: string;
  subtitle?: string;
  description?: string;
  chip?: string;
  chip_mute?: boolean;
  sev?: string;
  sev_mute?: boolean;
  severity?: string;
  summary?: string;
  recommendation?: string;
  rec_concept_id?: string;
  confidence?: number;
  table?: string;
  subject?: string;
  concept_id?: string;
  metric_id?: string;
  status?: string;
  expression?: string;
  sources?: string[];
  evidence_count?: number;
  evidence_summary?: string;
  source_count?: number;
  sql?: string;
  sql_unavailable_reason?: string;
  evidence?: RegistryEvidence[];
  name?: string;
  id?: string;
  entity?: string;
  kind_text?: string;
  column?: string;
  members?: RegistryRowMember[];
}

export interface RegistryPage {
  view: string;
  offset: number;
  limit: number;
  matched: number;
  total: number;
  rows: RegistryRow[];
}

export interface RegistryPageInput {
  project_root: string;
  view: RegistryView;
  q?: string;
  facet?: string;
  offset?: number;
  limit?: number;
  deferred?: string[];
  lang?: "zh" | "en";
}

export interface RegistryDetailInput {
  project_root: string;
  kind: "concept" | "mapping" | "metric" | "issue";
  table?: string;
  column?: string;
  id?: string;
}

export interface RegistryConfirmItem {
  table: string;
  column: string;
  concept_id: string;
  note?: string | null;
}

export interface RegistryBatchOutcome {
  groups_done: number;
  fields_done: number;
  remaining: number;
}

export interface RegistryUndoResult {
  ok: boolean;
  summary?: RegistrySummary;
  reason?: string;
}

export function registrySummary(projectRoot: string): Promise<RegistrySummary> {
  return invoke<RegistrySummary>("registry_summary", {
    input: { project_root: projectRoot },
  });
}

export function registryPage(input: RegistryPageInput): Promise<RegistryPage> {
  return invoke<RegistryPage>("registry_page", {
    input: {
      q: "",
      offset: 0,
      limit: 50,
      deferred: [],
      lang: "zh",
      ...input,
    },
  });
}

export function registryIgnore(input: RegistryIgnoreInput): Promise<RegistrySummary> {
  return invoke<RegistrySummary>("registry_ignore", {
    input: { columns: [], facet: "", ...input },
  });
}

export function registrySimilarClusters(
  projectRoot: string,
  facet: string,
): Promise<RegistrySimilarCluster[]> {
  return invoke<RegistrySimilarCluster[]>("registry_similar_clusters", {
    input: { project_root: projectRoot, facet },
  });
}

export function registrySimilarRefs(
  projectRoot: string,
  column: string,
): Promise<RegistrySimilarReference[]> {
  return invoke<RegistrySimilarReference[]>("registry_similar_refs", {
    input: { project_root: projectRoot, column },
  });
}

export function registryDetail(input: RegistryDetailInput): Promise<unknown> {
  return invoke<unknown>("registry_detail", { input });
}

export function registryConfirm(
  projectRoot: string,
  confirmations: RegistryConfirmItem[],
): Promise<RegistrySummary> {
  return invoke<RegistrySummary>("registry_confirm", {
    input: { project_root: projectRoot, confirmations },
  });
}

export function registryResolve(
  projectRoot: string,
  issueId: string,
  choice: string,
  note: string | null,
): Promise<RegistrySummary> {
  return invoke<RegistrySummary>("registry_resolve", {
    input: {
      project_root: projectRoot,
      issue_id: issueId,
      choice,
      note,
    },
  });
}

export function registryGroupMembers(projectRoot: string, column: string, limit = 500): Promise<RegistryPage> {
  return registryPage({
    project_root: projectRoot,
    view: "group_members",
    q: column,
    offset: 0,
    limit,
  });
}

export function confirmGroup(
  projectRoot: string,
  column: string,
  meaning: string,
  actor: string,
): Promise<RegistrySummary> {
  return invoke<RegistrySummary>("confirm_group", {
    input: { project_root: projectRoot, column, meaning, actor },
  });
}

export function confirmPrefillBatch(
  projectRoot: string,
  facet: "prefill" | "suggest",
  actor: string,
  limit = 200,
): Promise<RegistryBatchOutcome> {
  return invoke<RegistryBatchOutcome>("confirm_prefill_batch", {
    input: { project_root: projectRoot, facet, actor, limit },
  });
}

export function undoBatch(projectRoot: string): Promise<RegistrySummary> {
  return invoke<RegistrySummary>("undo_batch", {
    input: { project_root: projectRoot },
  });
}

export async function registryUndo(projectRoot: string): Promise<RegistryUndoResult> {
  try {
    const summary = await invoke<RegistrySummary>("registry_undo", {
      input: { project_root: projectRoot },
    });
    return { ok: true, summary };
  } catch (reason) {
    return {
      ok: false,
      reason: reason instanceof Error ? reason.message : String(reason),
    };
  }
}