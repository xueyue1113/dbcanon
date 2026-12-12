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
}

export interface CatalogCounts {
  tables: number;
  views: number;
  fields: number;
  confirmed_fields: number;
  covered_fields: number;
  coverage_pct: number;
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

export interface RelatedTable {
  name: string;
  kind: string;
  shared: string[];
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
  counts: CatalogCounts;
}

export function annotationSave(input: {
  project_root: string;
  table: string;
  column: string;
  note: string | null;
}): Promise<AnnotationSaveResult> {
  return invoke<AnnotationSaveResult>("annotation_save", {
    input: {
      project_root: input.project_root,
      table: input.table,
      column: input.column,
      note: input.note,
    },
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

export function tableDetail(projectRoot: string, table: string): Promise<TableDetail> {
  return invoke<TableDetail>("table_detail", {
    input: { project_root: projectRoot, table },
  });
}

export function exportInventory(projectRoot: string): Promise<ExportInventory> {
  return invoke<ExportInventory>("export_inventory", { input: { project_root: projectRoot } });
}
