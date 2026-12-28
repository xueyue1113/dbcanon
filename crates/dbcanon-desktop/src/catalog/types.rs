use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
pub struct ProjectRootInput {
    pub project_root: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CatalogFieldsInput {
    pub project_root: String,
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub table: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub offset: usize,
    #[serde(default)]
    pub limit: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TableDetailInput {
    pub project_root: String,
    pub table: String,
    #[serde(default)]
    pub include_ignored: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogColumn {
    pub table: String,
    pub schema: String,
    pub table_kind: String,
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub primary_key: bool,
    pub unique: bool,
    pub source_comment: Option<String>,
    pub comment_source: Option<String>,
    pub concept_id: Option<String>,
    pub concept_name: Option<String>,
    pub status: String,
    pub draft_state: String,
    pub draft_comment: Option<String>,
    pub confirmed_note: Option<String>,
    pub meaning: String,
    pub missing: bool,
    pub security_level: Option<String>,
    pub pii_state: Option<String>,
    pub pii_category: Option<String>,
    pub mask_policy: String,
    pub note_updated_at: Option<String>,
    pub note_updated_by: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogTable {
    pub name: String,
    pub schema: String,
    pub kind: String,
    pub comment: Option<String>,
    pub prefix: String,
    pub column_count: usize,
    pub confirmed_count: usize,
    pub missing_count: usize,
    pub issue_count: usize,
    pub security_level: Option<String>,
    pub owner: Option<String>,
    pub domain: Option<String>,
    pub tags: Vec<String>,
    pub pii_confirmed_count: usize,
    pub pii_suspected_count: usize,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct CatalogCounts {
    pub tables: usize,
    pub views: usize,
    pub fields: usize,
    pub confirmed_fields: usize,
    pub covered_fields: usize,
    pub coverage_pct: f64,
    pub raw_comment_fields: usize,
    pub raw_comment_coverage_pct: f64,
    pub issues: usize,
    pub drafts_pending: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogOverview {
    pub ready: bool,
    pub message: String,
    pub db_type: Option<String>,
    pub tables: Vec<CatalogTable>,
    pub counts: CatalogCounts,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogFieldPage {
    pub total: usize,
    pub matched: usize,
    pub offset: usize,
    pub limit: usize,
    pub rows: Vec<CatalogColumn>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RelatedColumn {
    pub name: String,
    pub role: String,
    pub declared: bool,
    pub meaning: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RelatedTable {
    pub name: String,
    pub kind: String,
    pub shared: Vec<String>,
    pub source: String,
    pub direction: String,
    pub columns: Vec<RelatedColumn>,
    pub decision: String,
    pub strength: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct TableIssue {
    pub id: String,
    pub kind: String,
    pub severity: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SqlReference {
    pub path: String,
    pub line: usize,
    pub snippet: String,
}

pub(super) const TABLE_NOTE_COLUMN: &str = "__table__";

#[derive(Debug, Clone, Serialize)]
pub struct TableDetail {
    pub table: CatalogTable,
    pub columns: Vec<CatalogColumn>,
    pub related: Vec<RelatedTable>,
    pub downstream_views: Vec<String>,
    pub downstream_sql: Vec<SqlReference>,
    pub issues: Vec<TableIssue>,
    pub relation_ignored: usize,
    pub table_note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InventoryFile {
    pub path: String,
    pub group: String,
    pub bytes: u64,
    pub preview: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportInventory {
    pub ready: bool,
    pub message: String,
    pub files: Vec<InventoryFile>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectStatus {
    pub project_root: String,
    pub has_snapshot: bool,
    pub scanned_at: Option<String>,
    pub snapshot_bytes: u64,
    pub registry_bytes: u64,
    pub annotations_bytes: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RelationMarkInput {
    pub project_root: String,
    pub table: String,
    pub other: String,
    pub status: String,
    #[serde(default)]
    pub include_ignored: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AnnotationSaveInput {
    pub project_root: String,
    pub table: String,
    pub column: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub actor: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AnnotationSaveResult {
    pub note: Option<String>,
    pub updated_at: Option<String>,
    pub updated_by: Option<String>,
    pub counts: CatalogCounts,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TableNoteSaveInput {
    pub project_root: String,
    pub table: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub actor: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TableNoteSaveResult {
    pub note: Option<String>,
    pub updated_at: Option<String>,
    pub updated_by: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GovernanceTableInput {
    pub project_root: String,
    pub table: String,
    #[serde(default)]
    pub security_level: Option<String>,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GovernanceColumnInput {
    pub project_root: String,
    pub table: String,
    pub column: String,
    #[serde(default)]
    pub security_level: Option<String>,
    #[serde(default)]
    pub pii_state: Option<String>,
    #[serde(default)]
    pub pii_category: Option<String>,
    #[serde(default)]
    pub mask_policy: Option<String>,
    #[serde(default)]
    pub reviewed_by: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GovernanceProjectInput {
    pub project_root: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExportStandardContractInput {
    pub project_root: String,
    pub format: String,
    pub source_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportStandardContractResult {
    pub format: String,
    pub output_path: String,
    pub count: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExportAiKbInput {
    pub project_root: String,
    #[serde(default)]
    pub max_security_level: Option<String>,
    #[serde(default)]
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportAiKbResult {
    pub output_dir: String,
    pub max_security_level: String,
    pub included_tables: usize,
    pub excluded_tables_by_security: usize,
    pub total_chunks: usize,
    pub total_tokens: usize,
    pub eval_pair_count: usize,
    pub profiled_enum_columns: usize,
    pub metric_chunks: usize,
    pub lineage_linked_tables: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BatchPiiColumnTarget {
    pub table: String,
    pub column: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GovernanceBatchTriageInput {
    pub project_root: String,
    pub action: String,
    #[serde(default)]
    pub columns: Vec<BatchPiiColumnTarget>,
    #[serde(default)]
    pub tables: Vec<String>,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub security_level: Option<String>,
    #[serde(default)]
    pub mask_policy: Option<String>,
    #[serde(default)]
    pub reviewed_by: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GovernanceBatchTriageResult {
    pub action: String,
    pub updated_columns: usize,
    pub updated_tables: usize,
    pub pruned_tables: usize,
    pub pruned_columns: usize,
    pub report: dbcanon_core::governance::GovernanceAuditReport,
}

#[derive(Debug, Clone, Serialize)]
pub struct GovernanceAuditLogView {
    pub pii_ignore: Vec<String>,
    pub audit_log: Vec<dbcanon_types::governance::GovernanceAuditEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GovernancePiiIgnoreInput {
    pub project_root: String,
    pub pattern: String,
}
