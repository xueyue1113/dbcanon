use serde::{Deserialize, Serialize};

pub const ASSETS_SCHEMA_VERSION: &str = "v0.01";

pub fn is_temporary_object(name: &str) -> bool {
    const PREFIXES: [&str; 6] = ["tmp", "test", "tasher", "bak", "backup", "ceshi"];
    const MARKERS: [&str; 7] = [
        "_tmp", "_test", "_tasher", "_bak", "_backup", "_ceshi", "_copy",
    ];
    let lower = name.to_ascii_lowercase();
    PREFIXES.iter().any(|prefix| lower.starts_with(prefix))
        || MARKERS.iter().any(|marker| lower.contains(marker))
}

pub const GAP_MISSING_TABLE_COMMENT: &str = "missing_table_comment";
pub const GAP_MISSING_COLUMN_COMMENT: &str = "missing_column_comment";
pub const GAP_DUPLICATE_TABLE_NAME: &str = "duplicate_table_name";
pub const GAP_CROSS_TABLE_FIELD: &str = "cross_table_field_name";
pub const GAP_SQL_PARSE_FAILURE: &str = "sql_parse_failure";
pub const GAP_SOURCE_FAILURE: &str = "source_failure";
pub const GAP_METRIC_CONFLICT: &str = "metric_conflict";
pub const GAP_SAME_COMMENT_DIFFERENT_DATA: &str = "same_comment_different_data";
pub const GAP_SAME_NAME_DIFFERENT_MEANING: &str = "same_name_different_meaning";
pub const GAP_OTHER_ISSUE: &str = "other_issue";

pub const SEVERITY_HIGH: &str = "high";
pub const SEVERITY_MEDIUM: &str = "medium";
pub const SEVERITY_LOW: &str = "low";

pub const ACTION_IMMEDIATE: &str = "immediate";
pub const ACTION_BATCH: &str = "batch";
pub const ACTION_REVIEW: &str = "review";

pub const GROUP_ACTIONABLE: &str = "actionable";
pub const GROUP_REVIEW: &str = "review";

pub const PRIORITY_P0: &str = "P0";
pub const PRIORITY_P1: &str = "P1";
pub const PRIORITY_P2: &str = "P2";

pub const ACTION_FIX_PARSE: &str = "重新解析视图";
pub const ACTION_FIX_SOURCE: &str = "修复来源读取";
pub const ACTION_ADD_TABLE_COMMENT: &str = "补表注释";
pub const ACTION_ADD_COLUMN_COMMENT: &str = "补字段注释";
pub const ACTION_CONFIRM_METRIC: &str = "确认指标口径";
pub const ACTION_CONFIRM_SAME_NAME: &str = "确认同名含义";
pub const ACTION_REVIEW_SEMANTICS: &str = "复核语义冲突";
pub const ACTION_SPLIT_DUPLICATE: &str = "区分同名对象";

pub const COMMENT_PRESENT: &str = "已注释";
pub const COMMENT_MISSING: &str = "缺注释";

pub const SOURCE_SNAPSHOT_FILE: &str = "snapshot_file";
pub const SOURCE_CONNECTION: &str = "connection";
pub const SOURCE_KNOWLEDGE_BASE: &str = "knowledge_base";

pub const UNREPRESENTABLE_TABLE: &str = "table";
pub const UNREPRESENTABLE_FIELD: &str = "field";
pub const UNREPRESENTABLE_ROUTINE: &str = "routine";
pub const UNREPRESENTABLE_PROFILE: &str = "profile";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldInventoryRow {
    pub table: String,
    pub object_kind: String,
    pub table_comment: Option<String>,
    pub ordinal: usize,
    pub column: String,
    pub data_type: String,
    pub nullable: bool,
    pub column_comment: Option<String>,
    pub comment_status: String,
    pub same_name_table_count: usize,
    pub primary_key: bool,
    pub unique: bool,
    pub comment_source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GapEntry {
    pub id: String,
    pub kind: String,
    pub group: String,
    pub priority: String,
    pub action: String,
    pub severity: String,
    pub actionability: String,
    pub subject: String,
    pub detail: String,
    pub count: usize,
    pub temporary: bool,
    pub related: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GapSummary {
    pub missing_table_comments: usize,
    pub missing_column_comments: usize,
    pub duplicate_table_names: usize,
    pub cross_table_field_names: usize,
    pub parse_failures: usize,
    pub source_failures: usize,
    pub metric_conflicts: usize,
    pub semantic_issues: usize,
    pub actionable_total: usize,
    pub review_total: usize,
    pub review_listed: usize,
    pub total: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GapReport {
    pub schema_version: String,
    pub headline: usize,
    pub summary: GapSummary,
    pub actionable: Vec<GapEntry>,
    pub review: Vec<GapEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AssetCounts {
    pub tables: usize,
    pub views: usize,
    pub fields: usize,
    pub commented_fields: usize,
    pub missing_field_comments: usize,
    pub commented_tables: usize,
    pub missing_table_comments: usize,
    pub distinct_field_names: usize,
    pub cross_table_field_names: usize,
    pub concepts: usize,
    pub metrics: usize,
    pub issues: usize,
    pub gaps: usize,
    pub review_candidates: usize,
    pub review_candidates_listed: usize,
    pub temporary_objects: usize,
    pub parseable_views: usize,
    pub view_definitions_missing: usize,
    pub primary_key_fields: usize,
    pub unique_fields: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewInfo {
    pub name: String,
    pub field_count: usize,
    pub definition_status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SameNameField {
    pub column: String,
    pub table_count: usize,
    pub tables: Vec<String>,
    pub data_types: Vec<String>,
    pub comments: Vec<String>,
}

pub const VIEW_DEFINITION_PARSEABLE: &str = "可解析";
pub const VIEW_DEFINITION_MISSING: &str = "缺失";
pub const VIEW_DEFINITION_UNPARSEABLE: &str = "不可解析";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetFile {
    pub path: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetSource {
    pub kind: String,
    pub label: String,
    pub dialect: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnrepresentableItem {
    pub kind: String,
    pub subject: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetManifest {
    pub schema_version: String,
    pub tool_version: String,
    pub generated_at: String,
    pub elapsed_ms: u64,
    pub source: AssetSource,
    pub counts: AssetCounts,
    pub files: Vec<AssetFile>,
    pub unrepresentable: Vec<UnrepresentableItem>,
    pub notes: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gap_entry_round_trips_through_json() {
        let entry = GapEntry {
            id: "gap_missing_table_comment_1".to_string(),
            kind: GAP_MISSING_TABLE_COMMENT.to_string(),
            group: GROUP_ACTIONABLE.to_string(),
            priority: PRIORITY_P1.to_string(),
            action: ACTION_ADD_TABLE_COMMENT.to_string(),
            severity: SEVERITY_HIGH.to_string(),
            actionability: ACTION_IMMEDIATE.to_string(),
            subject: "CUSTOMERS".to_string(),
            detail: "表缺少注释".to_string(),
            count: 1,
            temporary: false,
            related: Vec::new(),
        };
        let text = serde_json::to_string(&entry).unwrap();
        assert_eq!(serde_json::from_str::<GapEntry>(&text).unwrap(), entry);
    }

    #[test]
    fn a_gap_report_keeps_the_two_groups_apart() {
        let report = GapReport {
            schema_version: ASSETS_SCHEMA_VERSION.to_string(),
            headline: 1,
            summary: GapSummary {
                actionable_total: 1,
                review_total: 1,
                review_listed: 1,
                total: 2,
                ..GapSummary::default()
            },
            actionable: vec![GapEntry {
                id: "gap_missing_table_comment_1".to_string(),
                kind: GAP_MISSING_TABLE_COMMENT.to_string(),
                group: GROUP_ACTIONABLE.to_string(),
                priority: PRIORITY_P1.to_string(),
                action: ACTION_ADD_TABLE_COMMENT.to_string(),
                severity: SEVERITY_HIGH.to_string(),
                actionability: ACTION_IMMEDIATE.to_string(),
                subject: "CUSTOMERS".to_string(),
                detail: "表缺少注释".to_string(),
                count: 1,
                temporary: false,
                related: Vec::new(),
            }],
            review: vec![GapEntry {
                id: "gap_cross_table_field_name_1".to_string(),
                kind: GAP_CROSS_TABLE_FIELD.to_string(),
                group: GROUP_REVIEW.to_string(),
                priority: PRIORITY_P2.to_string(),
                action: ACTION_CONFIRM_SAME_NAME.to_string(),
                severity: SEVERITY_LOW.to_string(),
                actionability: ACTION_REVIEW.to_string(),
                subject: "customer_no".to_string(),
                detail: "字段名出现在 4 张表中".to_string(),
                count: 4,
                temporary: false,
                related: Vec::new(),
            }],
        };
        let text = serde_json::to_string(&report).unwrap();
        assert_eq!(serde_json::from_str::<GapReport>(&text).unwrap(), report);
        assert_eq!(report.headline, report.summary.actionable_total);
        assert_eq!(report.actionable.len(), 1);
        assert_eq!(report.review.len(), 1);
    }

    #[test]
    fn manifest_round_trips_with_unrepresentable_items() {
        let manifest = AssetManifest {
            schema_version: ASSETS_SCHEMA_VERSION.to_string(),
            tool_version: "0.1.0".to_string(),
            generated_at: "2026-12-09T00:00:00Z".to_string(),
            elapsed_ms: 12,
            source: AssetSource {
                kind: SOURCE_SNAPSHOT_FILE.to_string(),
                label: "snapshot.json".to_string(),
                dialect: "doris".to_string(),
            },
            counts: AssetCounts {
                tables: 4,
                views: 2,
                fields: 18,
                ..AssetCounts::default()
            },
            files: vec![AssetFile {
                path: "registry.yaml".to_string(),
                bytes: 10,
            }],
            unrepresentable: vec![UnrepresentableItem {
                kind: UNREPRESENTABLE_TABLE.to_string(),
                subject: "dup".to_string(),
                reason: "duplicate table name".to_string(),
            }],
            notes: vec!["note".to_string()],
        };
        let text = serde_json::to_string(&manifest).unwrap();
        assert_eq!(
            serde_json::from_str::<AssetManifest>(&text).unwrap(),
            manifest
        );
    }

    #[test]
    fn default_counts_are_zeroed() {
        let counts = AssetCounts::default();
        assert_eq!(counts.tables, 0);
        assert_eq!(counts.fields, 0);
        assert_eq!(counts.gaps, 0);
        assert_eq!(counts.review_candidates, 0);
        assert_eq!(counts.temporary_objects, 0);
    }
}
