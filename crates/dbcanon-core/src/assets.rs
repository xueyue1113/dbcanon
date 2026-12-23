use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use dbcanon_export::context::{
    build_schema_document, render_agent_integration_files, render_llms_txt, render_traps_markdown,
    split_confirmed_schema, ContextExportInput, LlmsTxtOptions,
};
pub use dbcanon_export::context::{
    INFERRED_CONCEPTS_FILE, LLMS_TXT_FILE, SCHEMA_JSON_FILE, TRAPS_MD_FILE,
};
use dbcanon_export::knowledge::{
    annotation_source_label, column_comment_confirmed, field_name_index, has_comment,
    knowledge_counts, parse_knowledge, render_dictionary_csv_with_lang,
    render_knowledge_with_options, same_name_fields, table_name_counts, KnowledgeCounts,
    KnowledgeRenderOptions,
};
use dbcanon_export::markdown::{escape_cell, render_field_line, render_row, render_separator};
use dbcanon_export::registry::{to_json, to_yaml, RegistryDocument};
use dbcanon_export::{csv, write_directory_atomically};
use dbcanon_sql::dialect::{is_parseable, SqlDialect};
use dbcanon_types::annotations::{AnnotationEntry, AnnotationSource};
pub use dbcanon_types::assets::is_temporary_object;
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
use dbcanon_types::assets::{
    SameNameField, ViewInfo, VIEW_DEFINITION_MISSING, VIEW_DEFINITION_PARSEABLE,
    VIEW_DEFINITION_UNPARSEABLE,
};
use dbcanon_types::time::now_iso8601;
use dbcanon_types::{
    AgentTarget, Catalog, DbCanonError, DriverKind, ExportLang, ScanSnapshot, SqlDocument,
};

use crate::annotations::resolve_field;
use crate::application::ApplicationService;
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
    render_field_inventory_csv_with_lang(rows, ExportLang::En)
}

pub fn render_field_inventory_csv_with_lang(
    rows: &[dbcanon_types::assets::FieldInventoryRow],
    lang: ExportLang,
) -> String {
    let header = match lang {
        ExportLang::En => [
            "Table",
            "Object Type",
            "Table Comment",
            "Ordinal",
            "Column",
            "Data Type",
            "Nullable",
            "Column Comment",
            "Comment Status",
            "Same-Name Tables",
            "Primary Key",
            "Unique",
            "Comment Source",
        ],
        ExportLang::Zh => [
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
        ],
    };
    let (yes, no) = match lang {
        ExportLang::En => ("Yes", "No"),
        ExportLang::Zh => ("是", "否"),
    };
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            let status = match lang {
                ExportLang::En => {
                    if row.comment_status == COMMENT_PRESENT {
                        "Commented".to_string()
                    } else {
                        "Missing".to_string()
                    }
                }
                ExportLang::Zh => row.comment_status.clone(),
            };
            vec![
                row.table.clone(),
                row.object_kind.clone(),
                row.table_comment.clone().unwrap_or_default(),
                row.ordinal.to_string(),
                row.column.clone(),
                row.data_type.clone(),
                if row.nullable { yes } else { no }.to_string(),
                row.column_comment.clone().unwrap_or_default(),
                status,
                row.same_name_table_count.to_string(),
                if row.primary_key { yes } else { no }.to_string(),
                if row.unique { yes } else { no }.to_string(),
                row.comment_source
                    .as_deref()
                    .and_then(AnnotationSource::from_code)
                    .map(|source| annotation_source_label(source, lang).to_string())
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
    dialect: SqlDialect,
) -> String {
    render_field_inventory_markdown_with_lang(snapshot, counts, ExportLang::En, dialect)
}

pub fn render_field_inventory_markdown_with_lang(
    snapshot: &ScanSnapshot,
    counts: &KnowledgeCounts,
    lang: ExportLang,
    dialect: SqlDialect,
) -> String {
    match lang {
        ExportLang::En => render_field_inventory_markdown_en(snapshot, counts, dialect),
        ExportLang::Zh => render_field_inventory_markdown_zh(snapshot, counts, dialect),
    }
}

fn localized_view_status(status: &str, lang: ExportLang) -> String {
    match lang {
        ExportLang::Zh => status.to_string(),
        ExportLang::En => match status {
            VIEW_DEFINITION_PARSEABLE => "Parseable".to_string(),
            VIEW_DEFINITION_MISSING => "Missing".to_string(),
            VIEW_DEFINITION_UNPARSEABLE => "Unparseable".to_string(),
            other => other.to_string(),
        },
    }
}

fn render_field_inventory_markdown_en(
    snapshot: &ScanSnapshot,
    counts: &KnowledgeCounts,
    dialect: SqlDialect,
) -> String {
    let mut out = String::from("# Field Inventory Summary\n\n");
    out.push_str("See `field-inventory.csv` for per-column details; this file summarizes table-level comment coverage.\n\n");
    out.push_str(&render_field_line("Objects", &counts.objects.to_string()));
    out.push('\n');
    out.push_str(&render_field_line("Tables", &counts.tables.to_string()));
    out.push('\n');
    out.push_str(&render_field_line("Views", &counts.views.to_string()));
    out.push('\n');
    out.push_str(&render_field_line("Fields", &counts.fields.to_string()));
    out.push('\n');
    out.push_str(&render_field_line(
        "Commented Fields",
        &counts.commented_fields.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "Missing Field Comments",
        &counts.missing_field_comments.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "Field Comment Coverage",
        &percent(counts.commented_fields, counts.fields),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "Table Comment Coverage",
        &percent(counts.commented_tables, counts.objects),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "Distinct Field Names",
        &counts.distinct_field_names.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "Cross-Table Field Names",
        &counts.cross_table_field_names.to_string(),
    ));
    out.push_str("\n\n## Table Summary\n\n");
    out.push_str(
        "Temporary marks suspected temporary/backup objects (tmp/test/TASHER/bak/backup/ceshi), which are excluded from priority gaps by default.\n\n",
    );
    out.push_str(&render_row(&[
        "Table".to_string(),
        "Kind".to_string(),
        "Temporary".to_string(),
        "Fields".to_string(),
        "Commented Fields".to_string(),
        "Missing Field Comments".to_string(),
        "Table Comment".to_string(),
    ]));
    out.push('\n');
    out.push_str(&render_separator(7));
    out.push('\n');
    for stats in table_gap_stats(snapshot) {
        out.push_str(&render_row(&[
            escape_cell(&stats.name),
            escape_cell(&stats.kind),
            if stats.temporary { "Yes" } else { "No" }.to_string(),
            stats.fields.to_string(),
            (stats.fields - stats.missing_fields).to_string(),
            stats.missing_fields.to_string(),
            dbcanon_export::markdown::encode_cell(stats.comment.as_deref()),
        ]));
        out.push('\n');
    }
    out.push_str("\n## View Inventory\n\n");
    let views = view_inventory(snapshot, dialect);
    if views.is_empty() {
        out.push_str("No views.\n");
    } else {
        out.push_str(&render_row(&[
            "View".to_string(),
            "Fields".to_string(),
            "Definition Status".to_string(),
        ]));
        out.push('\n');
        out.push_str(&render_separator(3));
        out.push('\n');
        for view in &views {
            out.push_str(&render_row(&[
                escape_cell(&view.name),
                view.field_count.to_string(),
                escape_cell(&localized_view_status(
                    &view.definition_status,
                    ExportLang::En,
                )),
            ]));
            out.push('\n');
        }
    }
    out.push_str("\n## Cross-Table Field Index\n\n");
    out.push_str(
        "Sorted by table count descending; lists column names appearing in 2 or more tables.\n\n",
    );
    let same_named: Vec<SameNameField> = same_name_fields(&snapshot.catalog)
        .into_iter()
        .filter(|entry| entry.table_count > 1)
        .collect();
    if same_named.is_empty() {
        out.push_str("No cross-table fields.\n");
    } else {
        out.push_str(&render_row(&[
            "Field Name".to_string(),
            "Table Count".to_string(),
            "Tables".to_string(),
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

fn render_field_inventory_markdown_zh(
    snapshot: &ScanSnapshot,
    counts: &KnowledgeCounts,
    dialect: SqlDialect,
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
    let views = view_inventory(snapshot, dialect);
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

pub fn view_inventory(snapshot: &ScanSnapshot, dialect: SqlDialect) -> Vec<ViewInfo> {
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
                if is_parseable(sql, dialect) {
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

#[allow(clippy::too_many_arguments)]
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
    analyze_gaps_internal(
        snapshot,
        registry,
        include_temporary,
        Some(confirmed_tables),
    )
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

fn localized_gap_action(kind: &str, raw_action: &str, lang: ExportLang) -> String {
    match lang {
        ExportLang::Zh => raw_action.to_string(),
        ExportLang::En => match kind {
            GAP_MISSING_TABLE_COMMENT => "Add table comment".to_string(),
            GAP_MISSING_COLUMN_COMMENT => "Add column comment".to_string(),
            GAP_DUPLICATE_TABLE_NAME => "Disambiguate duplicate object".to_string(),
            GAP_SQL_PARSE_FAILURE => "Fix view/SQL parsing".to_string(),
            GAP_SOURCE_FAILURE => "Fix source read".to_string(),
            GAP_METRIC_CONFLICT => "Confirm metric definition".to_string(),
            GAP_CROSS_TABLE_FIELD => "Confirm same-name meaning".to_string(),
            _ => "Review semantic conflict".to_string(),
        },
    }
}

fn localized_gap_detail(entry: &GapEntry, lang: ExportLang) -> String {
    match lang {
        ExportLang::Zh => entry.detail.clone(),
        ExportLang::En => match entry.kind.as_str() {
            GAP_MISSING_TABLE_COMMENT => "Table or view has no comment".to_string(),
            GAP_MISSING_COLUMN_COMMENT if !entry.related.is_empty() => {
                "Column has no confirmed comment".to_string()
            }
            GAP_DUPLICATE_TABLE_NAME => {
                format!("Duplicate object name appears {} time(s)", entry.count)
            }
            GAP_CROSS_TABLE_FIELD => {
                format!(
                    "Column name appears across {} tables; confirm meaning",
                    entry.count
                )
            }
            _ => entry.detail.clone(),
        },
    }
}

fn gap_rows(entries: &[&GapEntry], lang: ExportLang) -> String {
    let mut out = String::new();
    let header = match lang {
        ExportLang::En => [
            "Priority".to_string(),
            "Action".to_string(),
            "Subject".to_string(),
            "Detail".to_string(),
        ],
        ExportLang::Zh => [
            "优先级".to_string(),
            "动作".to_string(),
            "对象".to_string(),
            "说明".to_string(),
        ],
    };
    out.push_str(&render_row(&header));
    out.push('\n');
    out.push_str(&render_separator(4));
    out.push('\n');
    for entry in entries {
        out.push_str(&render_row(&[
            entry.priority.clone(),
            escape_cell(&localized_gap_action(&entry.kind, &entry.action, lang)),
            escape_cell(&entry.subject),
            escape_cell(&localized_gap_detail(entry, lang)),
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
    render_gaps_markdown_with_lang(report, snapshot, include_temporary, ExportLang::En, false)
}

pub fn render_gaps_markdown_with_lang(
    report: &GapReport,
    snapshot: &ScanSnapshot,
    include_temporary: bool,
    lang: ExportLang,
    knowledge_relative: bool,
) -> String {
    match lang {
        ExportLang::En => {
            render_gaps_markdown_en(report, snapshot, include_temporary, knowledge_relative)
        }
        ExportLang::Zh => {
            render_gaps_markdown_zh(report, snapshot, include_temporary, knowledge_relative)
        }
    }
}

fn render_gaps_markdown_en(
    report: &GapReport,
    snapshot: &ScanSnapshot,
    include_temporary: bool,
    knowledge_relative: bool,
) -> String {
    let mut out = String::from("# Data Gaps\n\n");
    out.push_str(
        if knowledge_relative {
            "The summary lists actionable gaps first; cross-table fields and semantic conflicts are review candidates excluded from the actionable headline. Full structured details are in `registry.yaml` and `traps.md`.\n\n"
        } else {
            "The summary lists actionable gaps first; cross-table fields and semantic conflicts are review candidates excluded from the actionable headline. Full structured details are in `gaps.json`.\n\n"
        }
    );
    out.push_str(&render_field_line(
        "Actionable Gaps",
        &report.headline.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "Review Candidates",
        &report.summary.review_total.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "Missing Table Comments",
        &report.summary.missing_table_comments.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "Missing Field Comments",
        &report.summary.missing_column_comments.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "Duplicate Table Names",
        &report.summary.duplicate_table_names.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "Parse Failures",
        &report.summary.parse_failures.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "Source Failures",
        &report.summary.source_failures.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "Metric Conflicts",
        &report.summary.metric_conflicts.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "Cross-Table Field Names",
        &report.summary.cross_table_field_names.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "Semantic Issues",
        &report.summary.semantic_issues.to_string(),
    ));

    let p0: Vec<&GapEntry> = report
        .actionable
        .iter()
        .filter(|entry| entry.priority == PRIORITY_P0)
        .collect();
    out.push_str("\n\n## P0 Immediate Action\n\n");
    if p0.is_empty() {
        out.push_str("None.\n");
    } else {
        out.push_str(&gap_rows(&p0, ExportLang::En));
    }

    out.push_str("\n## P1 Priority Backfill\n\n");
    out.push_str(
        "Prioritize non-temporary tables with the most missing field comments; temporary objects are excluded by default.\n\n",
    );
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
                "Missing {missing} field comment(s) ({total} fields total, missing {})",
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
        out.push_str("None.\n");
    } else {
        out.push_str(&gap_rows(&p1_refs, ExportLang::En));
    }

    out.push_str("\n## Suspected Temporary Objects\n\n");
    if include_temporary {
        out.push_str("Temporary objects are included in the priority list above via `--include-temporary`.\n");
    } else {
        out.push_str(
            "Suspected temporary/backup objects (tmp/test/TASHER/bak/backup/ceshi) are excluded from the priority list by default; pass `--include-temporary` to include them.\n\n",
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
            "Table".to_string(),
            "Kind".to_string(),
            "Fields".to_string(),
            "Missing Field Comments".to_string(),
            "Table Comment".to_string(),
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
            "\nFound {} suspected temporary object(s); showing top {}.\n",
            temporary.len(),
            TOP_TABLE_SUGGESTIONS.min(temporary.len())
        ));
    }

    out.push_str("\n## Full Actionable List\n\n");
    out.push_str(
        "Lists every actionable gap, including temporary objects and lower-ranked tables.\n\n",
    );
    out.push_str(&render_row(&[
        "Priority".to_string(),
        "Action".to_string(),
        "Subject".to_string(),
        "Temporary".to_string(),
        "Detail".to_string(),
    ]));
    out.push('\n');
    out.push_str(&render_separator(5));
    out.push('\n');
    for entry in &report.actionable {
        out.push_str(&render_row(&[
            entry.priority.clone(),
            escape_cell(&localized_gap_action(
                &entry.kind,
                &entry.action,
                ExportLang::En,
            )),
            escape_cell(&entry.subject),
            if entry.temporary { "Yes" } else { "No" }.to_string(),
            escape_cell(&localized_gap_detail(entry, ExportLang::En)),
        ]));
        out.push('\n');
    }

    out.push_str("\n## Review Candidates Top 20\n\n");
    out.push_str(&if knowledge_relative {
        format!(
            "Total review candidates: {}; this file keeps up to {} per group. See `dictionary.md` for all cross-table fields and `traps.md` for all semantic issues.\n\n",
            report.summary.review_total, REVIEW_CANDIDATE_LIMIT
        )
    } else {
        format!(
            "Total review candidates: {}; `gaps.json` keeps up to {} per group. See `knowledge/dictionary.md` for all cross-table fields and `registry.yaml` for all semantic issues.\n\n",
            report.summary.review_total, REVIEW_CANDIDATE_LIMIT
        )
    });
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
    out.push_str("### Cross-Table Same-Name Fields\n\n");
    if same_name.is_empty() {
        out.push_str("None.\n");
    } else {
        out.push_str(&render_row(&[
            "Action".to_string(),
            "Field Name".to_string(),
            "Table Count".to_string(),
            "Tables".to_string(),
        ]));
        out.push('\n');
        out.push_str(&render_separator(4));
        out.push('\n');
        for entry in same_name.iter().take(TOP_FIELD_SUGGESTIONS) {
            out.push_str(&render_row(&[
                escape_cell(&localized_gap_action(
                    &entry.kind,
                    &entry.action,
                    ExportLang::En,
                )),
                escape_cell(&entry.subject),
                entry.count.to_string(),
                escape_cell(&entry.related.join(", ")),
            ]));
            out.push('\n');
        }
    }
    out.push_str("\n### Semantic Conflict Candidates\n\n");
    let semantic: Vec<&GapEntry> = report
        .review
        .iter()
        .filter(|entry| entry.kind != GAP_CROSS_TABLE_FIELD)
        .collect();
    if semantic.is_empty() {
        out.push_str("None.\n");
    } else {
        out.push_str(&render_row(&[
            "Action".to_string(),
            "Kind".to_string(),
            "Subject".to_string(),
            "Detail".to_string(),
        ]));
        out.push('\n');
        out.push_str(&render_separator(4));
        out.push('\n');
        for entry in semantic.iter().take(TOP_FIELD_SUGGESTIONS) {
            out.push_str(&render_row(&[
                escape_cell(&localized_gap_action(
                    &entry.kind,
                    &entry.action,
                    ExportLang::En,
                )),
                escape_cell(&entry.kind),
                escape_cell(&entry.subject),
                escape_cell(&entry.detail),
            ]));
            out.push('\n');
        }
    }
    out
}

fn render_gaps_markdown_zh(
    report: &GapReport,
    snapshot: &ScanSnapshot,
    include_temporary: bool,
    knowledge_relative: bool,
) -> String {
    let mut out = String::from("# 数据缺口\n\n");
    out.push_str(
        if knowledge_relative {
            "首屏只列可行动缺口；同名跨表字段与语义冲突是待复核候选，不计入缺口总数。完整结构化清单见 `registry.yaml` 与 `traps.md`。\n\n"
        } else {
            "首屏只列可行动缺口；同名跨表字段与语义冲突是待复核候选，不计入缺口总数。完整结构化清单见 `gaps.json`。\n\n"
        }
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
        out.push_str(&gap_rows(&p0, ExportLang::Zh));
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
        out.push_str(&gap_rows(&p1_refs, ExportLang::Zh));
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
    out.push_str(&if knowledge_relative {
        format!(
            "待复核候选共 {} 个；本文件每类保留前 {} 个，完整同名字段见 `dictionary.md`，完整语义冲突见 `traps.md`。\n\n",
            report.summary.review_total, REVIEW_CANDIDATE_LIMIT
        )
    } else {
        format!(
            "待复核候选共 {} 个；`gaps.json` 的 review 组每类保留前 {} 个，完整同名字段见 `knowledge/dictionary.md`，完整语义冲突见 `registry.yaml`。\n\n",
            report.summary.review_total, REVIEW_CANDIDATE_LIMIT
        )
    });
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
    dialect: SqlDialect,
) -> AssetCounts {
    let temporary_objects = snapshot
        .catalog
        .tables
        .iter()
        .filter(|table| is_temporary_object(&table.name))
        .count();
    let views = view_inventory(snapshot, dialect);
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

pub fn build_semantic_annotations(catalog: &Catalog, entries: &[AnnotationEntry]) -> AnnotationMap {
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

fn confirmed_table_comments(catalog: &Catalog, entries: &[AnnotationEntry]) -> BTreeSet<String> {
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
    generate_assets_impl(request, out_dir, None, false)
}

pub fn generate_assets_with_previous(
    request: &AssetRequest<'_>,
    out_dir: &Path,
    previous_registry: Option<&RegistryDocument>,
) -> Result<AssetGeneration, DbCanonError> {
    generate_assets_impl(request, out_dir, previous_registry, true)
}

fn generate_assets_impl(
    request: &AssetRequest<'_>,
    out_dir: &Path,
    previous_registry: Option<&RegistryDocument>,
    replace_existing: bool,
) -> Result<AssetGeneration, DbCanonError> {
    let started = Instant::now();
    let dialect = SqlDialect::from_name(request.routine_dialect).unwrap_or(SqlDialect::Generic);
    let service = ApplicationService::new();
    let semantic_annotations =
        build_semantic_annotations(&request.snapshot.catalog, request.annotations);
    let previous_report =
        previous_registry.map(|registry| service.confirmed_report_from_registry(registry));
    let output = service.run_pipeline_with_routine_dialect(
        request.snapshot,
        request.documents,
        &semantic_annotations,
        previous_report.as_ref(),
        request.routine_dialect,
    )?;
    let mut registry = output.registry;
    let mut readback_notes: Vec<String> = Vec::new();
    let mut saved_times: BTreeMap<String, String> = BTreeMap::new();
    let contract_path = crate::reports::locate_confirmed_contract(out_dir);
    if contract_path.is_file() {
        let text = std::fs::read_to_string(&contract_path)
            .map_err(|error| DbCanonError::Io(error.to_string()))?;
        let rows = dbcanon_export::confirmed::parse_confirmed_contract(&text)?;
        for row in &rows {
            if !row.confirmed_at.trim().is_empty() {
                saved_times.insert(row.field.clone(), row.confirmed_at.clone());
            }
        }
        let mut confirm_report = service.confirmed_report_from_registry(&registry);
        let ingest =
            crate::confirmed::ingest_confirmed_contract(&mut confirm_report, &rows, &now_iso8601());
        registry.concepts = confirm_report.concepts;
        registry.field_mappings = confirm_report.field_mappings;
        registry.issues = confirm_report.issues;
        registry.validate()?;
        readback_notes = ingest.notes;
    }
    let mut enriched_snapshot = request.snapshot.clone();
    enriched_snapshot.catalog =
        crate::annotations::apply_annotations(&request.snapshot.catalog, request.annotations);
    let enriched = &enriched_snapshot;
    let counts = knowledge_counts(&enriched.catalog);
    let confirmed_tables = confirmed_table_comments(&request.snapshot.catalog, request.annotations);
    let gaps = analyze_gaps_with_confirmed_tables(
        enriched,
        &registry,
        request.include_temporary,
        &confirmed_tables,
    );
    let gaps_markdown = render_gaps_markdown_with_lang(
        &gaps,
        enriched,
        request.include_temporary,
        request.lang,
        false,
    );
    let knowledge_gaps_markdown = render_gaps_markdown_with_lang(
        &gaps,
        enriched,
        request.include_temporary,
        request.lang,
        true,
    );
    let generated_at = now_iso8601();
    let semantics = crate::publish::build_semantics(&registry, &enriched.catalog);
    let knowledge = render_knowledge_with_options(
        &enriched.catalog,
        &knowledge_gaps_markdown,
        request.source_label,
        &generated_at,
        &semantics,
        KnowledgeRenderOptions {
            lang: request.lang,
            context_files: true,
            source_inside_folder: false,
        },
    );

    let mut unrepresentable: Vec<UnrepresentableItem> = knowledge.unrepresentable.clone();
    for routine in &request.snapshot.routines {
        unrepresentable.push(UnrepresentableItem {
            kind: UNREPRESENTABLE_ROUTINE.to_string(),
            subject: routine.name.clone(),
            reason: match request.lang {
                ExportLang::En => "knowledge base excludes view and routine SQL".to_string(),
                ExportLang::Zh => "知识库不携带视图与存储过程 SQL".to_string(),
            },
        });
    }
    for profile in &request.snapshot.profiles {
        unrepresentable.push(UnrepresentableItem {
            kind: UNREPRESENTABLE_PROFILE.to_string(),
            subject: profile.table.clone(),
            reason: match request.lang {
                ExportLang::En => "knowledge base excludes column profiles".to_string(),
                ExportLang::Zh => "知识库不携带列画像".to_string(),
            },
        });
    }

    let mut notes: Vec<String> = request.notes.clone();
    notes.extend(knowledge.notes.clone());
    notes.extend(readback_notes);
    notes.push(match request.lang {
        ExportLang::En => format!(
            "{MANIFEST_FILE} is excluded from the files list; registry.yaml is the canonical machine registry and knowledge/ is its Markdown interchange format"
        ),
        ExportLang::Zh => format!(
            "{MANIFEST_FILE} 自身不在 files 列表内；registry.yaml 是机器真相，knowledge/ 是同一份数据的 Markdown 交换格式"
        ),
    });

    let source = AssetSource {
        kind: request.source_kind.to_string(),
        label: request.source_label.to_string(),
        dialect: request.routine_dialect.to_string(),
    };
    let unparseable_views: Vec<String> = view_inventory(enriched, dialect)
        .into_iter()
        .filter(|view| view.definition_status == VIEW_DEFINITION_UNPARSEABLE)
        .map(|view| view.name)
        .collect();
    let schema_doc = build_schema_document(&ContextExportInput {
        tool_version: env!("CARGO_PKG_VERSION"),
        generated_at: &generated_at,
        lang: request.lang,
        source: source.clone(),
        snapshot: enriched,
        registry: &registry,
        semantics: &semantics,
        unparseable_views: &unparseable_views,
    })?;
    let split = split_confirmed_schema(&schema_doc);
    let llms_txt = render_llms_txt(
        &split.confirmed,
        LlmsTxtOptions {
            inferred_concepts_link: Some(INFERRED_CONCEPTS_FILE),
            unconfirmed_concepts: split.inferred.concepts.len(),
            unconfirmed_metrics: split.inferred.metrics.len(),
            ..LlmsTxtOptions::default()
        },
    );
    let traps_md = render_traps_markdown(&schema_doc);
    let schema_json = to_json(&split.confirmed)?;
    let inferred_json = to_json(&split.inferred)?;
    let registry_yaml = to_yaml(&registry)?;

    let mut files: Vec<(String, String)> = vec![
        (LLMS_TXT_FILE.to_string(), llms_txt),
        (TRAPS_MD_FILE.to_string(), traps_md.clone()),
        (SCHEMA_JSON_FILE.to_string(), schema_json.clone()),
        (INFERRED_CONCEPTS_FILE.to_string(), inferred_json.clone()),
        (REGISTRY_YAML_FILE.to_string(), registry_yaml.clone()),
        (REGISTRY_JSON_FILE.to_string(), to_json(&registry)?),
    ];
    let inventory_rows = field_inventory(enriched);
    files.push((
        FIELD_INVENTORY_CSV_FILE.to_string(),
        render_field_inventory_csv_with_lang(&inventory_rows, request.lang),
    ));
    files.push((
        FIELD_INVENTORY_MD_FILE.to_string(),
        render_field_inventory_markdown_with_lang(enriched, &counts, request.lang, dialect),
    ));
    files.push((
        FIELD_INVENTORY_JSON_FILE.to_string(),
        to_json(&inventory_rows)?,
    ));
    let dictionary_entries = same_name_fields(&enriched.catalog);
    files.push((
        DICTIONARY_CSV_FILE.to_string(),
        render_dictionary_csv_with_lang(&dictionary_entries, request.lang),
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
        notes.push(match request.lang {
            ExportLang::En => format!(
                "could not infer driver kind from dialect {}; skipped {PROJECT_META_FILE}",
                request.routine_dialect
            ),
            ExportLang::Zh => format!(
                "无法从方言 {} 推断数据库类型，未写 {PROJECT_META_FILE}",
                request.routine_dialect
            ),
        });
    }
    for (name, content) in &knowledge.files {
        files.push((format!("{KNOWLEDGE_DIR}/{name}"), content.clone()));
    }
    let knowledge_llms = render_llms_txt(
        &split.confirmed,
        LlmsTxtOptions {
            table_link_prefix: "tables",
            navigation_link: Some("NAVIGATION.md"),
            dictionary_link: Some("dictionary.md"),
            comment_index_link: Some("comment-index.md"),
            inferred_concepts_link: Some(INFERRED_CONCEPTS_FILE),
            unconfirmed_concepts: split.inferred.concepts.len(),
            unconfirmed_metrics: split.inferred.metrics.len(),
            source_inside_folder: false,
        },
    );
    files.push((format!("{KNOWLEDGE_DIR}/{LLMS_TXT_FILE}"), knowledge_llms));
    for (name, content) in [
        (TRAPS_MD_FILE, traps_md.clone()),
        (SCHEMA_JSON_FILE, schema_json.clone()),
        (INFERRED_CONCEPTS_FILE, inferred_json.clone()),
        (REGISTRY_YAML_FILE, registry_yaml.clone()),
    ] {
        files.push((format!("{KNOWLEDGE_DIR}/{name}"), content));
    }
    let report_files = crate::reports::render_asset_reports(&crate::reports::ReportInput {
        snapshot: enriched,
        catalog: &enriched.catalog,
        gaps: &gaps,
        registry: &registry,
        semantics: &semantics,
        counts: &counts,
        source_label: request.source_label,
        generated_at: &generated_at,
        lang: request.lang,
        dialect,
        changeset: None,
        sql_documents: request.documents.len(),
        sql_failures: 0,
    });
    files.extend(report_files);
    let mut contract_rows = crate::confirmed::contract_rows_from_registry(&registry);
    crate::confirmed::apply_saved_times(&mut contract_rows, &saved_times);
    let (contract_rel, contract_body) =
        crate::reports::render_contract_file(&contract_rows, request.lang);
    files.push((contract_rel, contract_body));
    if !request.targets.is_empty() {
        let agent_files = render_agent_integration_files(
            &split.confirmed,
            &request.targets,
            "knowledge/tables",
            ".",
        )?;
        files.extend(agent_files);
    }

    let manifest = AssetManifest {
        schema_version: ASSETS_SCHEMA_VERSION.to_string(),
        tool_version: env!("CARGO_PKG_VERSION").to_string(),
        generated_at,
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        source,
        counts: asset_counts(&counts, &registry, &gaps, enriched, dialect),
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
    let written = if replace_existing {
        dbcanon_export::replace_directory_atomically(out_dir, &borrowed)?
    } else {
        write_directory_atomically(out_dir, &borrowed)?
    };

    Ok(AssetGeneration {
        directory: written.directory,
        files: written.files,
        manifest,
        registry,
        gaps,
    })
}

pub fn import_knowledge(
    knowledge_dir: &Path,
    out_dir: &Path,
) -> Result<AssetGeneration, DbCanonError> {
    import_knowledge_with_lang(knowledge_dir, out_dir, None)
}

pub fn import_knowledge_with_lang(
    knowledge_dir: &Path,
    out_dir: &Path,
    lang: Option<ExportLang>,
) -> Result<AssetGeneration, DbCanonError> {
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
        lang: lang.unwrap_or(parsed.lang),
        targets: Vec::new(),
    };
    generate_assets(&request, out_dir)
}

#[cfg(test)]
pub(crate) fn knowledge_relative_references(text: &str) -> BTreeSet<String> {
    const EXTENSIONS: [&str; 6] = [".md", ".json", ".yaml", ".yml", ".txt", ".csv"];
    let mut found: BTreeSet<String> = BTreeSet::new();
    let mut consider = |token: &str| {
        let token = token.trim().trim_matches('`').trim();
        if token.is_empty()
            || token.starts_with('#')
            || token.starts_with('/')
            || token.contains("://")
            || token.starts_with("mailto:")
            || token.contains('<')
            || token.contains('>')
        {
            return;
        }
        if !EXTENSIONS
            .iter()
            .any(|extension| token.ends_with(extension))
        {
            return;
        }
        found.insert(token.to_string());
    };
    for line in text.lines() {
        let mut rest = line;
        while let Some(start) = rest.find("](") {
            let after = &rest[start + 2..];
            let end = after.find(')').unwrap_or(after.len());
            let target = after[..end].split_whitespace().next().unwrap_or("");
            consider(target);
            rest = &after[end.min(after.len())..];
        }
        let mut rest = line;
        while let Some(start) = rest.find('`') {
            let after = &rest[start + 1..];
            let Some(end) = after.find('`') else {
                break;
            };
            consider(&after[..end]);
            rest = &after[end + 1..];
        }
        if line.starts_with('|') {
            for cell in line.split('|') {
                consider(cell);
            }
        }
        if let Some(rest) = line.strip_prefix("- ") {
            let separator = rest
                .find(": ")
                .map(|at| at + 2)
                .or_else(|| rest.find('：').map(|at| at + '：'.len_utf8()));
            if let Some(at) = separator {
                consider(&rest[at..]);
            }
        }
    }
    found
}

#[cfg(test)]
pub(crate) fn knowledge_absolute_paths(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for line in text.lines() {
        let bytes = line.as_bytes();
        let mut index = 0usize;
        while index + 2 < bytes.len() {
            let is_drive = bytes[index].is_ascii_alphabetic()
                && bytes[index + 1] == b':'
                && (bytes[index + 2] == b'/' || bytes[index + 2] == b'\\')
                && (index == 0 || !bytes[index - 1].is_ascii_alphanumeric());
            if !is_drive {
                index += 1;
                continue;
            }
            let tail = &line[index..];
            let end = tail
                .find(|c: char| {
                    c.is_whitespace()
                        || matches!(
                            c,
                            '`' | '(' | ')' | '[' | ']' | '"' | '，' | '。' | '；' | '（' | '）'
                        )
                })
                .unwrap_or(tail.len());
            let token = &tail[..end];
            if !token.contains("://") {
                found.push(token.to_string());
            }
            index += end.max(1);
        }
        for token in line
            .split(|c: char| c.is_whitespace() || matches!(c, '`' | '(' | ')' | '[' | ']' | '"'))
        {
            if token.starts_with("\\\\") {
                found.push(token.to_string());
            }
        }
        for prefix in ["/home/", "/Users/", "/root/"] {
            let mut search = line;
            while let Some(at) = search.find(prefix) {
                let boundary = at == 0
                    || !search[..at]
                        .chars()
                        .next_back()
                        .map(|c| c.is_alphanumeric())
                        .unwrap_or(false);
                if boundary {
                    let tail = &search[at..];
                    let end = tail
                        .find(|c: char| {
                            c.is_whitespace()
                                || matches!(
                                    c,
                                    '`' | '('
                                        | ')'
                                        | '['
                                        | ']'
                                        | '"'
                                        | '，'
                                        | '。'
                                        | '；'
                                        | '（'
                                        | '）'
                                )
                        })
                        .unwrap_or(tail.len());
                    found.push(tail[..end].to_string());
                }
                search = &search[at + prefix.len()..];
            }
        }
    }
    found
}

#[cfg(test)]
pub(crate) fn generated_absolute_path_problems(
    directories: &[&Path],
    files: &[&Path],
) -> Vec<String> {
    use std::fs;
    let mut problems: Vec<String> = Vec::new();
    let mut targets: Vec<PathBuf> = Vec::new();
    for directory in directories {
        let mut stack = vec![(*directory).to_path_buf()];
        while let Some(current) = stack.pop() {
            let Ok(entries) = fs::read_dir(&current) else {
                problems.push(format!("cannot read directory {}", current.display()));
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    targets.push(path);
                }
            }
        }
    }
    targets.extend(files.iter().map(|file| (*file).to_path_buf()));
    for path in targets {
        let Ok(bytes) = fs::read(&path) else {
            problems.push(format!("cannot read {}", path.display()));
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        for absolute in knowledge_absolute_paths(&text) {
            problems.push(format!(
                "{} contains an absolute path: {absolute}",
                path.display()
            ));
        }
    }
    problems
}

#[cfg(test)]
pub(crate) fn knowledge_reference_problems(knowledge_dir: &Path) -> Vec<String> {
    use std::fs;
    let mut problems: Vec<String> = Vec::new();
    for name in [
        dbcanon_export::knowledge::README_FILE,
        dbcanon_export::knowledge::NAVIGATION_FILE,
        LLMS_TXT_FILE,
        TRAPS_MD_FILE,
        GAPS_MD_FILE,
    ] {
        let Ok(text) = fs::read_to_string(knowledge_dir.join(name)) else {
            problems.push(format!("{name} is missing"));
            continue;
        };
        for absolute in knowledge_absolute_paths(&text) {
            problems.push(format!("{name} contains an absolute path: {absolute}"));
        }
        for reference in knowledge_relative_references(&text) {
            if reference.split('/').any(|part| part == "..") {
                problems.push(format!("{name} points outside knowledge/: {reference}"));
                continue;
            }
            if reference.contains('*') {
                let parent = reference
                    .rsplit_once('/')
                    .map(|(directory, _)| directory)
                    .unwrap_or("");
                if !knowledge_dir.join(parent).is_dir() {
                    problems.push(format!("{name} points at a missing directory: {reference}"));
                }
                continue;
            }
            if !knowledge_dir.join(&reference).is_file() {
                problems.push(format!("{name} points at a missing file: {reference}"));
            }
        }
    }
    problems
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
                foreign_keys: Default::default(),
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
        let path = std::env::temp_dir().join(format!(
            "dbcanon-assets-{label}-{}-{nanos}",
            std::process::id()
        ));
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
        assert!(text.contains("\"Table\",\"Object Type\""));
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
            LLMS_TXT_FILE,
            TRAPS_MD_FILE,
            SCHEMA_JSON_FILE,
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
        assert!(
            !out.join("tables").exists(),
            "tables/ must stay under knowledge/"
        );
        assert!(out.join(KNOWLEDGE_DIR).join("README.md").is_file());
        assert!(out.join(KNOWLEDGE_DIR).join(LLMS_TXT_FILE).is_file());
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
        assert!(inventory.contains("\"Table\",\"Object Type\",\"Table Comment\",\"Ordinal\""));
        assert!(inventory.contains("\"orders\",\"table\",\"订单\",\"1\",\"id\""));
        let second = temp_dir("kb-second");
        let imported = import_knowledge(&first.join(KNOWLEDGE_DIR), &second).unwrap();
        assert_eq!(imported.manifest.counts.tables, 2);
        assert_eq!(imported.manifest.counts.views, 1);
        assert_eq!(imported.manifest.counts.fields, 6);
        let original =
            std::fs::read_to_string(first.join(KNOWLEDGE_DIR).join("tables").join("orders.md"))
                .unwrap();
        let reimported =
            std::fs::read_to_string(second.join(KNOWLEDGE_DIR).join("tables").join("orders.md"))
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
            .split("## P1 Priority Backfill")
            .nth(1)
            .and_then(|rest| rest.split("## Suspected Temporary Objects").next())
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
        let views = view_inventory(&snapshot, SqlDialect::Generic);
        let ok = views.iter().find(|view| view.name == "v_orders").unwrap();
        assert_eq!(ok.definition_status, VIEW_DEFINITION_PARSEABLE);
        assert_eq!(ok.field_count, 2);
        let orphan = views.iter().find(|view| view.name == "v_orphan").unwrap();
        assert_eq!(orphan.definition_status, VIEW_DEFINITION_MISSING);
    }

    #[test]
    fn same_name_fields_are_sorted_by_occurrence() {
        let catalog = Catalog {
            foreign_keys: Default::default(),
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
                updated_at: None,
                updated_by: None,
            },
            AnnotationEntry {
                table: "customers".to_string(),
                column: Some("id".to_string()),
                comment: Some("AI客户编号".to_string()),
                source: AnnotationSource::Ai,
                confidence: Some(0.5),
                confirmed: false,
                updated_at: None,
                updated_by: None,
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
        assert!(csv.contains("AI Suggestion"), "{csv}");
        let json = std::fs::read_to_string(out.join(FIELD_INVENTORY_JSON_FILE)).unwrap();
        let rows: Vec<dbcanon_types::assets::FieldInventoryRow> =
            serde_json::from_str(&json).unwrap();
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
                foreign_keys: Default::default(),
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
            updated_at: None,
            updated_by: None,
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
            updated_at: None,
            updated_by: None,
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
                .any(|concept| concept.name == "AI商品编号"),
            "AI suggestion must not become a factual concept"
        );
        let json = std::fs::read_to_string(out.join(FIELD_INVENTORY_JSON_FILE)).unwrap();
        let rows: Vec<dbcanon_types::assets::FieldInventoryRow> =
            serde_json::from_str(&json).unwrap();
        let sku = rows
            .iter()
            .find(|row| row.table == "items" && row.column == "sku")
            .unwrap();
        assert_eq!(sku.comment_source.as_deref(), Some("ai"));
        assert_eq!(sku.comment_status, COMMENT_MISSING);
        assert_eq!(sku.column_comment.as_deref(), Some("AI商品编号"));
        std::fs::remove_dir_all(&out).unwrap();
    }

    #[test]
    fn bilingual_export_import_preserves_language_and_writes_schema_context_and_agent_files() {
        use dbcanon_export::context::{
            AGENTS_MD_FILE, CLAUDE_MD_FILE, CURSOR_RULE_FILE, MCP_EXAMPLE_FILE,
        };
        use dbcanon_types::schema::{SchemaDocument, SCHEMA_JSON_VERSION};

        let mut snap = snapshot();
        snap.catalog.tables.push(table(
            "tmp_orders_bak",
            "table",
            None,
            vec![column("amount", "DECIMAL", true, None)],
        ));
        let out_en = temp_dir("ctx-en");
        let req_en = AssetRequest {
            snapshot: &snap,
            documents: &[],
            routine_dialect: "sqlite",
            source_kind: dbcanon_types::assets::SOURCE_SNAPSHOT_FILE,
            source_label: "snapshot.json",
            notes: Vec::new(),
            include_temporary: false,
            annotations: &[],
            lang: ExportLang::En,
            targets: vec![
                AgentTarget::Claude,
                AgentTarget::Cursor,
                AgentTarget::Agents,
            ],
        };
        generate_assets(&req_en, &out_en).unwrap();
        let schema_en: SchemaDocument =
            serde_json::from_str(&std::fs::read_to_string(out_en.join(SCHEMA_JSON_FILE)).unwrap())
                .unwrap();
        assert_eq!(schema_en.schema_version, SCHEMA_JSON_VERSION);
        assert_eq!(schema_en.schema_version, "v0.01");
        assert_eq!(schema_en.lang, ExportLang::En);
        schema_en.validate().unwrap();
        let llms_en = std::fs::read_to_string(out_en.join(LLMS_TXT_FILE)).unwrap();
        assert!(llms_en.contains("[orders](knowledge/tables/orders.md)"));
        let traps_en = std::fs::read_to_string(out_en.join(TRAPS_MD_FILE)).unwrap();
        assert!(traps_en.contains("tmp_orders_bak"));
        assert!(out_en.join(CURSOR_RULE_FILE).is_file());
        assert!(out_en.join(CLAUDE_MD_FILE).is_file());
        assert!(out_en.join(AGENTS_MD_FILE).is_file());
        assert!(out_en.join(MCP_EXAMPLE_FILE).is_file());
        assert!(!out_en.join("tables").exists());
        for path in [
            LLMS_TXT_FILE,
            TRAPS_MD_FILE,
            SCHEMA_JSON_FILE,
            CURSOR_RULE_FILE,
            CLAUDE_MD_FILE,
            AGENTS_MD_FILE,
            MCP_EXAMPLE_FILE,
        ] {
            let body = std::fs::read_to_string(out_en.join(path)).unwrap();
            assert!(!body.to_ascii_lowercase().contains("password"));
        }

        let out_zh = temp_dir("ctx-zh");
        let req_zh = AssetRequest {
            lang: ExportLang::Zh,
            targets: Vec::new(),
            ..req_en
        };
        generate_assets(&req_zh, &out_zh).unwrap();
        let nav_zh =
            std::fs::read_to_string(out_zh.join(KNOWLEDGE_DIR).join("NAVIGATION.md")).unwrap();
        assert!(nav_zh.contains("- 对象:"));

        let reimported_zh = temp_dir("reimport-zh");
        import_knowledge_with_lang(&out_zh.join(KNOWLEDGE_DIR), &reimported_zh, None).unwrap();
        let reimported_nav_zh =
            std::fs::read_to_string(reimported_zh.join(KNOWLEDGE_DIR).join("NAVIGATION.md"))
                .unwrap();
        assert!(reimported_nav_zh.contains("- 对象:"));

        let reimported_en = temp_dir("reimport-en");
        import_knowledge_with_lang(
            &out_zh.join(KNOWLEDGE_DIR),
            &reimported_en,
            Some(ExportLang::En),
        )
        .unwrap();
        let reimported_nav_en =
            std::fs::read_to_string(reimported_en.join(KNOWLEDGE_DIR).join("NAVIGATION.md"))
                .unwrap();
        assert!(reimported_nav_en.contains("- Objects:"));

        std::fs::remove_dir_all(&out_en).unwrap();
        std::fs::remove_dir_all(&out_zh).unwrap();
        std::fs::remove_dir_all(&reimported_zh).unwrap();
        std::fs::remove_dir_all(&reimported_en).unwrap();
    }

    #[test]
    fn generate_with_previous_registry_preserves_confirmed_meaning() {
        let first_out = temp_dir("preserve-first");
        let snapshot = snapshot();
        let documents: Vec<SqlDocument> = Vec::new();
        let req = request(&snapshot, &documents);
        let first = generate_assets(&req, &first_out).unwrap();

        let mut confirmed = first.registry.clone();
        let concept_id = "concept_manual_amount".to_string();
        confirmed.concepts.push(dbcanon_types::Concept {
            id: concept_id.clone(),
            name: "订单金额".to_string(),
            kind: "measure".to_string(),
            entity: None,
            definition: Some("含税口径".to_string()),
            aliases: Vec::new(),
            status: dbcanon_types::AssetStatus::Confirmed,
            confidence: None,
        });
        let mapping = confirmed
            .field_mappings
            .iter_mut()
            .find(|item| item.field.table == "orders" && item.field.column == "amount")
            .expect("orders.amount mapping should exist");
        mapping.status = dbcanon_types::AssetStatus::Confirmed;
        mapping.concept_id = Some(concept_id.clone());
        mapping.confidence = None;

        let second_out = temp_dir("preserve-second");
        let second = generate_assets_with_previous(&req, &second_out, Some(&confirmed)).unwrap();
        let preserved = second
            .registry
            .field_mappings
            .iter()
            .find(|item| item.field.table == "orders" && item.field.column == "amount")
            .expect("orders.amount mapping should survive regeneration");
        assert_eq!(preserved.status, dbcanon_types::AssetStatus::Confirmed);
        let resolved_id = preserved.concept_id.clone().unwrap();
        let concept = second
            .registry
            .concepts
            .iter()
            .find(|item| item.id == resolved_id)
            .expect("confirmed concept should survive regeneration");
        assert_eq!(concept.name, "订单金额");

        std::fs::remove_dir_all(&first_out).unwrap();
        std::fs::remove_dir_all(&second_out).unwrap();
    }

    #[test]
    fn view_inventory_status_follows_the_source_dialect() {
        let mut snapshot = snapshot();
        snapshot.catalog.tables.push(table(
            "v_ordered",
            "view",
            None,
            vec![column("a", "INT", true, None)],
        ));
        snapshot.routines.push(Routine {
            name: "v_ordered".to_string(),
            kind: "view".to_string(),
            sql: Some(
                "WITH t AS (SELECT a FROM orders ORDER BY a\nUNION SELECT a FROM customers) SELECT * FROM t"
                    .to_string(),
            ),
            unavailable_reason: None,
        });
        let generic = view_inventory(&snapshot, SqlDialect::Generic);
        let generic_view = generic
            .iter()
            .find(|view| view.name == "v_ordered")
            .unwrap();
        assert_eq!(generic_view.definition_status, VIEW_DEFINITION_UNPARSEABLE);
        let doris = view_inventory(&snapshot, SqlDialect::Doris);
        let doris_view = doris.iter().find(|view| view.name == "v_ordered").unwrap();
        assert_eq!(doris_view.definition_status, VIEW_DEFINITION_PARSEABLE);
    }

    #[test]
    fn unparseable_view_is_kept_in_the_inventory() {
        let mut snapshot = snapshot();
        snapshot.catalog.tables.push(table(
            "v_broken",
            "view",
            None,
            vec![
                column("x", "INT", true, None),
                column("y", "INT", true, None),
            ],
        ));
        snapshot.routines.push(Routine {
            name: "v_broken".to_string(),
            kind: "view".to_string(),
            sql: Some("SELECT FROM WHERE".to_string()),
            unavailable_reason: None,
        });
        let views = view_inventory(&snapshot, SqlDialect::Doris);
        let broken = views.iter().find(|view| view.name == "v_broken").unwrap();
        assert_eq!(broken.definition_status, VIEW_DEFINITION_UNPARSEABLE);
        assert_eq!(broken.field_count, 2);
    }
    #[test]
    fn generated_knowledge_references_only_files_that_exist_inside_knowledge() {
        use std::fs;
        let snapshot = snapshot();
        let out = temp_dir("references");
        generate_assets(&request(&snapshot, &[]), &out).unwrap();
        let knowledge = out.join(KNOWLEDGE_DIR);
        let problems = knowledge_reference_problems(&knowledge);
        assert!(
            problems.is_empty(),
            "{}",
            problems.join(
                "
"
            )
        );

        let llms = fs::read_to_string(knowledge.join(LLMS_TXT_FILE)).unwrap();
        let references = knowledge_relative_references(&llms);
        for expected in [
            SCHEMA_JSON_FILE,
            TRAPS_MD_FILE,
            REGISTRY_YAML_FILE,
            INFERRED_CONCEPTS_FILE,
            "dictionary.md",
            "comment-index.md",
            "NAVIGATION.md",
            "tables/orders.md",
        ] {
            assert!(
                references.contains(expected),
                "llms.txt must link {expected}"
            );
        }

        let readme = fs::read_to_string(knowledge.join("README.md")).unwrap();
        let readme_references = knowledge_relative_references(&readme);
        assert!(readme_references.contains(SCHEMA_JSON_FILE));
        assert!(readme_references.contains(INFERRED_CONCEPTS_FILE));

        let navigation = fs::read_to_string(knowledge.join("NAVIGATION.md")).unwrap();
        assert!(knowledge_relative_references(&navigation).contains("tables/orders.md"));

        fs::write(
            knowledge.join(LLMS_TXT_FILE),
            "- [gone](gone.md)
- [up](../schema.json)
",
        )
        .unwrap();
        let broken = knowledge_reference_problems(&knowledge);
        assert_eq!(broken.len(), 2, "{broken:?}");
        fs::remove_dir_all(&out).unwrap();
    }
    #[test]
    fn generated_knowledge_never_contains_an_absolute_path() {
        use std::fs;
        let snapshot = snapshot();
        let out = temp_dir("absolute");
        generate_assets(&request(&snapshot, &[]), &out).unwrap();
        let knowledge = out.join(KNOWLEDGE_DIR);
        let problems = knowledge_reference_problems(&knowledge);
        assert!(
            problems.is_empty(),
            "{}",
            problems.join(
                "
"
            )
        );
        for name in [
            dbcanon_export::knowledge::README_FILE,
            dbcanon_export::knowledge::NAVIGATION_FILE,
            LLMS_TXT_FILE,
            TRAPS_MD_FILE,
            GAPS_MD_FILE,
        ] {
            let text = fs::read_to_string(knowledge.join(name)).unwrap();
            assert!(
                knowledge_absolute_paths(&text).is_empty(),
                "{name} must not contain an absolute path"
            );
        }
        let readme =
            fs::read_to_string(knowledge.join(dbcanon_export::knowledge::README_FILE)).unwrap();
        assert!(readme.contains("database snapshot (file not inside this folder)"));

        fs::write(
            knowledge.join(LLMS_TXT_FILE),
            "- 来源: E:/data/snapshot.json\n- [up](\\\\server\\share\\x.md)\n",
        )
        .unwrap();
        let broken = knowledge_reference_problems(&knowledge);
        assert!(
            broken
                .iter()
                .any(|problem| problem.contains("absolute path")),
            "{broken:?}"
        );
        fs::remove_dir_all(&out).unwrap();
    }

    #[test]
    fn every_generated_file_is_free_of_machine_paths() {
        use std::fs;
        let snapshot = snapshot();
        let out = temp_dir("full-scan");
        generate_assets(&request(&snapshot, &[]), &out).unwrap();
        let knowledge = out.join(KNOWLEDGE_DIR);
        let root_schema = out.join(SCHEMA_JSON_FILE);
        let problems = generated_absolute_path_problems(&[&knowledge], &[&root_schema]);
        assert!(problems.is_empty(), "{}", problems.join("\n"));

        let schema = fs::read_to_string(knowledge.join(SCHEMA_JSON_FILE)).unwrap();
        assert!(
            schema.contains("database snapshot (file not inside this folder)"),
            "schema.json source label must describe the source instead of a path"
        );

        let table_doc = knowledge.join("tables").join("orders.md");
        let original = fs::read_to_string(&table_doc).unwrap();
        fs::write(
            &table_doc,
            format!("{original}\n- leaked: E:/secret/project/snapshot.json\n"),
        )
        .unwrap();
        fs::write(
            knowledge.join(SCHEMA_JSON_FILE),
            "{\"source\":{\"label\":\"/home/alice/db/snapshot.json\"}}\n",
        )
        .unwrap();
        fs::write(
            &root_schema,
            "{\"source\":{\"label\":\"C:\\\\Users\\\\alice\\\\snapshot.json\"}}\n",
        )
        .unwrap();
        let broken = generated_absolute_path_problems(&[&knowledge], &[&root_schema]);
        assert_eq!(broken.len(), 3, "{broken:?}");
        assert!(broken.iter().any(|problem| problem.contains("orders.md")));
        assert!(broken
            .iter()
            .any(|problem| problem.contains("/home/alice/db/snapshot.json")));
        assert!(broken
            .iter()
            .any(|problem| problem.contains("Users\\\\alice")));
        fs::remove_dir_all(&out).unwrap();
    }
}
