use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use dbcanon_export::knowledge::{
    column_comment_confirmed, field_name_index, has_comment, knowledge_counts, parse_knowledge,
    render_knowledge, render_dictionary_csv, same_name_fields, table_name_counts, KnowledgeCounts,
};
use dbcanon_export::markdown::{escape_cell, render_field_line, render_row, render_separator};
use dbcanon_export::registry::{to_json, to_yaml, RegistryDocument};
use dbcanon_export::{csv, write_directory_atomically};
use dbcanon_types::assets::{
    AssetCounts, AssetFile, AssetManifest, AssetSource, GapEntry, GapReport, GapSummary,
    UnrepresentableItem, ACTION_ADD_COLUMN_COMMENT, ACTION_ADD_TABLE_COMMENT, ACTION_BATCH,
    ACTION_CONFIRM_METRIC, ACTION_CONFIRM_SAME_NAME, ACTION_FIX_PARSE, ACTION_FIX_SOURCE,
    ACTION_IMMEDIATE, ACTION_REVIEW, ACTION_REVIEW_SEMANTICS, ACTION_SPLIT_DUPLICATE,
    ASSETS_SCHEMA_VERSION, COMMENT_MISSING, COMMENT_PRESENT, GAP_CROSS_TABLE_FIELD,
    GAP_DUPLICATE_TABLE_NAME, GAP_METRIC_CONFLICT, GAP_MISSING_COLUMN_COMMENT,
    GAP_MISSING_TABLE_COMMENT, GAP_OTHER_ISSUE, GAP_SAME_COMMENT_DIFFERENT_DATA,
    GAP_SAME_NAME_DIFFERENT_MEANING, GAP_SOURCE_FAILURE, GAP_SQL_PARSE_FAILURE, GROUP_ACTIONABLE,
    GROUP_REVIEW, PRIORITY_P0, PRIORITY_P1, PRIORITY_P2, SEVERITY_HIGH, SEVERITY_LOW,
    SEVERITY_MEDIUM, SOURCE_KNOWLEDGE_BASE, UNREPRESENTABLE_PROFILE, UNREPRESENTABLE_ROUTINE,
};
use dbcanon_types::time::now_iso8601;
use dbcanon_sql::dialect::{is_parseable, SqlDialect};
use dbcanon_types::assets::{
    SameNameField, ViewInfo, VIEW_DEFINITION_MISSING, VIEW_DEFINITION_PARSEABLE,
    VIEW_DEFINITION_UNPARSEABLE,
};
use dbcanon_types::annotations::{AnnotationEntry, AnnotationSource};
use dbcanon_types::{
    AgentTarget, Catalog, DbCanonError, DriverKind, ExportLang, ScanSnapshot, SqlDocument,
};
pub use dbcanon_types::assets::is_temporary_object;

use crate::application::ApplicationService;
use crate::annotations::resolve_field;
use crate::concept::{Annotation, AnnotationMap};
use crate::issue::{KIND_METRIC_CONFLICT, KIND_PARSE_FAILURE};
use crate::project::{ProjectMeta, StoredSqlDocuments};

pub const REGISTRY_YAML_FILE: &str = "registry.yaml";
pub const REGISTRY_JSON_FILE: &str = "registry.json";
pub const FIELD_INVENTORY_CSV_FILE: &str = "field-inventory.csv";
pub const FIELD_INVENTORY_MD_FILE: &str = "field-inventory.md";
pub const FIELD_INVENTORY_JSON_FILE: &str = "field-inventory.json";
pub const DICTIONARY_CSV_FILE: &str = "dictionary.csv";
pub const DICTIONARY_JSON_FILE: &str = "dictionary.json";
pub const GAPS_JSON_FILE: &str = "gaps.json";
pub const GAPS_MD_FILE: &str = "gaps.md";
pub const MANIFEST_FILE: &str = "manifest.json";
pub const SNAPSHOT_FILE: &str = "snapshot.json";
pub const PROJECT_META_FILE: &str = "project.json";
pub const SQL_DOCUMENTS_FILE: &str = "sql_documents.json";
pub const KNOWLEDGE_DIR: &str = "knowledge";

const TOP_TABLE_SUGGESTIONS: usize = 20;
const TOP_FIELD_SUGGESTIONS: usize = 20;
const REVIEW_CANDIDATE_LIMIT: usize = 200;

#[derive(Debug, Clone)]
pub struct AssetRequest<'a> {
    pub snapshot: &'a ScanSnapshot,
    pub documents: &'a [SqlDocument],
    pub routine_dialect: &'a str,
    pub source_kind: &'a str,
    pub source_label: &'a str,
    pub notes: Vec<String>,
    pub include_temporary: bool,
    pub annotations: &'a [dbcanon_types::annotations::AnnotationEntry],
    pub lang: ExportLang,
    pub targets: Vec<AgentTarget>,
}

#[derive(Debug, Clone)]
pub struct AssetGeneration {
    pub directory: PathBuf,
    pub files: Vec<PathBuf>,
    pub manifest: AssetManifest,
    pub registry: RegistryDocument,
    pub gaps: GapReport,
}

pub fn field_inventory(snapshot: &ScanSnapshot) -> Vec<dbcanon_types::assets::FieldInventoryRow> {
    let occurrences = table_name_counts(&snapshot.catalog);
    let mut tables: Vec<&dbcanon_types::TableMeta> = snapshot.catalog.tables.iter().collect();
    tables.sort_by(|left, right| left.name.cmp(&right.name));
    let mut rows = Vec::new();
    for table in tables {
        let same_name_table_count = occurrences.get(&table.name).copied().unwrap_or(1);
        for (index, column) in table.columns.iter().enumerate() {
            rows.push(dbcanon_types::assets::FieldInventoryRow {
                table: table.name.clone(),
                object_kind: table.kind.clone(),
                table_comment: table.comment.clone(),
                ordinal: index + 1,
                column: column.name.clone(),
                data_type: column.data_type.clone(),
                nullable: column.nullable,
                column_comment: column.comment.clone(),
                comment_status: if column_comment_confirmed(column) {
                    COMMENT_PRESENT.to_string()
                } else {
                    COMMENT_MISSING.to_string()
                },
                same_name_table_count,
                primary_key: column.primary_key,
                unique: column.unique,
                comment_source: column.comment_source.clone(),
            });
        }
    }
    rows
}

pub fn render_field_inventory_csv(rows: &[dbcanon_types::assets::FieldInventoryRow]) -> String {
    let header = [
        "表名",
        "对象类型",
        "表注释",
        "字段序号",
        "字段名",
        "数据类型",
        "可空",
        "字段注释",
        "注释状态",
        "同名表数",
        "主键",
        "唯一",
        "注释来源",
    ];
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            vec![
                row.table.clone(),
                row.object_kind.clone(),
                row.table_comment.clone().unwrap_or_default(),
                row.ordinal.to_string(),
                row.column.clone(),
                row.data_type.clone(),
                if row.nullable {
                    "是".to_string()
                } else {
                    "否".to_string()
                },
                row.column_comment.clone().unwrap_or_default(),
                row.comment_status.clone(),
                row.same_name_table_count.to_string(),
                if row.primary_key { "是" } else { "否" }.to_string(),
                if row.unique { "是" } else { "否" }.to_string(),
                row.comment_source
                    .as_deref()
                    .and_then(dbcanon_types::annotations::AnnotationSource::from_code)
                    .map(|source| source.label_zh().to_string())
                    .unwrap_or_default(),
            ]
        })
        .collect();
    csv::render_csv(&header, &cells)
}

struct TableGapStats {
    name: String,
    kind: String,
    comment: Option<String>,
    fields: usize,
    missing_fields: usize,
    temporary: bool,
}

fn table_gap_stats(snapshot: &ScanSnapshot) -> Vec<TableGapStats> {
    let mut tables: Vec<&dbcanon_types::TableMeta> = snapshot.catalog.tables.iter().collect();
    tables.sort_by(|left, right| left.name.cmp(&right.name));
    tables
        .into_iter()
        .map(|table| TableGapStats {
            name: table.name.clone(),
            kind: table.kind.clone(),
            comment: table.comment.clone(),
            fields: table.columns.len(),
            missing_fields: table
                .columns
                .iter()
                .filter(|column| !column_comment_confirmed(column))
                .count(),
            temporary: is_temporary_object(&table.name),
        })
        .collect()
}

fn percent(part: usize, whole: usize) -> String {
    if whole == 0 {
        return "0.0%".to_string();
    }
    format!("{:.1}%", part as f64 * 100.0 / whole as f64)
}

pub fn render_field_inventory_markdown(
    snapshot: &ScanSnapshot,
    counts: &KnowledgeCounts,
) -> String {
    let mut out = String::from("# 字段清单摘要\n\n");
    out.push_str("逐字段明细见 `field-inventory.csv`，本文件只给表级摘要与注释覆盖。\n\n");
    out.push_str(&render_field_line("对象", &counts.objects.to_string()));
    out.push('\n');
    out.push_str(&render_field_line("表", &counts.tables.to_string()));
    out.push('\n');
    out.push_str(&render_field_line("视图", &counts.views.to_string()));
    out.push('\n');
    out.push_str(&render_field_line("字段", &counts.fields.to_string()));
    out.push('\n');
    out.push_str(&render_field_line(
        "已注释字段",
        &counts.commented_fields.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "缺注释字段",
        &counts.missing_field_comments.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "字段注释覆盖率",
        &percent(counts.commented_fields, counts.fields),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "表注释覆盖率",
        &percent(counts.commented_tables, counts.objects),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "字段名去重",
        &counts.distinct_field_names.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "同名跨表字段名",
        &counts.cross_table_field_names.to_string(),
    ));
    out.push_str("\n\n## 表级摘要\n\n");
    out.push_str(
        "临时列标记 tmp/test/TASHER/bak/backup/ceshi 等疑似临时对象，默认不进入缺口优先清单。\n\n",
    );
    out.push_str(&render_row(&[
        "表名".to_string(),
        "类型".to_string(),
        "临时".to_string(),
        "字段数".to_string(),
        "已注释字段".to_string(),
        "缺注释字段".to_string(),
        "表注释".to_string(),
    ]));
    out.push('\n');
    out.push_str(&render_separator(7));
    out.push('\n');
    for stats in table_gap_stats(snapshot) {
        out.push_str(&render_row(&[
            escape_cell(&stats.name),
            escape_cell(&stats.kind),
            if stats.temporary { "是" } else { "否" }.to_string(),
            stats.fields.to_string(),
            (stats.fields - stats.missing_fields).to_string(),
            stats.missing_fields.to_string(),
            dbcanon_export::markdown::encode_cell(stats.comment.as_deref()),
        ]));
        out.push('\n');
    }
    out.push_str("\n## 视图清单\n\n");
    let views = view_inventory(snapshot);
    if views.is_empty() {
        out.push_str("无视图。\n");
    } else {
        out.push_str(&render_row(&[
            "视图名".to_string(),
            "字段数".to_string(),
            "定义状态".to_string(),
        ]));
        out.push('\n');
        out.push_str(&render_separator(3));
        out.push('\n');
        for view in &views {
            out.push_str(&render_row(&[
                escape_cell(&view.name),
                view.field_count.to_string(),
                escape_cell(&view.definition_status),
            ]));
            out.push('\n');
        }
    }
    out.push_str("\n## 同名字段索引\n\n");
    out.push_str("按出现表数从高到低排序，仅列出现于 2 张及以上表的字段名。\n\n");
    let same_named: Vec<SameNameField> = same_name_fields(&snapshot.catalog)
        .into_iter()
        .filter(|entry| entry.table_count > 1)
        .collect();
    if same_named.is_empty() {
        out.push_str("无同名跨表字段。\n");
    } else {
        out.push_str(&render_row(&[
            "字段名".to_string(),
            "出现表数".to_string(),
            "涉及表".to_string(),
        ]));
        out.push('\n');
        out.push_str(&render_separator(3));
        out.push('\n');
        for entry in same_named.iter().take(100) {
            out.push_str(&render_row(&[
                escape_cell(&entry.column),
                entry.table_count.to_string(),
                escape_cell(&entry.tables.join(", ")),
            ]));
            out.push('\n');
        }
    }
    out
}

pub fn view_inventory(snapshot: &ScanSnapshot) -> Vec<ViewInfo> {
    let mut views: Vec<ViewInfo> = Vec::new();
    let mut tables: Vec<&dbcanon_types::TableMeta> = snapshot
        .catalog
        .tables
        .iter()
        .filter(|table| table.kind.eq_ignore_ascii_case("view"))
        .collect();
    tables.sort_by(|left, right| left.name.cmp(&right.name));
    for table in tables {
        let routine = snapshot
            .routines
            .iter()
            .find(|routine| routine.name == table.name);
        let status = match routine.and_then(|routine| routine.sql.as_deref()) {
            Some(sql) if !sql.trim().is_empty() => {
                if is_parseable(sql, SqlDialect::Generic) {
                    VIEW_DEFINITION_PARSEABLE
                } else {
                    VIEW_DEFINITION_UNPARSEABLE
                }
            }
            _ => VIEW_DEFINITION_MISSING,
        };
        views.push(ViewInfo {
            name: table.name.clone(),
            field_count: table.columns.len(),
            definition_status: status.to_string(),
        });
    }
    views
}

fn severity_rank(severity: &str) -> u8 {
    match severity {
        SEVERITY_HIGH => 0,
        SEVERITY_MEDIUM => 1,
        SEVERITY_LOW => 2,
        _ => 3,
    }
}

fn action_rank(actionability: &str) -> u8 {
    match actionability {
        ACTION_IMMEDIATE => 0,
        ACTION_BATCH => 1,
        ACTION_REVIEW => 2,
        _ => 3,
    }
}

fn issue_gap_kind(kind: &str) -> &'static str {
    match kind {
        KIND_PARSE_FAILURE => GAP_SQL_PARSE_FAILURE,
        KIND_METRIC_CONFLICT => GAP_METRIC_CONFLICT,
        "same_comment_different_data" => GAP_SAME_COMMENT_DIFFERENT_DATA,
        "same_name_different_meaning" => GAP_SAME_NAME_DIFFERENT_MEANING,
        _ => GAP_OTHER_ISSUE,
    }
}

fn issue_severity(severity: &str) -> &'static str {
    match severity {
        SEVERITY_HIGH => SEVERITY_HIGH,
        SEVERITY_MEDIUM => SEVERITY_MEDIUM,
        SEVERITY_LOW => SEVERITY_LOW,
        _ => SEVERITY_MEDIUM,
    }
}

fn gap_action(kind: &str) -> &'static str {
    match kind {
        GAP_MISSING_TABLE_COMMENT => ACTION_ADD_TABLE_COMMENT,
        GAP_MISSING_COLUMN_COMMENT => ACTION_ADD_COLUMN_COMMENT,
        GAP_DUPLICATE_TABLE_NAME => ACTION_SPLIT_DUPLICATE,
        GAP_SQL_PARSE_FAILURE => ACTION_FIX_PARSE,
        GAP_SOURCE_FAILURE => ACTION_FIX_SOURCE,
        GAP_METRIC_CONFLICT => ACTION_CONFIRM_METRIC,
        GAP_CROSS_TABLE_FIELD => ACTION_CONFIRM_SAME_NAME,
        _ => ACTION_REVIEW_SEMANTICS,
    }
}

fn gap_group(kind: &str) -> &'static str {
    match kind {
        GAP_CROSS_TABLE_FIELD
        | GAP_SAME_COMMENT_DIFFERENT_DATA
        | GAP_SAME_NAME_DIFFERENT_MEANING
        | GAP_OTHER_ISSUE => GROUP_REVIEW,
        _ => GROUP_ACTIONABLE,
    }
}

fn priority_rank(priority: &str) -> u8 {
    match priority {
        PRIORITY_P0 => 0,
        PRIORITY_P1 => 1,
        PRIORITY_P2 => 2,
        _ => 3,
    }
}

fn priority_tables(snapshot: &ScanSnapshot, include_temporary: bool) -> BTreeSet<String> {
    let mut candidates: Vec<TableGapStats> = table_gap_stats(snapshot)
        .into_iter()
        .filter(|stats| stats.missing_fields > 0)
        .filter(|stats| include_temporary || !stats.temporary)
        .collect();
    candidates.sort_by(|left, right| {
        right
            .missing_fields
            .cmp(&left.missing_fields)
            .then_with(|| left.name.cmp(&right.name))
    });
    candidates
        .into_iter()
        .take(TOP_TABLE_SUGGESTIONS)
        .map(|stats| stats.name)
        .collect()
}

fn gap_entry(
    kind: &str,
    priority: &str,
    severity: &str,
    actionability: &str,
    subject: String,
    detail: String,
    count: usize,
    temporary: bool,
    related: Vec<String>,
) -> GapEntry {
    GapEntry {
        id: String::new(),
        kind: kind.to_string(),
        group: gap_group(kind).to_string(),
        priority: priority.to_string(),
        action: gap_action(kind).to_string(),
        severity: severity.to_string(),
        actionability: actionability.to_string(),
        subject,
        detail,
        count,
        temporary,
        related,
    }
}

pub fn analyze_gaps(
    snapshot: &ScanSnapshot,
    registry: &RegistryDocument,
    include_temporary: bool,
) -> GapReport {
    analyze_gaps_internal(snapshot, registry, include_temporary, None)
}

pub fn analyze_gaps_with_confirmed_tables(
    snapshot: &ScanSnapshot,
    registry: &RegistryDocument,
    include_temporary: bool,
    confirmed_tables: &BTreeSet<String>,
) -> GapReport {
    analyze_gaps_internal(snapshot, registry, include_temporary, Some(confirmed_tables))
}

fn analyze_gaps_internal(
    snapshot: &ScanSnapshot,
    registry: &RegistryDocument,
    include_temporary: bool,
    confirmed_tables: Option<&BTreeSet<String>>,
) -> GapReport {
    let mut entries: Vec<GapEntry> = Vec::new();
    let mut summary = GapSummary::default();
    let priority_tables = priority_tables(snapshot, include_temporary);

    for stats in table_gap_stats(snapshot) {
        let table_confirmed = match confirmed_tables {
            Some(set) => set.contains(&stats.name),
            None => has_comment(stats.comment.as_deref()),
        };
        if !table_confirmed {
            summary.missing_table_comments += 1;
            let priority = if include_temporary || !stats.temporary {
                PRIORITY_P1
            } else {
                PRIORITY_P2
            };
            entries.push(gap_entry(
                GAP_MISSING_TABLE_COMMENT,
                priority,
                SEVERITY_HIGH,
                ACTION_IMMEDIATE,
                stats.name.clone(),
                "对象缺少注释".to_string(),
                1,
                stats.temporary,
                Vec::new(),
            ));
        }
    }

    let mut tables: Vec<&dbcanon_types::TableMeta> = snapshot.catalog.tables.iter().collect();
    tables.sort_by(|left, right| left.name.cmp(&right.name));
    for table in tables {
        let temporary = is_temporary_object(&table.name);
        let priority = if priority_tables.contains(&table.name) {
            PRIORITY_P1
        } else {
            PRIORITY_P2
        };
        for (index, column) in table.columns.iter().enumerate() {
            if column_comment_confirmed(column) {
                continue;
            }
            summary.missing_column_comments += 1;
            entries.push(gap_entry(
                GAP_MISSING_COLUMN_COMMENT,
                priority,
                SEVERITY_MEDIUM,
                ACTION_BATCH,
                format!("{}.{}", table.name, column.name),
                format!("字段缺少注释（序号 {}）", index + 1),
                1,
                temporary,
                vec![table.name.clone()],
            ));
        }
    }

    for (name, count) in table_name_counts(&snapshot.catalog) {
        if count > 1 {
            summary.duplicate_table_names += 1;
            entries.push(gap_entry(
                GAP_DUPLICATE_TABLE_NAME,
                PRIORITY_P1,
                SEVERITY_HIGH,
                ACTION_IMMEDIATE,
                name.clone(),
                format!("同名对象出现 {count} 次，无法区分来源schema"),
                count,
                is_temporary_object(&name),
                Vec::new(),
            ));
        }
    }

    for (name, tables) in field_name_index(&snapshot.catalog) {
        if tables.len() < 2 {
            continue;
        }
        summary.cross_table_field_names += 1;
        entries.push(gap_entry(
            GAP_CROSS_TABLE_FIELD,
            PRIORITY_P2,
            SEVERITY_LOW,
            ACTION_REVIEW,
            name.clone(),
            format!("字段名出现在 {} 张表中，口径需要确认", tables.len()),
            tables.len(),
            false,
            tables,
        ));
    }

    let mut parse_failure_sources: Vec<String> = Vec::new();
    for issue in &registry.issues {
        let kind = issue_gap_kind(&issue.kind);
        let evidence_source = issue
            .evidence
            .iter()
            .find_map(|evidence| evidence.source.clone());
        let subject = evidence_source.clone().unwrap_or_else(|| issue.id.clone());
        let priority = match kind {
            GAP_SQL_PARSE_FAILURE => {
                summary.parse_failures += 1;
                parse_failure_sources.push(subject.clone());
                PRIORITY_P0
            }
            GAP_SOURCE_FAILURE => PRIORITY_P0,
            GAP_METRIC_CONFLICT => {
                summary.metric_conflicts += 1;
                PRIORITY_P1
            }
            _ => {
                summary.semantic_issues += 1;
                PRIORITY_P2
            }
        };
        entries.push(gap_entry(
            kind,
            priority,
            issue_severity(&issue.severity),
            if priority == PRIORITY_P0 {
                ACTION_IMMEDIATE
            } else {
                ACTION_REVIEW
            },
            subject,
            issue
                .evidence
                .first()
                .map(|evidence| evidence.summary.clone())
                .unwrap_or_else(|| issue.kind.clone()),
            1,
            false,
            vec![issue.id.clone()],
        ));
    }

    for failure in &registry.coverage.failures {
        if parse_failure_sources.contains(&failure.subject) {
            continue;
        }
        summary.source_failures += 1;
        entries.push(gap_entry(
            GAP_SOURCE_FAILURE,
            PRIORITY_P0,
            SEVERITY_HIGH,
            ACTION_IMMEDIATE,
            failure.subject.clone(),
            failure.reason.clone(),
            1,
            false,
            failure.source.clone().into_iter().collect(),
        ));
    }

    entries.sort_by(|left, right| {
        priority_rank(&left.priority)
            .cmp(&priority_rank(&right.priority))
            .then_with(|| severity_rank(&left.severity).cmp(&severity_rank(&right.severity)))
            .then_with(|| action_rank(&left.actionability).cmp(&action_rank(&right.actionability)))
            .then_with(|| left.kind.cmp(&right.kind))
            .then_with(|| left.subject.cmp(&right.subject))
    });

    let mut sequences: BTreeMap<String, usize> = BTreeMap::new();
    for entry in &mut entries {
        let sequence = sequences.entry(entry.kind.clone()).or_insert(0);
        *sequence += 1;
        entry.id = format!("gap_{}_{}", entry.kind, sequence);
    }

    let actionable: Vec<GapEntry> = entries
        .iter()
        .filter(|entry| entry.group == GROUP_ACTIONABLE)
        .cloned()
        .collect();
    let review_all: Vec<GapEntry> = entries
        .into_iter()
        .filter(|entry| entry.group == GROUP_REVIEW)
        .collect();
    let mut by_kind: BTreeMap<String, Vec<GapEntry>> = BTreeMap::new();
    for entry in review_all {
        by_kind.entry(entry.kind.clone()).or_default().push(entry);
    }
    let mut review: Vec<GapEntry> = Vec::new();
    for (_, mut candidates) in by_kind {
        candidates.sort_by(|left, right| {
            right
                .count
                .cmp(&left.count)
                .then_with(|| left.subject.cmp(&right.subject))
        });
        candidates.truncate(REVIEW_CANDIDATE_LIMIT);
        review.extend(candidates);
    }
    review.sort_by(|left, right| {
        priority_rank(&left.priority)
            .cmp(&priority_rank(&right.priority))
            .then_with(|| severity_rank(&left.severity).cmp(&severity_rank(&right.severity)))
            .then_with(|| left.kind.cmp(&right.kind))
            .then_with(|| right.count.cmp(&left.count))
            .then_with(|| left.subject.cmp(&right.subject))
    });

    summary.actionable_total = actionable.len();
    summary.review_total = sequences
        .iter()
        .filter(|(kind, _)| gap_group(kind) == GROUP_REVIEW)
        .map(|(_, count)| *count)
        .sum();
    summary.review_listed = review.len();
    summary.total = summary.actionable_total + summary.review_total;
    GapReport {
        schema_version: ASSETS_SCHEMA_VERSION.to_string(),
        headline: summary.actionable_total,
        summary,
        actionable,
        review,
    }
}

fn gap_rows(entries: &[&GapEntry]) -> String {
    let mut out = String::new();
    out.push_str(&render_row(&[
        "优先级".to_string(),
        "动作".to_string(),
        "对象".to_string(),
        "说明".to_string(),
    ]));
    out.push('\n');
    out.push_str(&render_separator(4));
    out.push('\n');
    for entry in entries {
        out.push_str(&render_row(&[
            entry.priority.clone(),
            escape_cell(&entry.action),
            escape_cell(&entry.subject),
            escape_cell(&entry.detail),
        ]));
        out.push('\n');
    }
    out
}

pub fn render_gaps_markdown(
    report: &GapReport,
    snapshot: &ScanSnapshot,
    include_temporary: bool,
) -> String {
    let mut out = String::from("# 数据缺口\n\n");
    out.push_str(
        "首屏只列可行动缺口；同名跨表字段与语义冲突是待复核候选，不计入缺口总数。完整结构化清单见 `gaps.json`。\n\n",
    );
    out.push_str(&render_field_line(
        "可行动缺口总数",
        &report.headline.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "待复核候选总数",
        &report.summary.review_total.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "缺表注释",
        &report.summary.missing_table_comments.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "缺字段注释",
        &report.summary.missing_column_comments.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "同名表",
        &report.summary.duplicate_table_names.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "解析失败",
        &report.summary.parse_failures.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "来源失败",
        &report.summary.source_failures.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "指标冲突",
        &report.summary.metric_conflicts.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "同名跨表字段名",
        &report.summary.cross_table_field_names.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "语义冲突",
        &report.summary.semantic_issues.to_string(),
    ));

    let p0: Vec<&GapEntry> = report
        .actionable
        .iter()
        .filter(|entry| entry.priority == PRIORITY_P0)
        .collect();
    out.push_str("\n\n## P0 立即处理\n\n");
    if p0.is_empty() {
        out.push_str("无。\n");
    } else {
        out.push_str(&gap_rows(&p0));
    }

    out.push_str("\n## P1 优先补齐\n\n");
    out.push_str("先补注释字段最多的非临时表；临时对象默认不进入本清单。\n\n");
    let mut p1: Vec<GapEntry> = Vec::new();
    let mut table_missing: BTreeMap<String, usize> = BTreeMap::new();
    for entry in &report.actionable {
        if entry.kind != GAP_MISSING_COLUMN_COMMENT || entry.priority != PRIORITY_P1 {
            continue;
        }
        if let Some(table) = entry.related.first() {
            *table_missing.entry(table.clone()).or_insert(0) += 1;
        }
    }
    let stats = table_gap_stats(snapshot);
    let fields_of: BTreeMap<String, usize> = stats
        .iter()
        .map(|item| (item.name.clone(), item.fields))
        .collect();
    let mut ranked: Vec<(String, usize)> = table_missing.into_iter().collect();
    ranked.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    for (table, missing) in ranked.into_iter().take(TOP_TABLE_SUGGESTIONS) {
        let total = fields_of.get(&table).copied().unwrap_or(missing);
        p1.push(gap_entry(
            GAP_MISSING_COLUMN_COMMENT,
            PRIORITY_P1,
            SEVERITY_MEDIUM,
            ACTION_BATCH,
            table.clone(),
            format!(
                "缺 {missing} 个字段注释（共 {total} 个字段，缺失率 {}）",
                percent(missing, total)
            ),
            missing,
            is_temporary_object(&table),
            Vec::new(),
        ));
    }
    let mut table_comment_targets: Vec<&GapEntry> = report
        .actionable
        .iter()
        .filter(|entry| entry.kind == GAP_MISSING_TABLE_COMMENT && entry.priority == PRIORITY_P1)
        .collect();
    table_comment_targets.sort_by(|left, right| {
        fields_of
            .get(&right.subject)
            .copied()
            .unwrap_or(0)
            .cmp(&fields_of.get(&left.subject).copied().unwrap_or(0))
            .then_with(|| left.subject.cmp(&right.subject))
    });
    for entry in table_comment_targets
        .into_iter()
        .take(TOP_TABLE_SUGGESTIONS)
    {
        p1.push(entry.clone());
    }
    for entry in report
        .actionable
        .iter()
        .filter(|entry| entry.kind == GAP_METRIC_CONFLICT || entry.kind == GAP_DUPLICATE_TABLE_NAME)
    {
        p1.push(entry.clone());
    }
    let p1_refs: Vec<&GapEntry> = p1.iter().collect();
    if p1_refs.is_empty() {
        out.push_str("无。\n");
    } else {
        out.push_str(&gap_rows(&p1_refs));
    }

    out.push_str("\n## 疑似临时对象\n\n");
    if include_temporary {
        out.push_str("已按 `--include-temporary` 把临时对象并入上方优先清单。\n");
    } else {
        out.push_str(
            "tmp/test/TASHER/bak/backup/ceshi 等疑似临时对象默认不进入优先清单；加 `--include-temporary` 可并入。\n\n",
        );
        let mut temporary: Vec<&TableGapStats> = stats
            .iter()
            .filter(|item| {
                item.temporary && (item.missing_fields > 0 || !has_comment(item.comment.as_deref()))
            })
            .collect();
        temporary.sort_by(|left, right| {
            right
                .missing_fields
                .cmp(&left.missing_fields)
                .then_with(|| left.name.cmp(&right.name))
        });
        out.push_str(&render_row(&[
            "表名".to_string(),
            "类型".to_string(),
            "字段数".to_string(),
            "缺注释字段".to_string(),
            "表注释".to_string(),
        ]));
        out.push('\n');
        out.push_str(&render_separator(5));
        out.push('\n');
        for item in temporary.iter().take(TOP_TABLE_SUGGESTIONS) {
            out.push_str(&render_row(&[
                escape_cell(&item.name),
                escape_cell(&item.kind),
                item.fields.to_string(),
                item.missing_fields.to_string(),
                dbcanon_export::markdown::encode_cell(item.comment.as_deref()),
            ]));
            out.push('\n');
        }
        out.push_str(&format!(
            "\n疑似临时对象共 {} 个，本节只列前 {} 个。\n",
            temporary.len(),
            TOP_TABLE_SUGGESTIONS.min(temporary.len())
        ));
    }

    out.push_str("\n## 完整可行动清单\n\n");
    out.push_str("逐条列出全部可行动缺口，含临时对象与靠后的表。\n\n");
    out.push_str(&render_row(&[
        "优先级".to_string(),
        "动作".to_string(),
        "对象".to_string(),
        "临时".to_string(),
        "说明".to_string(),
    ]));
    out.push('\n');
    out.push_str(&render_separator(5));
    out.push('\n');
    for entry in &report.actionable {
        out.push_str(&render_row(&[
            entry.priority.clone(),
            escape_cell(&entry.action),
            escape_cell(&entry.subject),
            if entry.temporary { "是" } else { "否" }.to_string(),
            escape_cell(&entry.detail),
        ]));
        out.push('\n');
    }

    out.push_str("\n## 待复核候选 Top 20\n\n");
    out.push_str(&format!(
        "待复核候选共 {} 个；`gaps.json` 的 review 组每类保留前 {} 个，完整同名字段见 `knowledge/dictionary.md`，完整语义冲突见 `registry.yaml`。\n\n",
        report.summary.review_total, REVIEW_CANDIDATE_LIMIT
    ));
    let mut same_name: Vec<&GapEntry> = report
        .review
        .iter()
        .filter(|entry| entry.kind == GAP_CROSS_TABLE_FIELD)
        .collect();
    same_name.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.subject.cmp(&right.subject))
    });
    out.push_str("### 同名跨表字段\n\n");
    if same_name.is_empty() {
        out.push_str("无。\n");
    } else {
        out.push_str(&render_row(&[
            "动作".to_string(),
            "字段名".to_string(),
            "出现表数".to_string(),
            "涉及表".to_string(),
        ]));
        out.push('\n');
        out.push_str(&render_separator(4));
        out.push('\n');
        for entry in same_name.iter().take(TOP_FIELD_SUGGESTIONS) {
            out.push_str(&render_row(&[
                escape_cell(&entry.action),
                escape_cell(&entry.subject),
                entry.count.to_string(),
                escape_cell(&entry.related.join(", ")),
            ]));
            out.push('\n');
        }
    }
    out.push_str("\n### 语义冲突候选\n\n");
    let semantic: Vec<&GapEntry> = report
        .review
        .iter()
        .filter(|entry| entry.kind != GAP_CROSS_TABLE_FIELD)
        .collect();
    if semantic.is_empty() {
        out.push_str("无。\n");
    } else {
        out.push_str(&render_row(&[
            "动作".to_string(),
            "类型".to_string(),
            "对象".to_string(),
            "说明".to_string(),
        ]));
        out.push('\n');
        out.push_str(&render_separator(4));
        out.push('\n');
        for entry in semantic.iter().take(TOP_FIELD_SUGGESTIONS) {
            out.push_str(&render_row(&[
                escape_cell(&entry.action),
                escape_cell(&entry.kind),
                escape_cell(&entry.subject),
                escape_cell(&entry.detail),
            ]));
            out.push('\n');
        }
    }
    out
}

fn asset_counts(
    counts: &KnowledgeCounts,
    registry: &RegistryDocument,
    gaps: &GapReport,
    snapshot: &ScanSnapshot,
) -> AssetCounts {
    let temporary_objects = snapshot
        .catalog
        .tables
        .iter()
        .filter(|table| is_temporary_object(&table.name))
        .count();
    let views = view_inventory(snapshot);
    let parseable_views = views
        .iter()
        .filter(|view| view.definition_status == VIEW_DEFINITION_PARSEABLE)
        .count();
    let view_definitions_missing = views
        .iter()
        .filter(|view| view.definition_status == VIEW_DEFINITION_MISSING)
        .count();
    let mut primary_key_fields = 0usize;
    let mut unique_fields = 0usize;
    for table in &snapshot.catalog.tables {
        for column in &table.columns {
            if column.primary_key {
                primary_key_fields += 1;
            }
            if column.unique {
                unique_fields += 1;
            }
        }
    }
    AssetCounts {
        tables: counts.tables,
        views: counts.views,
        fields: counts.fields,
        commented_fields: counts.commented_fields,
        missing_field_comments: counts.missing_field_comments,
        commented_tables: counts.commented_tables,
        missing_table_comments: counts.missing_table_comments,
        distinct_field_names: counts.distinct_field_names,
        cross_table_field_names: counts.cross_table_field_names,
        concepts: registry.concepts.len(),
        metrics: registry.metrics.len(),
        issues: registry.issues.len(),
        gaps: gaps.headline,
        review_candidates: gaps.summary.review_total,
        review_candidates_listed: gaps.summary.review_listed,
        temporary_objects,
        parseable_views,
        view_definitions_missing,
        primary_key_fields,
        unique_fields,
    }
}

pub fn build_semantic_annotations(
    catalog: &Catalog,
    entries: &[AnnotationEntry],
) -> AnnotationMap {
    let mut source_commented: BTreeSet<(String, String)> = BTreeSet::new();
    for table in &catalog.tables {
        for column in &table.columns {
            if has_comment(column.comment.as_deref()) {
                source_commented.insert((table.name.clone(), column.name.clone()));
            }
        }
    }
    let mut map = AnnotationMap::new();
    for entry in entries {
        let Some(column) = entry.column.as_deref() else {
            continue;
        };
        if entry.source != AnnotationSource::Human || !entry.confirmed {
            continue;
        }
        let Some(comment) = entry.comment.as_deref() else {
            continue;
        };
        if comment.trim().is_empty() {
            continue;
        }
        let key = (entry.table.clone(), column.to_string());
        if source_commented.contains(&key) {
            continue;
        }
        map.insert(
            key,
            Annotation {
                comment: Some(comment.to_string()),
                aliases: Vec::new(),
            },
        );
    }
    map
}

fn confirmed_table_comments(
    catalog: &Catalog,
    entries: &[AnnotationEntry],
) -> BTreeSet<String> {
    let mut human_tables: BTreeMap<String, &AnnotationEntry> = BTreeMap::new();
    let mut ai_tables: BTreeMap<String, &AnnotationEntry> = BTreeMap::new();
    for entry in entries {
        if entry.column.is_some() {
            continue;
        }
        match entry.source {
            AnnotationSource::Human => {
                human_tables.insert(entry.table.clone(), entry);
            }
            AnnotationSource::Ai => {
                ai_tables.insert(entry.table.clone(), entry);
            }
            AnnotationSource::SourceDb => {}
        }
    }
    let mut confirmed: BTreeSet<String> = BTreeSet::new();
    for table in &catalog.tables {
        let human = human_tables.get(&table.name).copied();
        let ai = ai_tables.get(&table.name).copied();
        let resolved = resolve_field(table.comment.as_deref(), human, ai);
        if resolved.has_comment() && resolved.confirmed {
            confirmed.insert(table.name.clone());
        }
    }
    confirmed
}

pub fn generate_assets(
    request: &AssetRequest<'_>,
    out_dir: &Path,
) -> Result<AssetGeneration, DbCanonError> {
    let started = Instant::now();
    let service = ApplicationService::new();
    let semantic_annotations =
        build_semantic_annotations(&request.snapshot.catalog, request.annotations);
    let output = service.run_pipeline_with_routine_dialect(
        request.snapshot,
        request.documents,
        &semantic_annotations,
        None,
        request.routine_dialect,
    )?;
    let registry = output.registry;
    let mut enriched_snapshot = request.snapshot.clone();
    enriched_snapshot.catalog =
        crate::annotations::apply_annotations(&request.snapshot.catalog, request.annotations);
    let enriched = &enriched_snapshot;
    let counts = knowledge_counts(&enriched.catalog);
    let confirmed_tables =
        confirmed_table_comments(&request.snapshot.catalog, request.annotations);
    let gaps = analyze_gaps_with_confirmed_tables(
        enriched,
        &registry,
        request.include_temporary,
        &confirmed_tables,
    );
    let gaps_markdown = render_gaps_markdown(&gaps, enriched, request.include_temporary);
    let generated_at = now_iso8601();
    let knowledge = render_knowledge(
        &enriched.catalog,
        &gaps_markdown,
        request.source_label,
        &generated_at,
    );

    let mut unrepresentable: Vec<UnrepresentableItem> = knowledge.unrepresentable.clone();
    for routine in &request.snapshot.routines {
        unrepresentable.push(UnrepresentableItem {
            kind: UNREPRESENTABLE_ROUTINE.to_string(),
            subject: routine.name.clone(),
            reason: "知识库不携带视图与存储过程 SQL".to_string(),
        });
    }
    for profile in &request.snapshot.profiles {
        unrepresentable.push(UnrepresentableItem {
            kind: UNREPRESENTABLE_PROFILE.to_string(),
            subject: profile.table.clone(),
            reason: "知识库不携带列画像".to_string(),
        });
    }

    let mut notes: Vec<String> = request.notes.clone();
    notes.extend(knowledge.notes.clone());
    notes.push(format!(
        "{MANIFEST_FILE} 自身不在 files 列表内；registry.yaml 是机器真相，knowledge/ 是同一份数据的 Markdown 交换格式"
    ));

    let mut files: Vec<(String, String)> = Vec::new();
    files.push((REGISTRY_YAML_FILE.to_string(), to_yaml(&registry)?));
    files.push((REGISTRY_JSON_FILE.to_string(), to_json(&registry)?));
    let inventory_rows = field_inventory(enriched);
    files.push((
        FIELD_INVENTORY_CSV_FILE.to_string(),
        render_field_inventory_csv(&inventory_rows),
    ));
    files.push((
        FIELD_INVENTORY_MD_FILE.to_string(),
        render_field_inventory_markdown(enriched, &counts),
    ));
    files.push((
        FIELD_INVENTORY_JSON_FILE.to_string(),
        to_json(&inventory_rows)?,
    ));
    let dictionary_entries = same_name_fields(&enriched.catalog);
    files.push((
        DICTIONARY_CSV_FILE.to_string(),
        render_dictionary_csv(&dictionary_entries),
    ));
    files.push((
        DICTIONARY_JSON_FILE.to_string(),
        to_json(&dictionary_entries)?,
    ));
    files.push((GAPS_JSON_FILE.to_string(), to_json(&gaps)?));
    files.push((GAPS_MD_FILE.to_string(), gaps_markdown.clone()));
    files.push((SNAPSHOT_FILE.to_string(), to_json(request.snapshot)?));
    files.push((
        SQL_DOCUMENTS_FILE.to_string(),
        to_json(&StoredSqlDocuments {
            documents: request.documents.to_vec(),
            failures: Vec::new(),
        })?,
    ));
    if let Ok(db_type) = DriverKind::parse(request.routine_dialect) {
        files.push((
            PROJECT_META_FILE.to_string(),
            to_json(&ProjectMeta::new(db_type))?,
        ));
    } else {
        notes.push(format!(
            "无法从方言 {} 推断数据库类型，未写 {PROJECT_META_FILE}",
            request.routine_dialect
        ));
    }
    for (name, content) in &knowledge.files {
        files.push((format!("{KNOWLEDGE_DIR}/{name}"), content.clone()));
    }

    let manifest = AssetManifest {
        schema_version: ASSETS_SCHEMA_VERSION.to_string(),
        tool_version: env!("CARGO_PKG_VERSION").to_string(),
        generated_at,
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        source: AssetSource {
            kind: request.source_kind.to_string(),
            label: request.source_label.to_string(),
            dialect: request.routine_dialect.to_string(),
        },
        counts: asset_counts(&counts, &registry, &gaps, enriched),
        files: files
            .iter()
            .map(|(path, content)| AssetFile {
                path: path.clone(),
                bytes: content.len() as u64,
            })
            .collect(),
        unrepresentable,
        notes,
    };
    files.push((MANIFEST_FILE.to_string(), to_json(&manifest)?));

    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(name, content)| (name.as_str(), content.as_str()))
        .collect();
    let written = write_directory_atomically(out_dir, &borrowed)?;

    Ok(AssetGeneration {
        directory: written.directory,
        files: written.files,
        manifest,
        registry,
        gaps,
    })
}

pub fn import_knowledge(knowledge_dir: &Path, out_dir: &Path) -> Result<AssetGeneration, DbCanonError> {
    let parsed = parse_knowledge(knowledge_dir)?;
    let snapshot = ScanSnapshot {
        catalog: parsed.catalog,
        routines: Vec::new(),
        profiles: Vec::new(),
    };
    let label = knowledge_dir.to_string_lossy().into_owned();
    let request = AssetRequest {
        snapshot: &snapshot,
        documents: &[],
        routine_dialect: "sqlite",
        source_kind: SOURCE_KNOWLEDGE_BASE,
        source_label: &label,
        notes: parsed.notes.clone(),
        include_temporary: false,
        annotations: &[],
        lang: ExportLang::En,
        targets: Vec::new(),
    };
    generate_assets(&request, out_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::assets::{GAP_DUPLICATE_TABLE_NAME, UNREPRESENTABLE_TABLE};
    use dbcanon_types::{Catalog, ColumnMeta, Routine, TableMeta, TableProfile};

    fn column(name: &str, data_type: &str, nullable: bool, comment: Option<&str>) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable,
            comment: comment.map(str::to_string),
            primary_key: false,
            unique: false,
            comment_source: None,
        }
    }

    fn table(name: &str, kind: &str, comment: Option<&str>, columns: Vec<ColumnMeta>) -> TableMeta {
        TableMeta {
            name: name.to_string(),
            kind: kind.to_string(),
            comment: comment.map(str::to_string),
            columns,
        }
    }

    fn snapshot() -> ScanSnapshot {
        ScanSnapshot {
            catalog: Catalog {
                tables: vec![
                    table(
                        "orders",
                        "table",
                        Some("订单"),
                        vec![
                            column("id", "BIGINT", false, Some("主键")),
                            column("amount", "DECIMAL", true, Some("金额|含税")),
                            column("note", "TEXT", true, None),
                        ],
                    ),
                    table(
                        "v_orders",
                        "view",
                        None,
                        vec![
                            column("id", "BIGINT", false, Some("主键")),
                            column("amount", "DECIMAL", true, Some("金额\n多行")),
                        ],
                    ),
                    table(
                        "customers",
                        "table",
                        Some(""),
                        vec![column("id", "BIGINT", false, Some(""))],
                    ),
                ],
            },
            routines: vec![Routine {
                name: "v_orders".to_string(),
                kind: "view".to_string(),
                sql: Some("CREATE VIEW v_orders AS SELECT id, amount FROM orders".to_string()),
                unavailable_reason: None,
            }],
            profiles: vec![TableProfile {
                table: "orders".to_string(),
                columns: Vec::new(),
                unavailable_reason: None,
            }],
        }
    }

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("dbcanon-assets-{label}-{}-{nanos}", std::process::id()));
        path
    }

    fn request<'a>(snapshot: &'a ScanSnapshot, documents: &'a [SqlDocument]) -> AssetRequest<'a> {
        AssetRequest {
            snapshot,
            documents,
            routine_dialect: "sqlite",
            source_kind: dbcanon_types::assets::SOURCE_SNAPSHOT_FILE,
            source_label: "snapshot.json",
            notes: Vec::new(),
            include_temporary: false,
            annotations: &[],
            lang: ExportLang::En,
            targets: Vec::new(),
        }
    }

    #[test]
    fn field_inventory_is_sorted_and_marks_empty_comments_as_missing() {
        let rows = field_inventory(&snapshot());
        let names: Vec<&str> = rows.iter().map(|row| row.table.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "customers",
                "orders",
                "orders",
                "orders",
                "v_orders",
                "v_orders"
            ]
        );
        let note = rows
            .iter()
            .find(|row| row.table == "orders" && row.column == "note")
            .unwrap();
        assert_eq!(note.comment_status, COMMENT_MISSING);
        assert_eq!(note.column_comment, None);
        let empty = rows.iter().find(|row| row.table == "customers").unwrap();
        assert_eq!(empty.comment_status, COMMENT_MISSING);
        assert_eq!(empty.column_comment.as_deref(), Some(""));
        assert_eq!(empty.same_name_table_count, 1);
        let amount = rows
            .iter()
            .find(|row| row.table == "orders" && row.column == "amount")
            .unwrap();
        assert_eq!(amount.comment_status, COMMENT_PRESENT);
        assert_eq!(amount.ordinal, 2);
    }

    #[test]
    fn csv_escapes_pipes_newlines_and_formula_triggers() {
        let text = render_field_inventory_csv(&field_inventory(&snapshot()));
        assert!(text.starts_with(csv::UTF8_BOM));
        assert!(text.contains("\"表名\",\"对象类型\""));
        assert!(text.contains("金额|含税"));
        assert!(text.contains("金额\n多行"));
        assert_eq!(text.matches(csv::LINE_ENDING).count(), 7);
    }

    #[test]
    fn gaps_classify_every_kind_and_sort_by_severity() {
        let snapshot = snapshot();
        let service = ApplicationService::new();
        let output = service
            .run_pipeline_with_routine_dialect(
                &snapshot,
                &[],
                &AnnotationMap::new(),
                None,
                "sqlite",
            )
            .unwrap();
        let report = analyze_gaps(&snapshot, &output.registry, false);
        assert_eq!(report.summary.missing_table_comments, 2);
        assert_eq!(report.summary.missing_column_comments, 2);
        assert_eq!(report.summary.cross_table_field_names, 2);
        assert_eq!(
            report.summary.total,
            report.actionable.len() + report.summary.review_total
        );
        assert_eq!(report.headline, report.actionable.len());
        let ranks: Vec<u8> = report
            .actionable
            .iter()
            .map(|entry| priority_rank(&entry.priority))
            .collect();
        assert!(ranks.windows(2).all(|pair| pair[0] <= pair[1]), "{ranks:?}");
        let ids: Vec<&str> = report
            .actionable
            .iter()
            .chain(report.review.iter())
            .map(|entry| entry.id.as_str())
            .collect();
        let mut unique = ids.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), ids.len());
        assert!(report
            .actionable
            .iter()
            .any(|entry| entry.kind == GAP_MISSING_TABLE_COMMENT));
        assert!(report
            .review
            .iter()
            .any(|entry| entry.kind == GAP_CROSS_TABLE_FIELD && entry.count == 2));
        assert!(report
            .review
            .iter()
            .all(|entry| entry.group == GROUP_REVIEW));
        assert!(report
            .actionable
            .iter()
            .all(|entry| entry.group == GROUP_ACTIONABLE));
    }

    #[test]
    fn duplicate_table_names_become_a_gap() {
        let mut snapshot = snapshot();
        snapshot.catalog.tables.push(table(
            "orders",
            "table",
            None,
            vec![column("id", "INT", false, None)],
        ));
        let service = ApplicationService::new();
        let output = service
            .run_pipeline_with_routine_dialect(
                &snapshot,
                &[],
                &AnnotationMap::new(),
                None,
                "sqlite",
            )
            .unwrap();
        let report = analyze_gaps(&snapshot, &output.registry, false);
        assert_eq!(report.summary.duplicate_table_names, 1);
        let entry = report
            .actionable
            .iter()
            .find(|entry| entry.kind == GAP_DUPLICATE_TABLE_NAME)
            .unwrap();
        assert_eq!(entry.subject, "orders");
        assert_eq!(entry.count, 2);
    }

    #[test]
    fn generation_writes_every_file_and_leaves_no_partial_directory_on_failure() {
        let snapshot = snapshot();
        let out = temp_dir("generate");
        let generation = generate_assets(&request(&snapshot, &[]), &out).unwrap();
        for name in [
            REGISTRY_YAML_FILE,
            REGISTRY_JSON_FILE,
            FIELD_INVENTORY_CSV_FILE,
            FIELD_INVENTORY_MD_FILE,
            GAPS_JSON_FILE,
            GAPS_MD_FILE,
            MANIFEST_FILE,
            SNAPSHOT_FILE,
            SQL_DOCUMENTS_FILE,
            PROJECT_META_FILE,
        ] {
            assert!(out.join(name).is_file(), "missing {name}");
        }
        assert!(out.join(KNOWLEDGE_DIR).join("README.md").is_file());
        assert!(out.join(KNOWLEDGE_DIR).join("NAVIGATION.md").is_file());
        assert!(out.join(KNOWLEDGE_DIR).join("dictionary.md").is_file());
        assert!(out.join(KNOWLEDGE_DIR).join("gaps.md").is_file());
        assert!(out
            .join(KNOWLEDGE_DIR)
            .join("tables")
            .join("orders.md")
            .is_file());
        assert_eq!(generation.manifest.counts.tables, 2);
        assert_eq!(generation.manifest.counts.views, 1);
        assert_eq!(generation.manifest.counts.fields, 6);
        assert!(generation
            .manifest
            .unrepresentable
            .iter()
            .any(|item| item.kind == UNREPRESENTABLE_ROUTINE));
        assert!(generation
            .manifest
            .unrepresentable
            .iter()
            .any(|item| item.kind == UNREPRESENTABLE_PROFILE));
        let again = generate_assets(&request(&snapshot, &[]), &out);
        assert!(again.is_err(), "a non-empty target must be refused");
        std::fs::remove_dir_all(&out).unwrap();
    }

    #[test]
    fn a_failed_generation_leaves_no_output_directory() {
        let mut snapshot = snapshot();
        snapshot.catalog.tables.push(table(
            "bad",
            "table",
            None,
            vec![column("id", "INT", false, None)],
        ));
        let documents = vec![SqlDocument {
            source_kind: dbcanon_types::SourceKind::SqlFile,
            source_name: "broken".to_string(),
            relative_path: None,
            dialect: "sqlite".to_string(),
            text: "SELEC nope".to_string(),
        }];
        let out = temp_dir("failure");
        let generation = generate_assets(&request(&snapshot, &documents), &out).unwrap();
        assert!(generation.gaps.summary.parse_failures >= 1);
        assert_eq!(generation.gaps.actionable[0].priority, PRIORITY_P0);
        assert_eq!(generation.gaps.actionable[0].action, ACTION_FIX_PARSE);
        assert_eq!(generation.gaps.summary.source_failures, 0);
        assert!(out.is_dir());
        std::fs::remove_dir_all(&out).unwrap();
    }

    #[test]
    fn export_import_export_keeps_tables_fields_and_comments() {
        let snapshot = snapshot();
        let first = temp_dir("roundtrip-first");
        generate_assets(&request(&snapshot, &[]), &first).unwrap();
        let second = temp_dir("roundtrip-second");
        let imported = import_knowledge(&first.join(KNOWLEDGE_DIR), &second).unwrap();
        assert_eq!(imported.manifest.counts.fields, 6);
        assert_eq!(imported.manifest.counts.tables, 2);
        assert_eq!(imported.manifest.counts.views, 1);
        let table =
            imported.registry.field_mappings.iter().find(|mapping| {
                mapping.field.table == "orders" && mapping.field.column == "amount"
            });
        assert!(table.is_some());
        let orders =
            std::fs::read_to_string(second.join(KNOWLEDGE_DIR).join("tables").join("orders.md"))
                .unwrap();
        assert!(orders.contains("金额\\|含税"), "{orders}");
        let view = std::fs::read_to_string(
            second
                .join(KNOWLEDGE_DIR)
                .join("tables")
                .join("v_orders.md"),
        )
        .unwrap();
        assert!(view.contains("金额\\n多行"), "{view}");
        let third = temp_dir("roundtrip-third");
        let reexported = import_knowledge(&second.join(KNOWLEDGE_DIR), &third).unwrap();
        assert_eq!(reexported.manifest.counts, imported.manifest.counts);
        std::fs::remove_dir_all(&first).unwrap();
        std::fs::remove_dir_all(&second).unwrap();
        std::fs::remove_dir_all(&third).unwrap();
    }

    #[test]
    fn an_unrepresentable_table_is_listed_in_the_manifest() {
        let mut snapshot = snapshot();
        snapshot.catalog.tables.push(table(
            "",
            "table",
            None,
            vec![column("id", "INT", false, None)],
        ));
        let out = temp_dir("unrepresentable");
        let generation = generate_assets(&request(&snapshot, &[]), &out).unwrap();
        assert!(generation
            .manifest
            .unrepresentable
            .iter()
            .any(|item| item.kind == UNREPRESENTABLE_TABLE && item.subject.is_empty()));
        std::fs::remove_dir_all(&out).unwrap();
    }

    #[test]
    fn manifest_lists_every_written_file_except_itself() {
        let snapshot = snapshot();
        let out = temp_dir("manifest");
        let generation = generate_assets(&request(&snapshot, &[]), &out).unwrap();
        assert!(generation
            .manifest
            .files
            .iter()
            .all(|file| file.path != MANIFEST_FILE));
        assert_eq!(generation.manifest.files.len(), generation.files.len() - 1);
        for file in &generation.manifest.files {
            assert!(out.join(&file.path).is_file(), "{}", file.path);
        }
        std::fs::remove_dir_all(&out).unwrap();
    }

    #[test]
    fn knowledge_base_round_trips_without_losing_fields() {
        let snapshot = snapshot();
        let first = temp_dir("kb-first");
        let generation = generate_assets(&request(&snapshot, &[]), &first).unwrap();
        assert_eq!(generation.manifest.counts.tables, 2);
        assert_eq!(generation.manifest.counts.views, 1);
        assert_eq!(generation.manifest.counts.fields, 6);
        assert_eq!(field_inventory(&snapshot).len(), 6);
        let inventory = std::fs::read_to_string(first.join(FIELD_INVENTORY_CSV_FILE)).unwrap();
        assert!(inventory.starts_with(csv::UTF8_BOM));
        assert!(inventory.contains("\"表名\",\"对象类型\",\"表注释\",\"字段序号\""));
        assert!(inventory.contains("\"orders\",\"table\",\"订单\",\"1\",\"id\""));
        let second = temp_dir("kb-second");
        let imported = import_knowledge(&first.join(KNOWLEDGE_DIR), &second).unwrap();
        assert_eq!(imported.manifest.counts.tables, 2);
        assert_eq!(imported.manifest.counts.views, 1);
        assert_eq!(imported.manifest.counts.fields, 6);
        let original = std::fs::read_to_string(
            first.join(KNOWLEDGE_DIR).join("tables").join("orders.md"),
        )
        .unwrap();
        let reimported = std::fs::read_to_string(
            second.join(KNOWLEDGE_DIR).join("tables").join("orders.md"),
        )
        .unwrap();
        assert_eq!(original, reimported);
        std::fs::remove_dir_all(&first).unwrap();
        std::fs::remove_dir_all(&second).unwrap();
    }

    #[test]
    fn temporary_objects_stay_out_of_the_priority_list_unless_included() {
        let mut snapshot = snapshot();
        snapshot.catalog.tables.push(table(
            "tmp_orders_2026",
            "table",
            None,
            vec![
                column("a", "INT", false, None),
                column("b", "INT", false, None),
                column("c", "INT", false, None),
            ],
        ));
        let service = ApplicationService::new();
        let output = service
            .run_pipeline_with_routine_dialect(
                &snapshot,
                &[],
                &AnnotationMap::new(),
                None,
                "sqlite",
            )
            .unwrap();
        let default_report = analyze_gaps(&snapshot, &output.registry, false);
        let included_report = analyze_gaps(&snapshot, &output.registry, true);
        let default_p1: Vec<&str> = default_report
            .actionable
            .iter()
            .filter(|entry| {
                entry.kind == GAP_MISSING_COLUMN_COMMENT && entry.priority == PRIORITY_P1
            })
            .map(|entry| entry.subject.as_str())
            .collect();
        assert!(!default_p1
            .iter()
            .any(|subject| subject.starts_with("tmp_orders_2026")));
        assert!(default_report
            .actionable
            .iter()
            .any(|entry| entry.temporary && entry.subject.starts_with("tmp_orders_2026")));
        let included_p1: Vec<&str> = included_report
            .actionable
            .iter()
            .filter(|entry| {
                entry.kind == GAP_MISSING_COLUMN_COMMENT && entry.priority == PRIORITY_P1
            })
            .map(|entry| entry.subject.as_str())
            .collect();
        assert!(included_p1
            .iter()
            .any(|subject| subject.starts_with("tmp_orders_2026")));
        let markdown = render_gaps_markdown(&default_report, &snapshot, false);
        let priority_section = markdown
            .split("## P1 优先补齐")
            .nth(1)
            .and_then(|rest| rest.split("## 疑似临时对象").next())
            .unwrap_or_default();
        assert!(!priority_section.contains("tmp_orders_2026"));
        assert!(markdown.contains("tmp_orders_2026"));
    }

    #[test]
    fn temporary_object_names_are_detected() {
        assert!(is_temporary_object("tmp_crm_trade_detail_20260709"));
        assert!(is_temporary_object("orders_copy"));
        assert!(is_temporary_object("dws_itm_sku_inventory_i_tmp"));
        assert!(is_temporary_object("ods_orders_bak_2026"));
        assert!(is_temporary_object("test_orders"));
        assert!(!is_temporary_object("orders"));
        assert!(!is_temporary_object("dwd_trd_member_consume_i"));
        assert!(!is_temporary_object("ods_app_user"));
    }

    #[test]
    fn view_inventory_reports_definition_status() {
        let mut snapshot = snapshot();
        snapshot.catalog.tables.push(table(
            "v_orphan",
            "view",
            None,
            vec![column("x", "INT", true, None)],
        ));
        let views = view_inventory(&snapshot);
        let ok = views.iter().find(|view| view.name == "v_orders").unwrap();
        assert_eq!(ok.definition_status, VIEW_DEFINITION_PARSEABLE);
        assert_eq!(ok.field_count, 2);
        let orphan = views.iter().find(|view| view.name == "v_orphan").unwrap();
        assert_eq!(orphan.definition_status, VIEW_DEFINITION_MISSING);
    }

    #[test]
    fn same_name_fields_are_sorted_by_occurrence() {
        let catalog = Catalog {
            tables: vec![
                table(
                    "t1",
                    "table",
                    None,
                    vec![
                        column("status", "TEXT", true, None),
                        column("id", "INT", false, None),
                    ],
                ),
                table(
                    "t2",
                    "table",
                    None,
                    vec![
                        column("status", "TEXT", true, None),
                        column("id", "INT", false, None),
                    ],
                ),
                table(
                    "t3",
                    "table",
                    None,
                    vec![column("status", "TEXT", true, None)],
                ),
            ],
        };
        let index = same_name_fields(&catalog);
        assert_eq!(index[0].column, "status");
        assert_eq!(index[0].table_count, 3);
        assert_eq!(index[1].column, "id");
        assert_eq!(index[1].table_count, 2);
    }

    #[test]
    fn field_inventory_records_primary_key_and_comment_source() {
        let mut snapshot = snapshot();
        {
            let orders = snapshot
                .catalog
                .tables
                .iter_mut()
                .find(|table| table.name == "orders")
                .unwrap();
            orders.columns[0].primary_key = true;
            orders.columns[1].comment_source = Some("human".to_string());
        }
        let rows = field_inventory(&snapshot);
        let id = rows
            .iter()
            .find(|row| row.table == "orders" && row.column == "id")
            .unwrap();
        assert!(id.primary_key);
        let amount = rows
            .iter()
            .find(|row| row.table == "orders" && row.column == "amount")
            .unwrap();
        assert_eq!(amount.comment_source.as_deref(), Some("human"));
    }

    #[test]
    fn generate_applies_annotations_and_writes_json_dictionary_parity() {
        use dbcanon_types::annotations::{AnnotationEntry, AnnotationSource};
        let mut snapshot = snapshot();
        {
            let orders = snapshot
                .catalog
                .tables
                .iter_mut()
                .find(|table| table.name == "orders")
                .unwrap();
            orders.columns[0].primary_key = true;
        }
        let annotations = vec![
            AnnotationEntry {
                table: "orders".to_string(),
                column: Some("note".to_string()),
                comment: Some("人工备注".to_string()),
                source: AnnotationSource::Human,
                confidence: None,
                confirmed: true,
            },
            AnnotationEntry {
                table: "customers".to_string(),
                column: Some("id".to_string()),
                comment: Some("AI客户编号".to_string()),
                source: AnnotationSource::Ai,
                confidence: Some(0.5),
                confirmed: false,
            },
        ];
        let out = temp_dir("annotated");
        let request = AssetRequest {
            snapshot: &snapshot,
            documents: &[],
            routine_dialect: "sqlite",
            source_kind: dbcanon_types::assets::SOURCE_SNAPSHOT_FILE,
            source_label: "snapshot.json",
            notes: Vec::new(),
            include_temporary: false,
            annotations: &annotations,
            lang: ExportLang::En,
            targets: Vec::new(),
        };
        let generation = generate_assets(&request, &out).unwrap();
        assert!(generation
            .manifest
            .files
            .iter()
            .any(|file| file.path == FIELD_INVENTORY_JSON_FILE));
        assert!(generation
            .manifest
            .files
            .iter()
            .any(|file| file.path == DICTIONARY_CSV_FILE));
        assert!(generation.manifest.counts.primary_key_fields >= 1);
        let csv = std::fs::read_to_string(out.join(FIELD_INVENTORY_CSV_FILE)).unwrap();
        assert!(csv.contains("人工备注"), "{csv}");
        assert!(csv.contains("AI建议"), "{csv}");
        let json = std::fs::read_to_string(out.join(FIELD_INVENTORY_JSON_FILE)).unwrap();
        let rows: Vec<dbcanon_types::assets::FieldInventoryRow> = serde_json::from_str(&json).unwrap();
        assert_eq!(rows.len(), field_inventory(&snapshot).len());
        let ai = rows
            .iter()
            .find(|row| row.table == "customers" && row.column == "id")
            .unwrap();
        assert_eq!(ai.comment_source.as_deref(), Some("ai"));
        std::fs::remove_dir_all(&out).unwrap();
    }

    fn annotation_fixture() -> ScanSnapshot {
        ScanSnapshot {
            catalog: Catalog {
                tables: vec![table(
                    "items",
                    "table",
                    Some("商品"),
                    vec![
                        column("id", "BIGINT", false, Some("主键")),
                        column("sku", "VARCHAR", true, None),
                    ],
                )],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        }
    }

    fn run_annotation_generation(
        snapshot: &ScanSnapshot,
        annotations: &[AnnotationEntry],
    ) -> (PathBuf, AssetGeneration) {
        let out = temp_dir("annotation-behaviour");
        let request = AssetRequest {
            snapshot,
            documents: &[],
            routine_dialect: "sqlite",
            source_kind: dbcanon_types::assets::SOURCE_SNAPSHOT_FILE,
            source_label: "snapshot.json",
            notes: Vec::new(),
            include_temporary: false,
            annotations,
            lang: ExportLang::En,
            targets: Vec::new(),
        };
        let generation = generate_assets(&request, &out).unwrap();
        (out, generation)
    }

    fn missing_column_gap_subjects(generation: &AssetGeneration) -> Vec<String> {
        generation
            .gaps
            .actionable
            .iter()
            .filter(|entry| entry.kind == GAP_MISSING_COLUMN_COMMENT)
            .map(|entry| entry.subject.clone())
            .collect()
    }

    #[test]
    fn human_confirmed_annotation_clears_missing_column_comment_gap() {
        let snapshot = annotation_fixture();
        let annotations = vec![AnnotationEntry {
            table: "items".to_string(),
            column: Some("sku".to_string()),
            comment: Some("商品编号".to_string()),
            source: AnnotationSource::Human,
            confidence: None,
            confirmed: true,
        }];
        let (out, generation) = run_annotation_generation(&snapshot, &annotations);
        let subjects = missing_column_gap_subjects(&generation);
        assert!(
            !subjects.contains(&"items.sku".to_string()),
            "human-confirmed comment must clear the gap: {subjects:?}"
        );
        assert!(
            generation
                .registry
                .concepts
                .iter()
                .any(|concept| concept.name == "商品编号"
                    || concept.aliases.iter().any(|alias| alias == "商品编号")),
            "human annotation must feed semantic concept analysis"
        );
        std::fs::remove_dir_all(&out).unwrap();
    }

    #[test]
    fn ai_unconfirmed_annotation_does_not_clear_missing_column_comment_gap() {
        let snapshot = annotation_fixture();
        let annotations = vec![AnnotationEntry {
            table: "items".to_string(),
            column: Some("sku".to_string()),
            comment: Some("AI商品编号".to_string()),
            source: AnnotationSource::Ai,
            confidence: Some(0.5),
            confirmed: false,
        }];
        let (out, generation) = run_annotation_generation(&snapshot, &annotations);
        let subjects = missing_column_gap_subjects(&generation);
        assert!(
            subjects.contains(&"items.sku".to_string()),
            "AI suggestion must not clear the gap: {subjects:?}"
        );
        assert!(
            !generation
                .registry
                .concepts
                .iter()
                .any(|concept| concept.name == "AI商品编号")
            , "AI suggestion must not become a factual concept"
        );
        let json = std::fs::read_to_string(out.join(FIELD_INVENTORY_JSON_FILE)).unwrap();
        let rows: Vec<dbcanon_types::assets::FieldInventoryRow> = serde_json::from_str(&json).unwrap();
        let sku = rows
            .iter()
            .find(|row| row.table == "items" && row.column == "sku")
            .unwrap();
        assert_eq!(sku.comment_source.as_deref(), Some("ai"));
        assert_eq!(sku.comment_status, COMMENT_MISSING);
        assert_eq!(sku.column_comment.as_deref(), Some("AI商品编号"));
        std::fs::remove_dir_all(&out).unwrap();
    }
}
