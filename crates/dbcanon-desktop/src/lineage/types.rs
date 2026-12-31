use dbcanon_core::lineage::{LineageEdge, LineageGraph};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
pub struct LineageFileInput {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub content: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageAnalyzeInput {
    #[serde(default)]
    pub project_root: String,
    #[serde(default)]
    pub files: Vec<LineageFileInput>,
    #[serde(default)]
    pub dialect: Option<String>,
    #[serde(default)]
    pub use_ai: bool,
    #[serde(default)]
    pub custom_format_hint: String,
    #[serde(default = "default_ai_first")]
    pub ai_first: bool,
}

fn default_ai_first() -> bool {
    true
}

impl Default for LineageAnalyzeInput {
    fn default() -> Self {
        Self {
            project_root: String::new(),
            files: Vec::new(),
            dialect: None,
            use_ai: false,
            custom_format_hint: String::new(),
            ai_first: true,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct NormalizedColumnMappingView {
    pub source_table: String,
    pub source_column: Option<String>,
    pub target_column: Option<String>,
    pub transform_type: Option<String>,
    pub expression: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct NormalizedLineageTaskView {
    pub task_name: String,
    pub target_table: String,
    pub target_kind: String,
    pub cleaned_sql: Option<String>,
    pub source_tables: Vec<String>,
    pub column_mappings: Vec<NormalizedColumnMappingView>,
    pub evidence_file: String,
    pub evidence_quote: String,
    pub notes: String,
    pub confidence: Option<f32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LineageCatalogSqlSummary {
    pub view_count: usize,
    pub routine_count: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageAutoCatalogInput {
    pub project_root: String,
    #[serde(default)]
    pub dialect: Option<String>,
    #[serde(default)]
    pub use_ai: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageEgoInput {
    pub project_root: String,
    pub focus_table: String,
    #[serde(default)]
    pub direction: Option<String>,
    #[serde(default)]
    pub max_depth: Option<usize>,
    #[serde(default)]
    pub max_nodes: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageColumnImpactInput {
    pub project_root: String,
    pub table: String,
    pub column: String,
    #[serde(default)]
    pub max_depth: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageFeedbackPreviewInput {
    pub project_root: String,
    #[serde(default)]
    pub table: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageFeedbackApplyInput {
    pub project_root: String,
    #[serde(default)]
    pub apply_comments: bool,
    #[serde(default)]
    pub apply_sensitivity: bool,
    #[serde(default)]
    pub overwrite_comments: bool,
    #[serde(default)]
    pub actor: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TableQualityProbeInput {
    pub project_root: String,
    pub table: String,
    #[serde(default)]
    pub dialect: Option<String>,
    #[serde(default)]
    pub sample_limit: Option<u64>,
    #[serde(default)]
    pub max_columns: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TableQualityProbeRunInput {
    pub project_root: String,
    pub connection_id: String,
    pub table: String,
    #[serde(default)]
    pub sample_limit: Option<u64>,
    #[serde(default)]
    pub max_columns: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LineageAnalyzeView {
    pub graph: LineageGraph,
    pub ai_used: bool,
    pub ai_error: Option<String>,
    pub ai_prompt_version: Option<String>,
    #[serde(default)]
    pub detected_format: Option<String>,
    #[serde(default)]
    pub ai_cleaning_summary: Option<String>,
    #[serde(default)]
    pub normalized_tasks: Vec<NormalizedLineageTaskView>,
    #[serde(default)]
    pub ai_batch_total: usize,
    #[serde(default)]
    pub ai_batch_succeeded: usize,
    #[serde(default)]
    pub ai_batch_fallback: usize,
    #[serde(default)]
    pub ai_dropped_segments: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageSaveInput {
    pub project_root: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub graph: LineageGraph,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct LineageProgressEvent {
    pub phase: String,
    pub current_batch: usize,
    pub total_batches: usize,
    pub total_files: usize,
    pub processed_files: usize,
    pub cleaned_tasks: usize,
    pub percent: u8,
    pub elapsed_ms: u64,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct LineageCleaningRuleItem {
    pub id: String,
    pub name: String,
    pub hint: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct LineageCleaningRulesStore {
    #[serde(default)]
    pub active_rule_id: Option<String>,
    #[serde(default)]
    pub last_hint: String,
    #[serde(default)]
    pub rules: Vec<LineageCleaningRuleItem>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageCleaningRulesSaveInput {
    pub project_root: String,
    #[serde(default)]
    pub active_rule_id: Option<String>,
    #[serde(default)]
    pub last_hint: String,
    #[serde(default)]
    pub rules: Vec<LineageCleaningRuleItem>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageProjectInput {
    pub project_root: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageIdInput {
    pub project_root: String,
    pub id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageReviewInput {
    pub project_root: String,
    pub id: String,
    pub edge_id: String,
    pub action: String,
    pub actor: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub source_field: Option<String>,
    #[serde(default)]
    pub target_field: Option<String>,
    #[serde(default)]
    pub expression: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageBatchReviewInput {
    pub project_root: String,
    pub graph_id: String,
    pub edge_ids: Vec<String>,
    pub decision: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LineageBatchReviewResult {
    pub graph: LineageGraph,
    pub updated_count: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageSearchInput {
    pub project_root: String,
    #[serde(default)]
    pub query: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageExportFileInput {
    pub project_root: String,
    pub file_name: String,
    pub content: String,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(not(feature = "ai"), allow(dead_code))]
pub struct LineageAiRepairInput {
    pub project_root: String,
    pub graph_id: String,
    pub file_id: String,
    pub sql_text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LineageAiRepairCandidate {
    pub edge: LineageEdge,
    pub change_kind: String,
    pub diff_summary: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LineageAiRepairResult {
    pub file_id: String,
    pub candidates: Vec<LineageAiRepairCandidate>,
    pub quarantined_count: usize,
    pub summary: String,
    pub prompt_version: Option<String>,
}
