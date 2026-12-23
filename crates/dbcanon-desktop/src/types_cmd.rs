use dbcanon_export::registry::RegistryDocument;
use serde::{Deserialize, Serialize};

use crate::connections;

#[derive(Debug, Clone, Deserialize)]
pub struct ConnectionInput {
    pub project_root: String,
    pub driver: String,
    #[serde(default)]
    pub sqlite_path: Option<String>,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub database: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub sql_directory: Option<String>,
    #[serde(default)]
    pub connection_id: Option<String>,
    #[serde(default)]
    pub with_profile: bool,
    #[serde(default)]
    pub sample_rows: Option<u32>,
    #[serde(default)]
    pub concurrency: Option<u32>,
    #[serde(default)]
    pub timeout_seconds: Option<u64>,
    #[serde(default)]
    pub batch_columns: Option<u32>,
    #[serde(default)]
    pub pause_ms: Option<u64>,
    #[serde(default)]
    pub max_tables: Option<u32>,
    #[serde(default)]
    pub tables: Option<Vec<String>>,
    #[serde(default)]
    pub fields: Option<Vec<SemanticFieldRef>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SemanticFieldRef {
    pub table: String,
    pub column: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LoadRegistryInput {
    pub project_root: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConfirmConceptInput {
    pub project_root: String,
    pub table: String,
    pub column: String,
    pub concept_id: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExportReportInput {
    pub project_root: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConfirmItem {
    pub table: String,
    pub column: String,
    pub concept_id: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConfirmMappingsBatchInput {
    pub project_root: String,
    pub confirmations: Vec<ConfirmItem>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ResolveIssueInput {
    pub project_root: String,
    pub issue_id: String,
    pub choice: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RegistryPageInput {
    pub project_root: String,
    pub view: String,
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub facet: String,
    #[serde(default)]
    pub offset: usize,
    #[serde(default)]
    pub limit: usize,
    #[serde(default)]
    pub deferred: Vec<String>,
    #[serde(default)]
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConfirmGroupInput {
    pub project_root: String,
    pub column: String,
    pub meaning: String,
    #[serde(default)]
    pub actor: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConfirmPrefillBatchInput {
    pub project_root: String,
    pub facet: String,
    #[serde(default)]
    pub actor: String,
    #[serde(default)]
    pub limit: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct IgnoreGroupsInput {
    pub project_root: String,
    #[serde(default)]
    pub columns: Vec<String>,
    #[serde(default)]
    pub facet: String,
    pub ignored: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SimilarClustersInput {
    pub project_root: String,
    #[serde(default)]
    pub facet: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SimilarRefsInput {
    pub project_root: String,
    pub column: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BatchOutcome {
    pub groups_done: usize,
    pub fields_done: usize,
    pub remaining: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RegistryDetailInput {
    pub project_root: String,
    pub kind: String,
    #[serde(default)]
    pub table: Option<String>,
    #[serde(default)]
    pub column: Option<String>,
    #[serde(default)]
    pub id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PublishResult {
    pub directory: String,
    pub files: Vec<String>,
    pub confirmed_fields: usize,
    pub resolved_issues: usize,
    pub open_issues: usize,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanChangesResult {
    pub changes: dbcanon_types::changeset::ChangeSet,
    pub suppressed: usize,
    pub has_previous: bool,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetsGenerateInput {
    #[serde(default)]
    pub snapshot_path: Option<String>,
    pub out_dir: String,
    #[serde(default)]
    pub driver: Option<String>,
    #[serde(default)]
    pub sqlite_path: Option<String>,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub database: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub sql_directory: Option<String>,
    #[serde(default)]
    pub connection_id: Option<String>,
    #[serde(default)]
    pub with_profile: bool,
    #[serde(default)]
    pub include_temporary: bool,
    #[serde(default)]
    pub lang: Option<String>,
    #[serde(default)]
    pub targets: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ContextPreviewInput {
    pub out_dir: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContextPreviewFile {
    pub key: String,
    pub path: String,
    pub label: String,
    pub content: String,
    pub bytes: usize,
    pub estimated_tokens: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContextPreviewResult {
    pub out_dir: String,
    pub files: Vec<ContextPreviewFile>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DemoBootstrapInput {
    #[serde(default)]
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DemoBootstrapResult {
    pub project_root: String,
    pub sqlite_path: String,
    pub sql_directory: String,
    pub scan: ScanResult,
    pub assets: AssetsGenerateResult,
    pub preview: ContextPreviewResult,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssetsGenerateResult {
    pub out_dir: String,
    pub manifest: dbcanon_types::assets::AssetManifest,
    pub files: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gaps: Option<dbcanon_types::assets::GapReport>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetsImportInput {
    pub kb_dir: String,
    pub out_dir: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssetsImportResult {
    pub out_dir: String,
    pub manifest: dbcanon_types::assets::AssetManifest,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SqlDraftInput {
    pub project_root: String,
    #[serde(default)]
    pub out_dir: Option<String>,
    #[serde(default)]
    pub dialect: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConfirmContractResult {
    pub project_root: String,
    pub contract_path: String,
    pub confirmed: usize,
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub unknown_fields: Vec<String>,
    pub only_in_registry: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SqlDraftResult {
    pub draft_path: String,
    pub prompt_path: String,
    pub fields: usize,
    pub dialect: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CompareChangesResult {
    pub changes: dbcanon_types::changeset::ChangeSet,
    pub suppressed: usize,
    pub has_previous: bool,
    pub notes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanResult {
    pub project_root: String,
    pub registry: RegistryDocument,
    pub available_drivers: Vec<String>,
    pub notes: Vec<String>,
    pub snapshot: SnapshotSummary,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportResult {
    pub project_root: String,
    pub directory: String,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SnapshotSummary {
    pub tables: usize,
    pub views: usize,
    pub routines: usize,
    pub profiles: usize,
    pub sql_files: usize,
    pub failed_sql_files: usize,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ScanProgress {
    pub phase: String,
    pub current: usize,
    pub total: usize,
    pub percent: u8,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConnectionIdInput {
    pub connection_id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConnectionImportInput {
    pub profiles: Vec<connections::LegacyConnectionProfile>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetsLoadInput {
    pub out_dir: String,
}
