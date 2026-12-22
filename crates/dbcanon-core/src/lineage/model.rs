//! Data model of the evidence-first lineage graph.
//!
//! Every relation carries a source, a verifiable quote, a status and a parser version, so that a
//! reader can always tell what was parsed, what was inferred and what still needs a human.

use serde::{Deserialize, Serialize};

/// Schema version embedded in every stored graph.
pub const SCHEMA_VERSION: &str = "1.0";
/// Name of the directory that holds stored graphs below a project root.
pub const LINEAGE_DIR: &str = "lineage";
/// Name of the list index inside the lineage directory.
pub const LINEAGE_INDEX_FILE: &str = "index.json";
/// Version of the list index layout.
pub const LINEAGE_INDEX_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LineageGraph {
    #[serde(default)]
    pub schema_version: String,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub analysis_run_id: String,
    #[serde(default)]
    pub files: Vec<LineageFileRef>,
    #[serde(default)]
    pub nodes: Vec<LineageNode>,
    #[serde(default)]
    pub edges: Vec<LineageEdge>,
    #[serde(default)]
    pub issues: Vec<LineageIssue>,
    #[serde(default)]
    pub quality: QualityReport,
    #[serde(default)]
    pub status: GraphStatus,
    #[serde(default)]
    pub kb_ref: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LineageFileRef {
    pub file_id: String,
    pub name: String,
    pub sha256: String,
    pub chars: usize,
    pub kind: FileKind,
    pub parser: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    #[default]
    Unsupported,
    Sql,
    Excel,
    Csv,
    Markdown,
    Text,
}

impl FileKind {
    pub const ALL: &'static [Self] = &[
        Self::Sql,
        Self::Excel,
        Self::Csv,
        Self::Markdown,
        Self::Text,
        Self::Unsupported,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sql => "sql",
            Self::Excel => "excel",
            Self::Csv => "csv",
            Self::Markdown => "markdown",
            Self::Text => "text",
            Self::Unsupported => "unsupported",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "sql" => Some(Self::Sql),
            "excel" | "xlsx" => Some(Self::Excel),
            "csv" => Some(Self::Csv),
            "markdown" | "md" => Some(Self::Markdown),
            "text" | "txt" => Some(Self::Text),
            "unsupported" => Some(Self::Unsupported),
            _ => None,
        }
    }

    /// True when the deterministic parser is expected to turn this file into relations.
    pub fn is_structured(self) -> bool {
        matches!(self, Self::Sql | Self::Csv | Self::Excel)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LineageNode {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub kind: NodeKind,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub schema: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub fields: Vec<LineageField>,
    #[serde(default)]
    pub evidence_refs: Vec<EvidenceRef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    #[default]
    Table,
    View,
    Dataset,
    File,
    Report,
    Job,
    Custom,
}

impl NodeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Table => "table",
            Self::View => "view",
            Self::Dataset => "dataset",
            Self::File => "file",
            Self::Report => "report",
            Self::Job => "job",
            Self::Custom => "custom",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "table" => Some(Self::Table),
            "view" => Some(Self::View),
            "dataset" => Some(Self::Dataset),
            "file" => Some(Self::File),
            "report" => Some(Self::Report),
            "job" => Some(Self::Job),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LineageField {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub data_type: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub origin: FieldOrigin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FieldOrigin {
    Parsed,
    Declared,
    #[default]
    Unknown,
}

impl FieldOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Parsed => "parsed",
            Self::Declared => "declared",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LineageEdge {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub source_node_id: String,
    #[serde(default)]
    pub target_node_id: String,
    #[serde(default)]
    pub source_field_id: Option<String>,
    #[serde(default)]
    pub target_field_id: Option<String>,
    #[serde(default)]
    pub relation_type: RelationType,
    #[serde(default)]
    pub transform_type: Option<TransformType>,
    #[serde(default)]
    pub expression: Option<String>,
    #[serde(default)]
    pub evidence_type: EvidenceType,
    #[serde(default)]
    pub evidence_refs: Vec<EvidenceRef>,
    #[serde(default)]
    pub source_expression: Option<String>,
    #[serde(default)]
    pub parser_name: Option<String>,
    #[serde(default)]
    pub parser_version: Option<String>,
    #[serde(default)]
    pub ai_model: Option<String>,
    #[serde(default)]
    pub analysis_run_id: String,
    #[serde(default)]
    pub verification_status: VerificationStatus,
    #[serde(default)]
    pub inference_reason: Option<String>,
    #[serde(default)]
    pub confidence_level: ConfidenceLevel,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub reviewed_by: Option<String>,
    #[serde(default)]
    pub reviewed_at: Option<String>,
    #[serde(default)]
    pub review_note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RelationType {
    #[default]
    Other,
    Read,
    Write,
    FieldMapping,
    Rename,
    Transform,
    Aggregate,
    Join,
    DocumentReference,
}

impl RelationType {
    pub const ALL: &'static [Self] = &[
        Self::Read,
        Self::Write,
        Self::FieldMapping,
        Self::Rename,
        Self::Transform,
        Self::Aggregate,
        Self::Join,
        Self::DocumentReference,
        Self::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::FieldMapping => "field_mapping",
            Self::Rename => "rename",
            Self::Transform => "transform",
            Self::Aggregate => "aggregate",
            Self::Join => "join",
            Self::DocumentReference => "document_reference",
            Self::Other => "other",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value
            .trim()
            .to_ascii_lowercase()
            .replace(['-', ' '], "_")
            .as_str()
        {
            "read" => Some(Self::Read),
            "write" => Some(Self::Write),
            "field_mapping" | "mapping" => Some(Self::FieldMapping),
            "rename" => Some(Self::Rename),
            "transform" => Some(Self::Transform),
            "aggregate" => Some(Self::Aggregate),
            "join" => Some(Self::Join),
            "document_reference" | "document" => Some(Self::DocumentReference),
            "other" => Some(Self::Other),
            _ => None,
        }
    }

    pub fn is_field_level(self) -> bool {
        matches!(
            self,
            Self::FieldMapping | Self::Rename | Self::Transform | Self::Aggregate
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TransformType {
    Passthrough,
    Rename,
    Transform,
    Aggregate,
    #[default]
    Unknown,
}

impl TransformType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Passthrough => "passthrough",
            Self::Rename => "rename",
            Self::Transform => "transform",
            Self::Aggregate => "aggregate",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "passthrough" => Some(Self::Passthrough),
            "rename" => Some(Self::Rename),
            "transform" => Some(Self::Transform),
            "aggregate" => Some(Self::Aggregate),
            "unknown" => Some(Self::Unknown),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceType {
    #[default]
    ParserAst,
    FormulaReference,
    ExplicitMapping,
    DocumentReference,
    AiInference,
    HumanVerified,
    RuntimeObservation,
}

impl EvidenceType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ParserAst => "parser_ast",
            Self::FormulaReference => "formula_reference",
            Self::ExplicitMapping => "explicit_mapping",
            Self::DocumentReference => "document_reference",
            Self::AiInference => "ai_inference",
            Self::HumanVerified => "human_verified",
            Self::RuntimeObservation => "runtime_observation",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VerificationStatus {
    #[default]
    Parsed,
    Inferred,
    ReviewRequired,
    Accepted,
    Rejected,
    Superseded,
}

impl VerificationStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Parsed => "parsed",
            Self::Inferred => "inferred",
            Self::ReviewRequired => "review_required",
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
            Self::Superseded => "superseded",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "parsed" => Some(Self::Parsed),
            "inferred" => Some(Self::Inferred),
            "review_required" => Some(Self::ReviewRequired),
            "accepted" => Some(Self::Accepted),
            "rejected" => Some(Self::Rejected),
            "superseded" => Some(Self::Superseded),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ConfidenceLevel {
    High,
    Medium,
    #[default]
    Low,
}

impl ConfidenceLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }

    pub fn from_score(score: Option<f32>) -> Self {
        match score {
            Some(value) if value >= 0.8 => Self::High,
            Some(value) if value >= 0.5 => Self::Medium,
            _ => Self::Low,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct EvidenceRef {
    #[serde(default)]
    pub file_id: String,
    #[serde(default)]
    pub file_version: String,
    #[serde(default)]
    pub start_line: usize,
    #[serde(default)]
    pub end_line: usize,
    #[serde(default)]
    pub quote: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LineageIssue {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub severity: IssueSeverity,
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub file_id: Option<String>,
    #[serde(default)]
    pub line: Option<usize>,
    #[serde(default)]
    pub edge_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum IssueSeverity {
    #[default]
    Info,
    Warning,
    Error,
}

impl IssueSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct QualityReport {
    #[serde(default)]
    pub files_total: usize,
    #[serde(default)]
    pub files_parsed: usize,
    #[serde(default)]
    pub files_unparsed: usize,
    #[serde(default)]
    pub edges_parsed: usize,
    #[serde(default)]
    pub edges_inferred: usize,
    #[serde(default)]
    pub edges_review_required: usize,
    #[serde(default)]
    pub edges_rejected: usize,
    #[serde(default)]
    pub issues_count: usize,
    #[serde(default)]
    pub conflicts: usize,
    #[serde(default)]
    pub ambiguities: usize,
    #[serde(default)]
    pub coverage_note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GraphStatus {
    #[default]
    Draft,
    Saved,
}

impl GraphStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Saved => "saved",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LineageIndexFile {
    pub name: String,
    pub sha256: String,
    pub kind: FileKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LineageIndexEntry {
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
    pub status: GraphStatus,
    pub files: Vec<LineageIndexFile>,
    pub node_count: usize,
    pub edge_count: usize,
    pub issue_count: usize,
    pub edges_parsed: usize,
    pub edges_inferred: usize,
    pub edges_review_required: usize,
    pub coverage_note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineageIndex {
    pub version: u32,
    pub entries: Vec<LineageIndexEntry>,
}

impl Default for LineageIndex {
    fn default() -> Self {
        Self {
            version: LINEAGE_INDEX_VERSION,
            entries: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StaleChange {
    Changed,
    Missing,
}

impl StaleChange {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Changed => "changed",
            Self::Missing => "missing",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineageFileChange {
    pub name: String,
    pub recorded_sha256: String,
    #[serde(default)]
    pub current_sha256: Option<String>,
    pub change: StaleChange,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineageStaleInfo {
    pub id: String,
    pub name: String,
    pub stale: bool,
    #[serde(default)]
    pub changed_files: Vec<LineageFileChange>,
    pub checked_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineageReviewAction {
    Accept,
    Reject,
    Reopen,
}

impl LineageReviewAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Accept => "accept",
            Self::Reject => "reject",
            Self::Reopen => "reopen",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "accept" | "accepted" => Some(Self::Accept),
            "reject" | "rejected" => Some(Self::Reject),
            "reopen" | "reopened" => Some(Self::Reopen),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineageReview {
    pub edge_id: String,
    pub action: LineageReviewAction,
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

/// Stable edge id: the five identity parts joined with a pipe.
pub fn edge_id(
    source_node_id: &str,
    target_node_id: &str,
    source_field_id: Option<&str>,
    target_field_id: Option<&str>,
    relation_type: RelationType,
) -> String {
    format!(
        "{source_node_id}|{target_node_id}|{}|{}|{}",
        source_field_id.unwrap_or_default(),
        target_field_id.unwrap_or_default(),
        relation_type.as_str()
    )
}

/// Stable node id: lower-cased, unquoted, schema-qualified name.
pub fn node_id_for(name: &str) -> String {
    format!("t:{}", normalize_name(name))
}

/// Normalization used for node ids: lower case, quotes and backticks stripped, spaces collapsed.
pub fn normalize_name(name: &str) -> String {
    let stripped: String = name
        .chars()
        .filter(|ch| !matches!(ch, '`' | '"' | '\'' | '[' | ']'))
        .collect();
    let lowered = stripped.trim().to_ascii_lowercase();
    let mut out = String::with_capacity(lowered.len());
    let mut previous_dot = false;
    for ch in lowered.chars() {
        if ch.is_whitespace() {
            continue;
        }
        if ch == '.' {
            if previous_dot || out.is_empty() {
                continue;
            }
            previous_dot = true;
            out.push(ch);
            continue;
        }
        previous_dot = false;
        out.push(ch);
    }
    while out.ends_with('.') {
        out.pop();
    }
    out
}

/// Splits a possibly schema-qualified name into `(schema, table)` keeping the original casing.
pub fn split_schema(name: &str) -> (Option<String>, String) {
    let cleaned: String = name
        .chars()
        .filter(|ch| !matches!(ch, '`' | '"' | '\'' | '[' | ']'))
        .collect();
    let trimmed = cleaned.trim();
    match trimmed.rsplit_once('.') {
        Some((schema, table)) if !schema.trim().is_empty() && !table.trim().is_empty() => {
            (Some(schema.trim().to_string()), table.trim().to_string())
        }
        _ => (None, trimmed.to_string()),
    }
}

impl LineageGraph {
    /// A graph skeleton for one analysis run; nothing is saved until `save_graph`.
    pub fn new_draft(name: &str, analysis_run_id: &str, created_at: &str) -> Self {
        Self {
            schema_version: SCHEMA_VERSION.to_string(),
            id: String::new(),
            name: name.to_string(),
            created_at: created_at.to_string(),
            updated_at: created_at.to_string(),
            analysis_run_id: analysis_run_id.to_string(),
            files: Vec::new(),
            nodes: Vec::new(),
            edges: Vec::new(),
            issues: Vec::new(),
            quality: QualityReport::default(),
            status: GraphStatus::Draft,
            kb_ref: None,
        }
    }

    pub fn node(&self, id: &str) -> Option<&LineageNode> {
        self.nodes.iter().find(|node| node.id == id)
    }

    pub fn node_mut(&mut self, id: &str) -> Option<&mut LineageNode> {
        self.nodes.iter_mut().find(|node| node.id == id)
    }

    pub fn file(&self, file_id: &str) -> Option<&LineageFileRef> {
        self.files.iter().find(|file| file.file_id == file_id)
    }

    pub fn edge(&self, id: &str) -> Option<&LineageEdge> {
        self.edges.iter().find(|edge| edge.id == id)
    }

    pub fn edge_mut(&mut self, id: &str) -> Option<&mut LineageEdge> {
        self.edges.iter_mut().find(|edge| edge.id == id)
    }
}

/// Finds a field inside a node by case-insensitive name.
pub fn find_field<'a>(node: &'a LineageNode, name: &str) -> Option<&'a LineageField> {
    let target = name.to_ascii_lowercase();
    node.fields.iter().find(|field| {
        field.id.eq_ignore_ascii_case(name) || field.name.to_ascii_lowercase() == target
    })
}

/// Merges one field into a node, keeping the first declaration and never duplicating names.
pub fn merge_field(node: &mut LineageNode, field: LineageField) {
    if find_field(node, &field.id).is_some() {
        return;
    }
    node.fields.push(field);
}

pub fn field_origin_rank(origin: FieldOrigin) -> u8 {
    match origin {
        FieldOrigin::Parsed => 3,
        FieldOrigin::Declared => 2,
        FieldOrigin::Unknown => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_normalized_into_stable_node_ids() {
        assert_eq!(node_id_for("`DW`.`ODS_Order`"), "t:dw.ods_order");
        assert_eq!(node_id_for(" dw . ods_order "), "t:dw.ods_order");
        assert_eq!(node_id_for("\"Order\""), "t:order");
        assert_eq!(node_id_for("a..b"), "t:a.b");
    }

    #[test]
    fn schema_split_keeps_original_case() {
        assert_eq!(
            split_schema("DW.ODS_Order"),
            (Some("DW".to_string()), "ODS_Order".to_string())
        );
        assert_eq!(split_schema("orders"), (None, "orders".to_string()));
        assert_eq!(
            split_schema("`dw`.`t`"),
            (Some("dw".to_string()), "t".to_string())
        );
    }

    #[test]
    fn edge_ids_are_stable_and_distinguish_missing_fields() {
        let a = edge_id(
            "t:a",
            "t:b",
            Some("id"),
            Some("id"),
            RelationType::FieldMapping,
        );
        assert_eq!(a, "t:a|t:b|id|id|field_mapping");
        let b = edge_id("t:a", "t:b", None, None, RelationType::Read);
        assert_eq!(b, "t:a|t:b|||read");
        assert_ne!(a, b);
    }

    #[test]
    fn enum_names_round_trip() {
        for kind in FileKind::ALL {
            assert_eq!(FileKind::parse(kind.as_str()), Some(*kind));
        }
        for relation in RelationType::ALL {
            assert_eq!(RelationType::parse(relation.as_str()), Some(*relation));
        }
        for status in [
            VerificationStatus::Parsed,
            VerificationStatus::Inferred,
            VerificationStatus::ReviewRequired,
            VerificationStatus::Accepted,
            VerificationStatus::Rejected,
            VerificationStatus::Superseded,
        ] {
            assert_eq!(
                VerificationStatus::parse(status.as_str()),
                Some(status),
                "{}",
                status.as_str()
            );
        }
        assert_eq!(
            TransformType::parse("passthrough"),
            Some(TransformType::Passthrough)
        );
        assert_eq!(
            LineageReviewAction::parse("Reject"),
            Some(LineageReviewAction::Reject)
        );
        assert_eq!(NodeKind::parse("dataset"), Some(NodeKind::Dataset));
        assert_eq!(
            ConfidenceLevel::from_score(Some(0.9)),
            ConfidenceLevel::High
        );
        assert_eq!(
            ConfidenceLevel::from_score(Some(0.6)),
            ConfidenceLevel::Medium
        );
        assert_eq!(ConfidenceLevel::from_score(None), ConfidenceLevel::Low);
    }

    #[test]
    fn serde_names_are_snake_case_and_missing_fields_default() {
        assert_eq!(
            serde_json::to_string(&RelationType::FieldMapping).unwrap(),
            "\"field_mapping\""
        );
        assert_eq!(
            serde_json::to_string(&VerificationStatus::ReviewRequired).unwrap(),
            "\"review_required\""
        );
        assert_eq!(
            serde_json::to_string(&FileKind::Excel).unwrap(),
            "\"excel\""
        );
        let graph: LineageGraph = serde_json::from_str("{}").unwrap();
        assert_eq!(graph.nodes.len(), 0);
        assert_eq!(graph.status, GraphStatus::Draft);
    }

    #[test]
    fn fields_merge_without_duplicates() {
        let mut node = LineageNode {
            id: "t:orders".to_string(),
            name: "orders".to_string(),
            ..LineageNode::default()
        };
        merge_field(
            &mut node,
            LineageField {
                id: "ID".to_string(),
                name: "ID".to_string(),
                origin: FieldOrigin::Declared,
                ..LineageField::default()
            },
        );
        merge_field(
            &mut node,
            LineageField {
                id: "id".to_string(),
                name: "id".to_string(),
                origin: FieldOrigin::Parsed,
                ..LineageField::default()
            },
        );
        merge_field(
            &mut node,
            LineageField {
                id: "amount".to_string(),
                name: "amount".to_string(),
                ..LineageField::default()
            },
        );
        assert_eq!(node.fields.len(), 2);
        assert!(find_field(&node, "Id").is_some());
        assert!(find_field(&node, "missing").is_none());
    }
}
