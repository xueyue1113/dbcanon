use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::governance::SecurityLevel;

pub const STANDARDS_SCHEMA_VERSION: &str = "1.0";

fn default_schema_version() -> String {
    STANDARDS_SCHEMA_VERSION.to_string()
}

fn default_active_status() -> String {
    "active".to_string()
}

fn default_true() -> bool {
    true
}

fn default_cardinality() -> String {
    "n:1".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordRoot {
    pub root: String,
    pub cn_name: String,
    pub en_name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forbidden_abbrs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlossaryTerm {
    pub id: String,
    pub cn_name: String,
    pub en_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub abbr: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roots: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub definition: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub synonyms: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forbidden_words: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_level: Option<SecurityLevel>,
    #[serde(default = "default_active_status")]
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlossaryDocument {
    #[serde(default = "default_schema_version")]
    pub schema_version: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roots: Vec<WordRoot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terms: Vec<GlossaryTerm>,
}

impl Default for GlossaryDocument {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            roots: Vec::new(),
            terms: Vec::new(),
        }
    }
}

impl GlossaryDocument {
    pub fn normalize_sorted(&mut self) {
        if self.schema_version.trim().is_empty() {
            self.schema_version = default_schema_version();
        }
        for root in &mut self.roots {
            root.forbidden_abbrs.sort();
            root.forbidden_abbrs.dedup();
        }
        self.roots.sort_by(|a, b| {
            a.root
                .to_ascii_lowercase()
                .cmp(&b.root.to_ascii_lowercase())
        });
        for term in &mut self.terms {
            term.roots.sort();
            term.roots.dedup();
            term.synonyms.sort();
            term.synonyms.dedup();
            term.forbidden_words.sort();
            term.forbidden_words.dedup();
        }
        self.terms.sort_by_key(|a| a.id.to_ascii_lowercase());
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeValue {
    pub code: String,
    pub label: String,
    #[serde(default = "default_true")]
    pub active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deprecated_to: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Codeset {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<CodeValue>,
    #[serde(default = "default_active_status")]
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodesetDocument {
    #[serde(default = "default_schema_version")]
    pub schema_version: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub codesets: Vec<Codeset>,
}

impl Default for CodesetDocument {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            codesets: Vec::new(),
        }
    }
}

impl CodesetDocument {
    pub fn normalize_sorted(&mut self) {
        if self.schema_version.trim().is_empty() {
            self.schema_version = default_schema_version();
        }
        for cs in &mut self.codesets {
            cs.values.sort_by(|a, b| a.code.cmp(&b.code));
        }
        self.codesets.sort_by_key(|a| a.id.to_ascii_lowercase());
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MetricKind {
    #[default]
    Atomic,
    Derived,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetricSpec {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: MetricKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub formula_sql: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_sql: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub base_tables: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(default = "default_active_status")]
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetricsDocument {
    #[serde(default = "default_schema_version")]
    pub schema_version: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub metrics: Vec<MetricSpec>,
}

impl Default for MetricsDocument {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            metrics: Vec::new(),
        }
    }
}

impl MetricsDocument {
    pub fn normalize_sorted(&mut self) {
        if self.schema_version.trim().is_empty() {
            self.schema_version = default_schema_version();
        }
        for metric in &mut self.metrics {
            metric.modifiers.sort();
            metric.modifiers.dedup();
            metric.base_tables.sort();
            metric.base_tables.dedup();
        }
        self.metrics.sort_by_key(|a| a.id.to_ascii_lowercase());
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayerSpec {
    pub code: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prefixes: Vec<String>,
    pub order: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_upstream: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl_days: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubjectDomain {
    pub code: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prefixes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayersDocument {
    #[serde(default = "default_schema_version")]
    pub schema_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub naming_template: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<LayerSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub domains: Vec<SubjectDomain>,
}

impl Default for LayersDocument {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            naming_template: None,
            layers: Vec::new(),
            domains: Vec::new(),
        }
    }
}

impl LayersDocument {
    pub fn normalize_sorted(&mut self) {
        if self.schema_version.trim().is_empty() {
            self.schema_version = default_schema_version();
        }
        for layer in &mut self.layers {
            layer.prefixes.sort();
            layer.prefixes.dedup();
            layer.allowed_upstream.sort();
            layer.allowed_upstream.dedup();
        }
        self.layers
            .sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.code.cmp(&b.code)));
        for domain in &mut self.domains {
            domain.prefixes.sort();
            domain.prefixes.dedup();
        }
        self.domains.sort_by(|a, b| {
            a.code
                .to_ascii_lowercase()
                .cmp(&b.code.to_ascii_lowercase())
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RelationStatus {
    #[default]
    Confirmed,
    Rejected,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum TableModelRole {
    FactTxn,
    FactSnapshot,
    Dim,
    DimScd2,
    Bridge,
    #[default]
    Other,
}

impl TableModelRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FactTxn => "fact_txn",
            Self::FactSnapshot => "fact_snapshot",
            Self::Dim => "dim",
            Self::DimScd2 => "dim_scd2",
            Self::Bridge => "bridge",
            Self::Other => "other",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogicalRelation {
    pub from_table: String,
    pub from_column: String,
    pub to_table: String,
    pub to_column: String,
    #[serde(default = "default_cardinality")]
    pub cardinality: String,
    #[serde(default)]
    pub status: RelationStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableGrainSpec {
    pub table: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grain_columns: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_role: Option<TableModelRole>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelationsDocument {
    #[serde(default = "default_schema_version")]
    pub schema_version: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<LogicalRelation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grains: Vec<TableGrainSpec>,
}

impl Default for RelationsDocument {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            relations: Vec::new(),
            grains: Vec::new(),
        }
    }
}

impl RelationsDocument {
    pub fn normalize_sorted(&mut self) {
        if self.schema_version.trim().is_empty() {
            self.schema_version = default_schema_version();
        }
        self.relations.sort_by(|a, b| {
            a.from_table
                .to_ascii_lowercase()
                .cmp(&b.from_table.to_ascii_lowercase())
                .then_with(|| {
                    a.from_column
                        .to_ascii_lowercase()
                        .cmp(&b.from_column.to_ascii_lowercase())
                })
                .then_with(|| {
                    a.to_table
                        .to_ascii_lowercase()
                        .cmp(&b.to_table.to_ascii_lowercase())
                })
                .then_with(|| {
                    a.to_column
                        .to_ascii_lowercase()
                        .cmp(&b.to_column.to_ascii_lowercase())
                })
        });
        for grain in &mut self.grains {
            grain.grain_columns.sort();
            grain.grain_columns.dedup();
        }
        self.grains.sort_by(|a, b| {
            a.table
                .to_ascii_lowercase()
                .cmp(&b.table.to_ascii_lowercase())
        });
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnerGroup {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub handles: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub domains: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnerMember {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub im_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnersDocument {
    #[serde(default = "default_schema_version")]
    pub schema_version: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<OwnerGroup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<OwnerMember>,
}

impl Default for OwnersDocument {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            groups: Vec::new(),
            members: Vec::new(),
        }
    }
}

impl OwnersDocument {
    pub fn normalize_sorted(&mut self) {
        if self.schema_version.trim().is_empty() {
            self.schema_version = default_schema_version();
        }
        for group in &mut self.groups {
            group.handles.sort();
            group.handles.dedup();
            group.domains.sort();
            group.domains.dedup();
        }
        self.groups.sort_by_key(|a| a.id.to_ascii_lowercase());
        for member in &mut self.members {
            member.groups.sort();
            member.groups.dedup();
        }
        self.members.sort_by_key(|a| a.id.to_ascii_lowercase());
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StandardsBundle {
    #[serde(default)]
    pub glossary: GlossaryDocument,
    #[serde(default)]
    pub codesets: CodesetDocument,
    #[serde(default)]
    pub metrics: MetricsDocument,
    #[serde(default)]
    pub layers: LayersDocument,
    #[serde(default)]
    pub relations: RelationsDocument,
    #[serde(default)]
    pub owners: OwnersDocument,
}

impl StandardsBundle {
    pub fn normalize_sorted(&mut self) {
        self.glossary.normalize_sorted();
        self.codesets.normalize_sorted();
        self.metrics.normalize_sorted();
        self.layers.normalize_sorted();
        self.relations.normalize_sorted();
        self.owners.normalize_sorted();
    }

    pub fn is_empty(&self) -> bool {
        self.glossary.roots.is_empty()
            && self.glossary.terms.is_empty()
            && self.codesets.codesets.is_empty()
            && self.metrics.metrics.is_empty()
            && self.layers.layers.is_empty()
            && self.layers.domains.is_empty()
            && self.relations.relations.is_empty()
            && self.relations.grains.is_empty()
            && self.owners.groups.is_empty()
            && self.owners.members.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandardLintFinding {
    pub severity: String,
    pub rule_code: String,
    pub table: String,
    pub column: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct StandardLintReport {
    pub root_compliance_pct: f64,
    pub codeset_match_pct: f64,
    pub metric_valid_pct: f64,
    pub field_score_pct: f64,
    #[serde(default)]
    pub by_rule: BTreeMap<String, usize>,
    #[serde(default)]
    pub findings: Vec<StandardLintFinding>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InferredRelation {
    pub from_table: String,
    pub from_column: String,
    pub to_table: String,
    pub to_column: String,
    pub cardinality: String,
    pub confidence: f64,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<RelationStatus>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelRoleAssignment {
    pub table: String,
    pub role: TableModelRole,
    pub confidence: f64,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelFinding {
    pub severity: String,
    pub rule_code: String,
    pub table: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ModelCheckReport {
    #[serde(default)]
    pub roles: Vec<ModelRoleAssignment>,
    #[serde(default)]
    pub inferred_relations: Vec<InferredRelation>,
    #[serde(default)]
    pub findings: Vec<ModelFinding>,
    pub health_score_pct: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BreakingChangeKind {
    TableDropped,
    ColumnDropped,
    TypeChanged,
    TypeNarrowed,
    NullableToNotNull,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaDiffChange {
    pub breaking: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<BreakingChangeKind>,
    pub table: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SchemaDiffImpact {
    pub is_breaking: bool,
    pub breaking_count: usize,
    pub compatible_count: usize,
    #[serde(default)]
    pub changes: Vec<SchemaDiffChange>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusMatrixCell {
    pub process_or_fact: String,
    pub dimension: String,
    pub linked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_column: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayerHealthRow {
    pub layer: String,
    pub table_count: usize,
    pub column_count: usize,
    pub comment_rate_pct: f64,
    pub violation_count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct WarehouseAuditReport {
    #[serde(default)]
    pub layer_health: Vec<LayerHealthRow>,
    #[serde(default)]
    pub layer_violations: Vec<String>,
    #[serde(default)]
    pub cycle_paths: Vec<Vec<String>>,
    #[serde(default)]
    pub orphan_tables: Vec<String>,
    #[serde(default)]
    pub naming_issues: Vec<ModelFinding>,
    pub max_hop_depth: usize,
    pub hop_depth_risk: bool,
    #[serde(default)]
    pub bus_matrix: Vec<BusMatrixCell>,
    #[serde(default)]
    pub unlayered_tables: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoreDimension {
    pub key: String,
    pub label: String,
    pub score: f64,
    pub weight: f64,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct GovernanceScorecard {
    #[serde(default)]
    pub dimensions: Vec<ScoreDimension>,
    pub total: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GovernanceSemanticChange {
    pub kind: String,
    pub table: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GovernanceSemanticDiff {
    #[serde(default)]
    pub changes: Vec<GovernanceSemanticChange>,
    pub has_changes: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standards_bundle_normalizes_and_round_trips_yaml() {
        let mut bundle = StandardsBundle::default();
        bundle.glossary.roots.push(WordRoot {
            root: "usr".to_string(),
            cn_name: "用户".to_string(),
            en_name: "user".to_string(),
            forbidden_abbrs: vec!["u".to_string(), "usr".to_string(), "u".to_string()],
        });
        bundle.glossary.roots.push(WordRoot {
            root: "amt".to_string(),
            cn_name: "金额".to_string(),
            en_name: "amount".to_string(),
            forbidden_abbrs: vec![],
        });
        bundle.normalize_sorted();
        assert_eq!(bundle.glossary.roots[0].root, "amt");
        assert_eq!(bundle.glossary.roots[1].forbidden_abbrs, vec!["u", "usr"]);
        let json = serde_json::to_string(&bundle).expect("serialize");
        let parsed: StandardsBundle = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(bundle, parsed);
    }
}
