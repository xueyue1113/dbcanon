use std::collections::HashMap;
use std::sync::Arc;

use dbcanon_export::registry::{CoverageEntry, RegistryDocument};
use dbcanon_types::{Evidence, FieldDraftState};
use serde::Serialize;

#[derive(Debug, Clone, Serialize, Default)]
pub struct HiddenCounts {
    pub ambiguous_name: usize,
    pub parse_uncovered: usize,
    pub resolved: usize,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct CoverageSummary {
    pub covered_tables: Vec<String>,
    pub uncovered: Vec<CoverageEntry>,
    pub failures: Vec<CoverageEntry>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct SourceSummary {
    pub name: String,
    pub status: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct SnapshotCount {
    pub tables: usize,
    pub views: usize,
    pub routines: usize,
    pub profiles: usize,
    pub sql_files: usize,
    pub failed_sql_files: usize,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RegistrySummary {
    pub status: String,
    pub message: String,
    pub project_root: String,
    pub db_type: Option<String>,
    pub has_snapshot: bool,
    pub total_fields: usize,
    pub confirmed: usize,
    pub pending: usize,
    pub batchable: usize,
    pub must_decide: usize,
    pub low_count: usize,
    pub decision_count: usize,
    pub concepts_total: usize,
    pub mappings_total: usize,
    pub metrics_total: usize,
    pub issues_total: usize,
    pub actionable_total: usize,
    pub concept_groups: usize,
    pub hidden: HiddenCounts,
    pub coverage: CoverageSummary,
    pub sources: Vec<SourceSummary>,
    pub ignored_groups: usize,
    pub ignored_fields: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<SnapshotCount>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_facets: Option<GroupFacets>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RowMember {
    pub table: String,
    pub column: String,
    pub concept_id: Option<String>,
    pub status: String,
    pub confidence: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RowView {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft: Option<FieldDraftState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caliber: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translation_pending: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meanings: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meaning_forms: Option<Vec<RowMeaning>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment_forms: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chip_mute: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sev: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sev_mute: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recommendation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rec_concept_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub concept_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metric_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expression: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sources: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence_summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sql: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sql_unavailable_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<Vec<Evidence>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub members: Option<Vec<RowMember>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RegistryPage {
    pub view: String,
    pub offset: usize,
    pub limit: usize,
    pub matched: usize,
    pub total: usize,
    pub rows: Vec<RowView>,
}

#[derive(Debug, Clone)]

pub(super) struct IssueFacts {
    pub(super) actionable: bool,
    pub(super) gov: bool,
    pub(super) group: &'static str,
    pub(super) heading_zh: String,
    pub(super) heading_en: String,
    pub(super) table: String,
    pub(super) subject: String,
    pub(super) sev_mute: bool,
    pub(super) sev_zh: String,
    pub(super) sev_en: String,
    pub(super) suggestion_zh: String,
    pub(super) suggestion_en: String,
    pub(super) scope: usize,
    pub(super) evidence_summary: String,
    pub(super) evidence_count: usize,
    pub(super) source_count: usize,
    pub(super) sql: Option<String>,
    pub(super) sql_unavailable_reason: Option<String>,
    pub(super) metric_id: Option<String>,
    pub(super) title_actionable: String,
    pub(super) description_zh: String,
    pub(super) description_en: String,
    pub(super) severity_rank: i64,
}

#[derive(Debug, Clone, Serialize)]

pub struct GroupRow {
    pub name: String,
    #[serde(skip)]
    pub search: String,
    pub field_count: usize,
    pub table_count: usize,
    pub status: String,
    pub caliber: String,
    pub translation_pending: bool,
    pub suggestion: String,
    pub meanings: usize,
    pub meaning_forms: Vec<RowMeaning>,
    pub comment_forms: usize,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RowMeaning {
    pub forms: Vec<String>,
    pub fields: usize,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ViewContext<'a> {
    pub deferred: &'a [String],
    pub lang: &'a str,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct GroupFacets {
    pub all_groups: usize,
    pub prefill_groups: usize,
    pub prefill_fields: usize,
    pub all_fields: usize,
    pub conflict_groups: usize,
    pub conflict_fields: usize,
    pub suggest_groups: usize,
    pub suggest_fields: usize,
    pub none_groups: usize,
    pub none_fields: usize,
    pub ignored_groups: usize,
    pub ignored_fields: usize,
    pub confirmed_groups: usize,
    pub confirmed_fields: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClusterGroup {
    pub name: String,
    pub field_count: usize,
    pub table_count: usize,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SimilarCluster {
    pub key: String,
    pub fields: usize,
    pub groups: Vec<ClusterGroup>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SimilarReference {
    pub name: String,
    pub status: String,
    pub meaning: String,
    pub field_count: usize,
    pub table_count: usize,
}

#[derive(Debug, Clone)]
pub struct RegistryIndex {
    pub(super) registry: Arc<RegistryDocument>,
    pub(super) issues: Vec<IssueFacts>,
    pub(super) total_fields: usize,
    pub(super) confirmed: usize,
    pub(super) batchable: usize,
    pub(super) low_count: usize,
    pub(super) decision_count: usize,
    pub(super) actionable_total: usize,
    pub(super) hidden: HiddenCounts,
    pub(super) concept_groups: usize,
    pub(super) ignored_field_count: usize,
    pub(super) groups: Vec<GroupRow>,
    pub(super) columns: HashMap<String, Vec<usize>>,
}
