use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_export::confirmed::ConfirmedFieldRow;
use dbcanon_export::knowledge::{
    annotation_source_label, column_comment_confirmed, has_comment, KnowledgeCounts, SemanticMap,
};
use dbcanon_export::markdown::{escape_cell, render_row};
use dbcanon_export::registry::RegistryDocument;
use dbcanon_types::annotations::AnnotationSource;
use dbcanon_types::assets::{
    is_temporary_object, GapEntry, GapReport, ASSETS_SCHEMA_VERSION, GAP_CROSS_TABLE_FIELD,
    GAP_DUPLICATE_TABLE_NAME, GAP_METRIC_CONFLICT, GAP_MISSING_COLUMN_COMMENT,
    GAP_MISSING_TABLE_COMMENT, GAP_SAME_COMMENT_DIFFERENT_DATA, GAP_SAME_NAME_DIFFERENT_MEANING,
    GAP_SOURCE_FAILURE, GAP_SQL_PARSE_FAILURE, PRIORITY_P0, PRIORITY_P1, PRIORITY_P2,
    SEVERITY_HIGH, SEVERITY_LOW, SEVERITY_MEDIUM, VIEW_DEFINITION_PARSEABLE,
    VIEW_DEFINITION_UNPARSEABLE,
};
use dbcanon_types::changeset::ChangeSet;
use dbcanon_types::{AssetStatus, Catalog, ExportLang, ScanSnapshot, TableMeta};

use dbcanon_sql::dialect::SqlDialect;

use crate::assets::view_inventory;

pub const ASSET_REPORT_DIR: &str = "报告";
pub const REPORT_VERSION: &str = dbcanon_export::confirmed::REPORT_FORMAT_VERSION;
pub const CONFIRMED_SEMANTICS_DIR_ZH: &str = "05-口径确认";
pub const CONFIRMED_SEMANTICS_DIR_EN: &str = "05-confirmed";
pub const LEGACY_CONFIRMED_CONTRACT_FILE: &str = "已确认口径.md";
pub const SQL_DRAFT_DIR_ZH: &str = "05-口径确认/SQL草稿";
pub const SQL_DRAFT_DIR_EN: &str = "05-confirmed/sql-drafts";

const LEGACY_REPORT_FILES: [&str; 6] = [
    "00-一页纸.md",
    "01-问题清单.md",
    "02-字段字典.csv",
    "03-表清单.md",
    "已确认口径.md",
    "变更清单.md",
];
const LEGACY_REPORT_DIRS: [&str; 1] = ["sql草稿"];

const REVIEW_TOP_FIELD_LIMIT: usize = 3;
const REVIEW_FOCUS_LIMIT: usize = 20;
const HOTSPOT_LIMIT: usize = 20;
const TOP_SHARE_LIMIT: usize = 5;
const SAME_NAME_SAMPLE_LIMIT: usize = 6;
const LAYER_LIST_PREVIEW: usize = 10;

pub struct ReportLayout {
    pub readme: &'static str,
    pub overview: &'static str,
    pub table_list: &'static str,
    pub view_list: &'static str,
    pub field_dictionary_csv: &'static str,
    pub field_dictionary_guide: &'static str,
    pub same_name_csv: &'static str,
    pub issue_list: &'static str,
    pub gap_ledger_csv: &'static str,
    pub comment_hotspots: &'static str,
    pub review_csv: &'static str,
    pub confirmed_contract: &'static str,
    pub sql_draft_guide: &'static str,
    pub sql_draft_dir: &'static str,
    pub change_log: &'static str,
}

const LAYOUT_ZH: ReportLayout = ReportLayout {
    readme: "00-报告说明.md",
    overview: "01-资产总览.md",
    table_list: "02-资产清单/02-1-表清单.md",
    view_list: "02-资产清单/02-2-视图清单.md",
    field_dictionary_csv: "03-字段字典/03-1-字段字典.csv",
    field_dictionary_guide: "03-字段字典/03-2-字段字典说明.md",
    same_name_csv: "03-字段字典/03-3-同名字段索引.csv",
    issue_list: "04-问题与风险/04-1-问题清单.md",
    gap_ledger_csv: "04-问题与风险/04-2-缺口台账.csv",
    comment_hotspots: "04-问题与风险/04-3-补注释热点.md",
    review_csv: "04-问题与风险/04-4-复核候选.csv",
    confirmed_contract: "05-口径确认/05-1-已确认口径.md",
    sql_draft_guide: "05-口径确认/05-2-SQL草稿说明.md",
    sql_draft_dir: SQL_DRAFT_DIR_ZH,
    change_log: "06-变更记录.md",
};

const LAYOUT_EN: ReportLayout = ReportLayout {
    readme: "00-readme.md",
    overview: "01-overview.md",
    table_list: "02-inventory/02-1-tables.md",
    view_list: "02-inventory/02-2-views.md",
    field_dictionary_csv: "03-dictionary/03-1-field-dictionary.csv",
    field_dictionary_guide: "03-dictionary/03-2-dictionary-guide.md",
    same_name_csv: "03-dictionary/03-3-same-name-index.csv",
    issue_list: "04-issues/04-1-issue-list.md",
    gap_ledger_csv: "04-issues/04-2-gap-ledger.csv",
    comment_hotspots: "04-issues/04-3-comment-hotspots.md",
    review_csv: "04-issues/04-4-review-candidates.csv",
    confirmed_contract: "05-confirmed/05-1-confirmed-semantics.md",
    sql_draft_guide: "05-confirmed/05-2-sql-draft-guide.md",
    sql_draft_dir: SQL_DRAFT_DIR_EN,
    change_log: "06-changes.md",
};

pub fn layout(lang: ExportLang) -> &'static ReportLayout {
    match lang {
        ExportLang::Zh => &LAYOUT_ZH,
        ExportLang::En => &LAYOUT_EN,
    }
}

pub fn report_path(relative: &str) -> String {
    format!("{ASSET_REPORT_DIR}/{relative}")
}

pub const CHANGESET_REPORT_FILE: &str = "06-变更记录.md";

pub fn changeset_report_path(lang: ExportLang) -> String {
    report_path(layout(lang).change_log)
}

pub fn confirmed_contract_path() -> String {
    report_path(LAYOUT_ZH.confirmed_contract)
}

pub fn confirmed_contract_path_for(lang: ExportLang) -> String {
    report_path(layout(lang).confirmed_contract)
}

pub fn sql_draft_dir_path(lang: ExportLang) -> String {
    report_path(layout(lang).sql_draft_dir)
}

pub fn sql_draft_path(project_root: &Path) -> PathBuf {
    project_root.join(sql_draft_dir_path(ExportLang::Zh))
}

pub fn locate_confirmed_contract(project_root: &Path) -> PathBuf {
    let candidates = [
        confirmed_contract_path_for(ExportLang::Zh),
        confirmed_contract_path_for(ExportLang::En),
        format!("{ASSET_REPORT_DIR}/{LEGACY_CONFIRMED_CONTRACT_FILE}"),
    ];
    for candidate in candidates {
        let path = project_root.join(&candidate);
        if path.is_file() {
            return path;
        }
    }
    project_root.join(confirmed_contract_path())
}

pub fn remove_legacy_report_files(project_root: &Path) {
    let report_dir = project_root.join(ASSET_REPORT_DIR);
    if !report_dir.is_dir() {
        return;
    }
    for name in LEGACY_REPORT_FILES {
        let path = report_dir.join(name);
        if path.is_file() {
            let _ = fs::remove_file(&path);
        }
    }
    for name in LEGACY_REPORT_DIRS {
        let path = report_dir.join(name);
        if path.is_dir() {
            let _ = fs::remove_dir_all(&path);
        }
    }
}

pub struct ReportInput<'a> {
    pub snapshot: &'a ScanSnapshot,
    pub catalog: &'a Catalog,
    pub gaps: &'a GapReport,
    pub registry: &'a RegistryDocument,
    pub semantics: &'a SemanticMap,
    pub counts: &'a KnowledgeCounts,
    pub source_label: &'a str,
    pub generated_at: &'a str,
    pub lang: ExportLang,
    pub dialect: SqlDialect,
    pub changeset: Option<&'a ChangeSet>,
    pub sql_documents: usize,
    pub sql_failures: usize,
}

struct LayerDef {
    zh: &'static str,
    en: &'static str,
    prefix: &'static str,
}

const LAYERS: [LayerDef; 8] = [
    LayerDef {
        zh: "ADS 应用层",
        en: "ADS application layer",
        prefix: "ads_",
    },
    LayerDef {
        zh: "DIM 维度层",
        en: "DIM dimension layer",
        prefix: "dim_",
    },
    LayerDef {
        zh: "DWD 明细层",
        en: "DWD detail layer",
        prefix: "dwd_",
    },
    LayerDef {
        zh: "DWS 汇总层",
        en: "DWS summary layer",
        prefix: "dws_",
    },
    LayerDef {
        zh: "ODS 贴源层",
        en: "ODS source layer",
        prefix: "ods_",
    },
    LayerDef {
        zh: "临时表 tmp_",
        en: "Temporary tables tmp_",
        prefix: "tmp_",
    },
    LayerDef {
        zh: "视图（v_）",
        en: "Views (v_)",
        prefix: "v_",
    },
    LayerDef {
        zh: "未分层 / 其他",
        en: "Unclassified / other",
        prefix: "",
    },
];

const UNCLASSIFIED: usize = 7;

fn percent(part: usize, whole: usize) -> String {
    if whole == 0 {
        return "—".to_string();
    }
    format!("{:.1}%", part as f64 * 100.0 / whole as f64)
}

fn pick(lang: ExportLang, zh: &'static str, en: &'static str) -> &'static str {
    match lang {
        ExportLang::Zh => zh,
        ExportLang::En => en,
    }
}

fn yes_no(value: bool, lang: ExportLang) -> &'static str {
    match (lang, value) {
        (ExportLang::En, true) => "Yes",
        (ExportLang::En, false) => "No",
        (ExportLang::Zh, true) => "是",
        (ExportLang::Zh, false) => "否",
    }
}

fn gap_kind_label(kind: &str, lang: ExportLang) -> &'static str {
    match (lang, kind) {
        (ExportLang::Zh, GAP_MISSING_TABLE_COMMENT) => "表缺注释",
        (ExportLang::Zh, GAP_MISSING_COLUMN_COMMENT) => "字段缺注释",
        (ExportLang::Zh, GAP_DUPLICATE_TABLE_NAME) => "同名对象",
        (ExportLang::Zh, GAP_CROSS_TABLE_FIELD) => "跨表同名字段",
        (ExportLang::Zh, GAP_SQL_PARSE_FAILURE) => "视图解析失败",
        (ExportLang::Zh, GAP_SOURCE_FAILURE) => "来源读取失败",
        (ExportLang::Zh, GAP_METRIC_CONFLICT) => "指标口径冲突",
        (ExportLang::Zh, GAP_SAME_COMMENT_DIFFERENT_DATA) => "注释相同但数据不一致",
        (ExportLang::Zh, GAP_SAME_NAME_DIFFERENT_MEANING) => "同名字段语义冲突",
        (ExportLang::Zh, _) => "其他问题",
        (ExportLang::En, GAP_MISSING_TABLE_COMMENT) => "missing table comment",
        (ExportLang::En, GAP_MISSING_COLUMN_COMMENT) => "missing field comment",
        (ExportLang::En, GAP_DUPLICATE_TABLE_NAME) => "duplicate object name",
        (ExportLang::En, GAP_CROSS_TABLE_FIELD) => "cross-table field name",
        (ExportLang::En, GAP_SQL_PARSE_FAILURE) => "view definition unparseable",
        (ExportLang::En, GAP_SOURCE_FAILURE) => "source read failure",
        (ExportLang::En, GAP_METRIC_CONFLICT) => "metric definition conflict",
        (ExportLang::En, GAP_SAME_COMMENT_DIFFERENT_DATA) => "same comment, different data",
        (ExportLang::En, GAP_SAME_NAME_DIFFERENT_MEANING) => "same field name, different meaning",
        (ExportLang::En, _) => "other issue",
    }
}

fn severity_label(severity: &str, lang: ExportLang) -> &'static str {
    match (lang, severity) {
        (ExportLang::Zh, SEVERITY_HIGH) => "高",
        (ExportLang::Zh, SEVERITY_MEDIUM) => "中",
        (ExportLang::Zh, SEVERITY_LOW) => "低",
        (ExportLang::Zh, _) => "其他",
        (ExportLang::En, SEVERITY_HIGH) => "high",
        (ExportLang::En, SEVERITY_MEDIUM) => "medium",
        (ExportLang::En, SEVERITY_LOW) => "low",
        (ExportLang::En, _) => "other",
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

fn layer_of(name: &str) -> usize {
    let lower = name.to_ascii_lowercase();
    for (index, layer) in LAYERS.iter().enumerate() {
        if index == UNCLASSIFIED {
            continue;
        }
        if lower.starts_with(layer.prefix) {
            return index;
        }
    }
    UNCLASSIFIED
}

fn layer_name(index: usize, lang: ExportLang) -> &'static str {
    pick(lang, LAYERS[index].zh, LAYERS[index].en)
}

fn looks_like_test(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("test") || lower.contains("ceshi") || name.contains("测试")
}

#[derive(Clone, Copy, Default)]
struct LayerStat {
    objects: usize,
    fields: usize,
    missing_fields: usize,
    missing_tables: usize,
}

fn layer_stat(tables: &[&TableMeta]) -> LayerStat {
    let mut stat = LayerStat::default();
    for table in tables {
        stat.objects += 1;
        stat.fields += table.columns.len();
        if !has_comment(table.comment.as_deref()) {
            stat.missing_tables += 1;
        }
        for column in &table.columns {
            if !column_comment_confirmed(column) {
                stat.missing_fields += 1;
            }
        }
    }
    stat
}

fn grouped_tables<'a>(tables: &[&'a TableMeta]) -> Vec<(usize, Vec<&'a TableMeta>)> {
    let mut buckets: Vec<Vec<&'a TableMeta>> = vec![Vec::new(); LAYERS.len()];
    for table in tables {
        buckets[layer_of(&table.name)].push(table);
    }
    let mut out: Vec<(usize, Vec<&'a TableMeta>)> = Vec::new();
    for (index, bucket) in buckets.into_iter().enumerate() {
        if !bucket.is_empty() {
            out.push((index, bucket));
        }
    }
    out
}

fn split_tables(catalog: &Catalog) -> (Vec<&TableMeta>, Vec<&TableMeta>) {
    let mut tables: Vec<&TableMeta> = Vec::new();
    let mut views: Vec<&TableMeta> = Vec::new();
    for table in &catalog.tables {
        if table.kind.eq_ignore_ascii_case("view") {
            views.push(table);
        } else {
            tables.push(table);
        }
    }
    tables.sort_by(|left, right| {
        left.name
            .to_ascii_lowercase()
            .cmp(&right.name.to_ascii_lowercase())
            .then_with(|| left.name.cmp(&right.name))
    });
    views.sort_by(|left, right| {
        left.name
            .to_ascii_lowercase()
            .cmp(&right.name.to_ascii_lowercase())
            .then_with(|| left.name.cmp(&right.name))
    });
    (tables, views)
}

fn missing_field_count(table: &TableMeta) -> usize {
    table
        .columns
        .iter()
        .filter(|column| !column_comment_confirmed(column))
        .count()
}

fn priority_count(gaps: &GapReport, priority: &str) -> usize {
    gaps.actionable
        .iter()
        .filter(|entry| entry.priority == priority)
        .count()
}

fn kind_priority_count(gaps: &GapReport, kind: &str, priority: &str) -> usize {
    gaps.actionable
        .iter()
        .filter(|entry| entry.kind == kind && entry.priority == priority)
        .count()
}

fn confirmed_field_count(registry: &RegistryDocument) -> usize {
    registry
        .field_mappings
        .iter()
        .filter(|mapping| mapping.status == AssetStatus::Confirmed)
        .count()
}

fn review_kind_count(gaps: &GapReport, kind: &str) -> usize {
    gaps.review
        .iter()
        .filter(|entry| entry.kind == kind)
        .count()
}

fn sorted_actionable(gaps: &GapReport) -> Vec<&GapEntry> {
    let mut entries: Vec<&GapEntry> = gaps.actionable.iter().collect();
    entries.sort_by(|left, right| {
        priority_rank(&left.priority)
            .cmp(&priority_rank(&right.priority))
            .then_with(|| left.kind.cmp(&right.kind))
            .then_with(|| left.subject.cmp(&right.subject))
    });
    entries
}

fn table_of_subject(subject: &str) -> &str {
    subject.split('.').next().unwrap_or(subject)
}

fn p1_field_groups(gaps: &GapReport) -> (Vec<(String, usize)>, usize) {
    let mut by_table: BTreeMap<String, usize> = BTreeMap::new();
    for entry in &gaps.actionable {
        if entry.kind != GAP_MISSING_COLUMN_COMMENT || entry.priority != PRIORITY_P1 {
            continue;
        }
        let table = table_of_subject(&entry.subject).to_string();
        *by_table.entry(table).or_default() += 1;
    }
    let total: usize = by_table.values().sum();
    let mut rows: Vec<(String, usize)> = by_table.into_iter().collect();
    rows.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    (rows, total)
}

struct SameNameRow {
    column: String,
    tables: Vec<String>,
    data_types: Vec<String>,
    comments: Vec<String>,
}

fn same_name_rows(catalog: &Catalog) -> Vec<SameNameRow> {
    let mut tables: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut types: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut comments: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for table in &catalog.tables {
        for column in &table.columns {
            tables
                .entry(column.name.clone())
                .or_default()
                .insert(table.name.clone());
            if !column.data_type.trim().is_empty() {
                types
                    .entry(column.name.clone())
                    .or_default()
                    .insert(column.data_type.clone());
            }
            if has_comment(column.comment.as_deref()) {
                comments.entry(column.name.clone()).or_default().insert(
                    column
                        .comment
                        .clone()
                        .unwrap_or_default()
                        .trim()
                        .to_string(),
                );
            }
        }
    }
    let mut rows: Vec<SameNameRow> = tables
        .into_iter()
        .filter(|(_, names)| names.len() > 1)
        .map(|(column, names)| SameNameRow {
            data_types: types
                .get(&column)
                .map(|values| values.iter().cloned().collect())
                .unwrap_or_default(),
            comments: comments
                .get(&column)
                .map(|values| values.iter().cloned().collect())
                .unwrap_or_default(),
            tables: names.into_iter().collect(),
            column,
        })
        .collect();
    rows.sort_by(|left, right| {
        right
            .tables
            .len()
            .cmp(&left.tables.len())
            .then_with(|| left.column.cmp(&right.column))
    });
    rows
}

fn single_line(value: &str) -> String {
    value
        .chars()
        .map(|character| match character {
            '\r' | '\n' => ' ',
            other => other,
        })
        .collect()
}

fn flatten_rows(rows: Vec<Vec<String>>) -> Vec<Vec<String>> {
    rows.into_iter()
        .map(|row| row.into_iter().map(|cell| single_line(&cell)).collect())
        .collect()
}

fn empty_cell_marker(lang: ExportLang) -> &'static str {
    pick(lang, "—", "—")
}

fn doc_header(
    input: &ReportInput,
    document_no: &str,
    title: &str,
    subtitle: Option<&str>,
) -> String {
    let counts = input.counts;
    let extra = match subtitle {
        Some(text) if !text.is_empty() => format!("　｜　{text}"),
        _ => String::new(),
    };
    let body = match input.lang {
        ExportLang::Zh => format!(
            "# {document_no} · {title}\n\n> **文档**　{document_no} {title}　｜　**报告**　数据资产报告 {REPORT_VERSION}（采集 {}）\n> **数据**　{}（只读 · {}）　对象 {} · 字段 {}\n> **密级**　内部 · 含客户数据库结构与字段口径，仅在项目内流转{extra}\n\n",
            escape_cell(input.generated_at),
            escape_cell(input.source_label),
            input.dialect.as_str(),
            counts.objects,
            counts.fields
        ),
        ExportLang::En => format!(
            "# {document_no} · {title}\n\n> **Document**　{document_no} {title}　｜　**Report**　Data asset report {REPORT_VERSION} (scanned {})\n> **Data**　{} (read-only · {})　objects {} · fields {}\n> **Classification**　Internal · contains customer schema and field semantics, keep it inside the project{extra}\n\n",
            escape_cell(input.generated_at),
            escape_cell(input.source_label),
            input.dialect.as_str(),
            counts.objects,
            counts.fields
        ),
    };
    body
}

fn toc_block(lang: ExportLang, items: &[String]) -> String {
    let mut out = String::new();
    out.push_str(pick(lang, "**目录**\n\n", "**Contents**\n\n"));
    for (index, item) in items.iter().enumerate() {
        out.push_str(&format!("{}. {}\n", index + 1, item));
    }
    out.push('\n');
    out
}

fn table_header(cells: &[&str]) -> String {
    let mut out = render_row(
        &cells
            .iter()
            .map(|cell| cell.to_string())
            .collect::<Vec<String>>(),
    );
    out.push('\n');
    out.push('|');
    for _ in cells {
        out.push_str(" --- |");
    }
    out.push('\n');
    out
}

fn row(cells: &[String]) -> String {
    let mut out = render_row(cells);
    out.push('\n');
    out
}

fn render_readme(input: &ReportInput) -> String {
    let counts = input.counts;
    let lang = input.lang;
    let files = layout(lang);
    let coverage = percent(counts.commented_fields, counts.fields);
    let mut out = String::new();
    out.push_str(match lang {
        ExportLang::Zh => "# 数据资产报告\n\n",
        ExportLang::En => "# Data asset report\n\n",
    });
    out.push_str(match lang {
        ExportLang::Zh => "| 文档信息 | |\n| --- | --- |\n",
        ExportLang::En => "| Document | |\n| --- | --- |\n",
    });
    let info_rows: Vec<(String, String)> = match lang {
        ExportLang::Zh => vec![
            (
                "项目".to_string(),
                format!("{}（只读 · {}）", escape_cell(input.source_label), input.dialect.as_str()),
            ),
            (
                "报告版本".to_string(),
                format!("{REPORT_VERSION}（首版）"),
            ),
            (
                "数据采集".to_string(),
                format!("{}，只读连接扫描，未写入源库", escape_cell(input.generated_at)),
            ),
            (
                "覆盖范围".to_string(),
                format!(
                    "{} 个对象：{} 张表、{} 个视图；{} 个字段",
                    counts.objects, counts.tables, counts.views, counts.fields
                ),
            ),
            (
                "密级".to_string(),
                "内部 · 含客户数据库结构与字段口径，仅在项目内流转".to_string(),
            ),
            (
                "工具".to_string(),
                format!(
                    "dbcanon {}（schema {}）",
                    env!("CARGO_PKG_VERSION"),
                    ASSETS_SCHEMA_VERSION
                ),
            ),
            ("作者".to_string(), "薛岳".to_string()),
            (
                "联系".to_string(),
                "xueyue88888888@gmail.com".to_string(),
            ),
        ],
        ExportLang::En => vec![
            (
                "Project".to_string(),
                format!("{} (read-only · {})", escape_cell(input.source_label), input.dialect.as_str()),
            ),
            (
                "Report version".to_string(),
                format!("{REPORT_VERSION} (first release)"),
            ),
            (
                "Scan".to_string(),
                format!(
                    "{}, read-only connection scan, nothing written to the source",
                    escape_cell(input.generated_at)
                ),
            ),
            (
                "Coverage".to_string(),
                format!(
                    "{} objects: {} tables, {} views; {} fields",
                    counts.objects, counts.tables, counts.views, counts.fields
                ),
            ),
            (
                "Classification".to_string(),
                "Internal · contains customer schema and field semantics, keep it inside the project"
                    .to_string(),
            ),
            (
                "Tool".to_string(),
                format!(
                    "dbcanon {} (schema {})",
                    env!("CARGO_PKG_VERSION"),
                    ASSETS_SCHEMA_VERSION
                ),
            ),
            ("Author".to_string(), "Xue Yue".to_string()),
            (
                "Contact".to_string(),
                "xueyue88888888@gmail.com".to_string(),
            ),
        ],
    };
    for (name, value) in info_rows {
        out.push_str(&row(&[escape_cell(&name), value]));
    }
    out.push('\n');

    out.push_str(match lang {
        ExportLang::Zh => "## 这份报告是什么\n\n",
        ExportLang::En => "## What this report is\n\n",
    });
    out.push_str(match lang {
        ExportLang::Zh => "一次只读扫描的交付物。把目标库的**结构、字段含义、注释缺口、已确认口径**整理成能直接阅读和签收的文档，回答四个问题：\n\n1. 库里有什么？—— 看 `01`、`02`\n2. 每个字段是什么意思？—— 看 `03`\n3. 哪里有问题、先修哪些？—— 看 `04`\n4. 口径怎么确认、确认后怎么留痕？—— 看 `05`\n\n本报告只描述结构和口径，**不含任何业务数据行，也不含连接凭据**。\n\n",
        ExportLang::En => "The deliverable of one read-only scan. It turns the target database's **structures, field meanings, comment gaps and confirmed semantics** into documents that can be read and signed off directly, answering four questions:\n\n1. What is in the database? — see `01` and `02`\n2. What does each field mean? — see `03`\n3. What is wrong, and what do we fix first? — see `04`\n4. How are semantics confirmed and recorded? — see `05`\n\nThis report only describes structures and semantics. It **contains no business data rows and no connection credentials**.\n\n",
    });

    out.push_str(match lang {
        ExportLang::Zh => "## 怎么读\n\n",
        ExportLang::En => "## How to read it\n\n",
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "- **只看结论（10 分钟）**：读 `{}`，一页纸，看完就能决定这周先动哪几件事。\n- **要接手或开发（1 小时）**：按 `02 → 03 → 04` 顺序读。02 告诉你对象在哪一层，03 查字段含义，04 是待办清单和验收标准。\n- **要确认口径（长期）**：在 `{}` 里填「中文含义 / 口径」，下次生成时自动收编，不会被静默覆盖。\n- **要给 AI 读**：整个 `knowledge/` 目录是冻结的机器契约，结构和计数自校验，不要手改、不要改名。\n- **要重新导入平台**：用顶层的 `registry.yaml` 与 `schema.json`。\n\n",
            files.overview, files.confirmed_contract
        ),
        ExportLang::En => format!(
            "- **Conclusions only (10 minutes)**: read `{}`, one page; it is enough to decide what to move this week.\n- **Taking over or building (1 hour)**: read `02 → 03 → 04` in order. 02 tells you which layer an object lives in, 03 looks up field meaning, 04 is the to-do list and the acceptance criteria.\n- **Confirming semantics (ongoing)**: fill in 中文含义 / 口径 in `{}`; the next generation picks it up instead of silently dropping it.\n- **Feeding an AI**: the whole `knowledge/` directory is a frozen machine contract whose structure and counts self-validate; never edit or rename it by hand.\n- **Re-importing into a platform**: use the top-level `registry.yaml` and `schema.json`.\n\n",
            files.overview, files.confirmed_contract
        ),
    });

    out.push_str(match lang {
        ExportLang::Zh => "## 目录\n\n",
        ExportLang::En => "## Contents\n\n",
    });
    out.push_str(match lang {
        ExportLang::Zh => "| 编号 | 文件 | 内容 | 主要读者 |\n| --- | --- | --- | --- |\n",
        ExportLang::En => "| No. | File | Content | Primary reader |\n| --- | --- | --- | --- |\n",
    });
    for (no, path, content, reader) in readme_index(input) {
        out.push_str(&row(&[
            no.to_string(),
            escape_cell(&path),
            content,
            reader.to_string(),
        ]));
    }
    out.push('\n');

    out.push_str(match lang {
        ExportLang::Zh => "## 使用约定\n\n",
        ExportLang::En => "## Conventions\n\n",
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "- **数字口径**：对象 {} = 表 {} + 视图 {}；字段 {} 含视图字段。所有计数与 `manifest.json` 一致，改动后请以 manifest 为准。\n- **注释覆盖率**：已注释字段 ÷ 字段总数 = {} ÷ {} = {}。\n- **命名**：表名、字段名保持源库原样（大小写、下划线不做美化），便于与 SQL 对照。\n- **CSV**：全部为 UTF-8 带 BOM，Excel 双击不乱码；行数上万时用「筛选/透视」而不是滚动。\n- **不写进报告的**：业务数据行、连接密码、客户个人信息。\n",
            counts.objects,
            counts.tables,
            counts.views,
            counts.fields,
            counts.commented_fields,
            counts.fields,
            coverage
        ),
        ExportLang::En => format!(
            "- **Counting rules**: objects {} = tables {} + views {}; fields {} include view fields. Every count matches `manifest.json`; treat the manifest as the source of truth after changes.\n- **Comment coverage**: commented fields ÷ total fields = {} ÷ {} = {}.\n- **Naming**: table and field names keep the source spelling (case and underscores are not normalised) so they can be matched against SQL.\n- **CSV**: all files are UTF-8 with BOM, so Excel opens them correctly; with tens of thousands of rows use filter/pivot instead of scrolling.\n- **Not in the report**: business data rows, connection passwords, customer personal information.\n",
            counts.objects,
            counts.tables,
            counts.views,
            counts.fields,
            counts.commented_fields,
            counts.fields,
            coverage
        ),
    });
    out
}

fn readme_index(input: &ReportInput) -> Vec<(&'static str, String, String, &'static str)> {
    let lang = input.lang;
    let files = layout(lang);
    let counts = input.counts;
    let summary = &input.gaps.summary;
    match lang {
        ExportLang::Zh => vec![
            (
                "—",
                files.readme.to_string(),
                "本说明：报告是什么、怎么读、目录".to_string(),
                "所有人",
            ),
            (
                "01",
                files.overview.to_string(),
                "一页纸：关键数字、分层体检、四类问题、本周动作".to_string(),
                "决策者",
            ),
            (
                "02",
                files.table_list.to_string(),
                format!("{} 张表，按数仓层级分组，每组带小计", counts.tables),
                "开发 / 数据负责人",
            ),
            (
                "02",
                files.view_list.to_string(),
                format!("{} 个视图，含定义解析状态与注释缺口", counts.views),
                "开发",
            ),
            (
                "03",
                files.field_dictionary_csv.to_string(),
                format!("{} 个字段全量字典（Excel 直接打开）", counts.fields),
                "开发 / 业务",
            ),
            (
                "03",
                files.field_dictionary_guide.to_string(),
                "12 列各是什么、怎么筛、口径四列怎么用".to_string(),
                "所有人",
            ),
            (
                "03",
                files.same_name_csv.to_string(),
                format!(
                    "{} 个跨表同名字段，含类型与注释差异",
                    counts.cross_table_field_names
                ),
                "开发",
            ),
            (
                "04",
                files.issue_list.to_string(),
                format!(
                    "P1 待办（表注释 {} 条 + 字段注释 {} 张表），逐条给成因与处理",
                    kind_priority_count(input.gaps, GAP_MISSING_TABLE_COMMENT, PRIORITY_P1),
                    p1_field_groups(input.gaps).0.len()
                ),
                "开发 / 数据负责人",
            ),
            (
                "04",
                files.gap_ledger_csv.to_string(),
                format!("{} 条可执行缺口全量台账", summary.actionable_total),
                "开发",
            ),
            (
                "04",
                files.comment_hotspots.to_string(),
                format!(
                    "{} 张缺表注释 + {} 张字段注释热点，按 ROI 排序",
                    counts.missing_table_comments,
                    p1_field_groups(input.gaps).0.len()
                ),
                "数据负责人",
            ),
            (
                "04",
                files.review_csv.to_string(),
                format!("{} 条语义待复核（同名字段异义）", summary.review_listed),
                "业务 / 数据负责人",
            ),
            (
                "05",
                files.confirmed_contract.to_string(),
                "人工确认的唯一编辑入口（含填写格式示例）".to_string(),
                "业务 / 数据负责人",
            ),
            (
                "05",
                files.sql_draft_guide.to_string(),
                "确认后可导出的 SQL 草稿放哪、怎么命名".to_string(),
                "开发",
            ),
            (
                "06",
                files.change_log.to_string(),
                "报告版本、生成参数、与上一版的差异".to_string(),
                "所有人",
            ),
            (
                "90",
                "knowledge/".to_string(),
                format!(
                    "给 AI 读的冻结契约（{} 篇表文档 + 字典 + 缺口）",
                    counts.objects
                ),
                "AI / 程序",
            ),
        ],
        ExportLang::En => vec![
            (
                "—",
                files.readme.to_string(),
                "This document: what the report is, how to read it, contents".to_string(),
                "everyone",
            ),
            (
                "01",
                files.overview.to_string(),
                "One page: key numbers, layer health, four kinds of issues, this week's moves"
                    .to_string(),
                "decision makers",
            ),
            (
                "02",
                files.table_list.to_string(),
                format!(
                    "{} tables grouped by warehouse layer, each group with subtotals",
                    counts.tables
                ),
                "engineering / data owners",
            ),
            (
                "02",
                files.view_list.to_string(),
                format!(
                    "{} views with definition parse status and comment gaps",
                    counts.views
                ),
                "engineering",
            ),
            (
                "03",
                files.field_dictionary_csv.to_string(),
                format!("all {} fields as one dictionary (opens in Excel)", counts.fields),
                "engineering / business",
            ),
            (
                "03",
                files.field_dictionary_guide.to_string(),
                "What the 12 columns are, how to filter, how the four semantic columns work"
                    .to_string(),
                "everyone",
            ),
            (
                "03",
                files.same_name_csv.to_string(),
                format!(
                    "{} field names shared across tables, with type and comment differences",
                    counts.cross_table_field_names
                ),
                "engineering",
            ),
            (
                "04",
                files.issue_list.to_string(),
                format!(
                    "P1 backlog ({} table comments + {} tables of field comments), each with cause and action",
                    kind_priority_count(input.gaps, GAP_MISSING_TABLE_COMMENT, PRIORITY_P1),
                    p1_field_groups(input.gaps).0.len()
                ),
                "engineering / data owners",
            ),
            (
                "04",
                files.gap_ledger_csv.to_string(),
                format!("all {} actionable gaps", summary.actionable_total),
                "engineering",
            ),
            (
                "04",
                files.comment_hotspots.to_string(),
                format!(
                    "{} tables missing comments + top {} field-comment hotspots, ranked by ROI",
                    counts.missing_table_comments,
                    p1_field_groups(input.gaps).0.len()
                ),
                "data owners",
            ),
            (
                "04",
                files.review_csv.to_string(),
                format!(
                    "{} semantics awaiting review (same name, different meaning)",
                    summary.review_listed
                ),
                "business / data owners",
            ),
            (
                "05",
                files.confirmed_contract.to_string(),
                "The single human editing entry for confirmed semantics (with format examples)"
                    .to_string(),
                "business / data owners",
            ),
            (
                "05",
                files.sql_draft_guide.to_string(),
                "Where the SQL drafts go once semantics are confirmed, and how they are named"
                    .to_string(),
                "engineering",
            ),
            (
                "06",
                files.change_log.to_string(),
                "Report version, generation parameters, differences from the previous release"
                    .to_string(),
                "everyone",
            ),
            (
                "90",
                "knowledge/".to_string(),
                format!(
                    "the frozen contract for AI ({} table documents + dictionary + gaps)",
                    counts.objects
                ),
                "AI / programs",
            ),
        ],
    }
}

fn layer_verdict(index: usize, stat: LayerStat, lang: ExportLang) -> String {
    if index == 5 {
        return pick(
            lang,
            "不要逐字段补，先定去留",
            "do not annotate field by field, decide first whether to keep them",
        )
        .to_string();
    }
    if index == 6 && stat.fields > 0 && stat.missing_fields == stat.fields {
        return pick(
            lang,
            "零注释：先补，或确认下线",
            "no comments at all: annotate or retire",
        )
        .to_string();
    }
    if stat.missing_fields == 0 && stat.missing_tables == 0 {
        return pick(lang, "健康", "healthy").to_string();
    }
    let mut parts: Vec<String> = Vec::new();
    if stat.missing_fields > 0 {
        parts.push(match lang {
            ExportLang::Zh => format!("缺 {} 个字段注释", stat.missing_fields),
            ExportLang::En => format!("{} field comments missing", stat.missing_fields),
        });
    }
    if stat.missing_tables > 0 {
        parts.push(match lang {
            ExportLang::Zh => format!("缺 {} 张表注释", stat.missing_tables),
            ExportLang::En => format!("{} table comments missing", stat.missing_tables),
        });
    }
    let joined = parts.join(pick(lang, "，", ", "));
    if stat.missing_fields * 10 <= stat.fields {
        match lang {
            ExportLang::Zh => format!("良好，{joined}"),
            ExportLang::En => format!("good, {joined}"),
        }
    } else {
        match lang {
            ExportLang::Zh => format!("重点关注：{joined}"),
            ExportLang::En => format!("needs attention: {joined}"),
        }
    }
}

fn top_same_name_fields(catalog: &Catalog, limit: usize) -> Vec<(String, usize)> {
    let mut rows: Vec<(String, usize)> = same_name_rows(catalog)
        .iter()
        .map(|entry| (entry.column.clone(), entry.tables.len()))
        .collect();
    rows.truncate(limit);
    rows
}

fn render_overview(input: &ReportInput) -> String {
    let lang = input.lang;
    let counts = input.counts;
    let summary = &input.gaps.summary;
    let (tables, views) = split_tables(input.catalog);
    let coverage = percent(counts.commented_fields, counts.fields);
    let confirmed = confirmed_field_count(input.registry);
    let p0 = priority_count(input.gaps, PRIORITY_P0);
    let p1 = priority_count(input.gaps, PRIORITY_P1);
    let p2 = priority_count(input.gaps, PRIORITY_P2);
    let (p1_rows, p1_total) = p1_field_groups(input.gaps);
    let p1_tables = kind_priority_count(input.gaps, GAP_MISSING_TABLE_COMMENT, PRIORITY_P1);
    let top_share: usize = p1_rows
        .iter()
        .take(TOP_SHARE_LIMIT)
        .map(|item| item.1)
        .sum();
    let top_fields: usize = p1_rows
        .iter()
        .take(TOP_SHARE_LIMIT)
        .map(|item| item.1)
        .sum();
    let rest_fields = p1_total.saturating_sub(top_fields);
    let tmp_tables = tables
        .iter()
        .filter(|table| layer_of(&table.name) == 5)
        .count();
    let top3 = top_same_name_fields(input.catalog, REVIEW_TOP_FIELD_LIMIT);
    let top3_text = top3
        .iter()
        .map(|(name, count)| format!("`{name}` {count}"))
        .collect::<Vec<String>>()
        .join(pick(lang, "、", ", "));

    let mut out = String::new();
    out.push_str(&doc_header(
        input,
        "01",
        pick(lang, "资产总览", "Overview"),
        None,
    ));
    out.push_str(match lang {
        ExportLang::Zh => "## 一句话结论\n\n",
        ExportLang::En => "## One-sentence conclusion\n\n",
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "共 **{} 个对象（{} 张表、{} 个视图）、{} 个字段**，字段注释覆盖 **{}**；结构元数据齐备，仍需处理 **{} 项**可执行缺口，其中 P1 {} 项、P2 {} 项，**已有 {} 个字段经过人工确认**。本周先补 {} 张表注释和 {} 张表的 {} 个关键字段注释，即可把 P1 缺口清零、覆盖率推到 {} 以上。\n\n",
            counts.objects,
            counts.tables,
            counts.views,
            counts.fields,
            coverage,
            summary.actionable_total,
            p1,
            p2,
            confirmed,
            p1_tables,
            p1_rows.len(),
            p1_total,
            percent(counts.commented_fields + p1_total, counts.fields)
        ),
        ExportLang::En => format!(
            "**{} objects ({} tables, {} views), {} fields**, field comment coverage **{}**; the structural metadata is complete, yet **{} actionable gaps** remain (P1 {}, P2 {}) and **{} fields have been confirmed by a human**. Annotating {} tables and the {} key fields of {} tables this week clears every P1 gap and pushes coverage past {}.\n\n",
            counts.objects,
            counts.tables,
            counts.views,
            counts.fields,
            coverage,
            summary.actionable_total,
            p1,
            p2,
            confirmed,
            p1_tables,
            p1_total,
            p1_rows.len(),
            percent(counts.commented_fields + p1_total, counts.fields)
        ),
    });

    out.push_str(match lang {
        ExportLang::Zh => "## 关键数字\n\n",
        ExportLang::En => "## Key numbers\n\n",
    });
    out.push_str(&table_header(&match lang {
        ExportLang::Zh => [
            "对象总数",
            "表",
            "视图",
            "字段总数",
            "注释覆盖",
            "待处理问题",
            "人工确认",
        ],
        ExportLang::En => [
            "Objects",
            "Tables",
            "Views",
            "Fields",
            "Comment coverage",
            "Open gaps",
            "Human confirmed",
        ],
    }));
    out.push_str(&row(&[
        counts.objects.to_string(),
        counts.tables.to_string(),
        counts.views.to_string(),
        counts.fields.to_string(),
        format!("**{coverage}**"),
        format!("**{}**", summary.actionable_total),
        format!("**{confirmed}**"),
    ]));
    out.push('\n');
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "> {} = 可执行缺口（P0 {} + P1 {} + P2 {}）；另有 {} 条「同名字段语义」待复核，需要业务参与判断，不在 {} 内。\n\n",
            summary.actionable_total,
            p0,
            p1,
            p2,
            summary.review_total,
            summary.actionable_total
        ),
        ExportLang::En => format!(
            "> {} actionable gaps (P0 {} + P1 {} + P2 {}); a further {} same-name field semantics await review and need business judgement, so they are not part of {}.\n\n",
            summary.actionable_total,
            p0,
            p1,
            p2,
            summary.review_total,
            summary.actionable_total
        ),
    });

    out.push_str(match lang {
        ExportLang::Zh => "## 分层体检\n\n",
        ExportLang::En => "## Layer health check\n\n",
    });
    out.push_str(&table_header(&match lang {
        ExportLang::Zh => ["层级", "对象", "字段", "注释覆盖", "缺表注释", "结论"],
        ExportLang::En => [
            "Layer",
            "Objects",
            "Fields",
            "Comment coverage",
            "Missing table comments",
            "Verdict",
        ],
    }));
    let mut total = LayerStat::default();
    for (index, group) in grouped_tables(&input.catalog.tables.iter().collect::<Vec<&TableMeta>>())
    {
        let stat = layer_stat(&group);
        total.objects += stat.objects;
        total.fields += stat.fields;
        total.missing_fields += stat.missing_fields;
        total.missing_tables += stat.missing_tables;
        out.push_str(&row(&[
            escape_cell(layer_name(index, lang)),
            stat.objects.to_string(),
            stat.fields.to_string(),
            percent(stat.fields - stat.missing_fields, stat.fields),
            stat.missing_tables.to_string(),
            escape_cell(&layer_verdict(index, stat, lang)),
        ]));
    }
    out.push_str(&row(&[
        format!("**{}**", pick(lang, "合计", "Total")),
        format!("**{}**", total.objects),
        format!("**{}**", total.fields),
        format!(
            "**{}**",
            percent(total.fields - total.missing_fields, total.fields)
        ),
        format!("**{}**", total.missing_tables),
        String::new(),
    ]));
    out.push('\n');

    out.push_str(match lang {
        ExportLang::Zh => "## 四类问题，先动哪些\n\n",
        ExportLang::En => "## Four kinds of issues, and what to fix first\n\n",
    });
    let top_two = p1_rows
        .iter()
        .take(2)
        .map(|(table, count)| format!("`{table}` {count} 个"))
        .collect::<Vec<String>>();
    let largest_view = views
        .iter()
        .max_by_key(|table| table.columns.len())
        .map(|table| (table.name.clone(), table.columns.len()));
    let tmp_missing: usize = tables
        .iter()
        .filter(|table| layer_of(&table.name) == 5)
        .map(|table| missing_field_count(table))
        .sum();
    let view_fields: usize = views.iter().map(|table| table.columns.len()).sum();
    let view_commented = view_fields
        - views
            .iter()
            .map(|table| missing_field_count(table))
            .sum::<usize>();
    let mut bullets: Vec<String> = Vec::new();
    bullets.push(match lang {
        ExportLang::Zh => format!(
            "1. **注释缺口高度集中，补起来不难**：{} 个 P1 字段缺注释只分布在 {} 张表，前 {} 张占 {}（{}）。补完这 {} 张，P1 字段缺口清零。\n",
            p1_total,
            p1_rows.len(),
            TOP_SHARE_LIMIT.min(p1_rows.len()),
            percent(top_share, p1_total),
            top_two.join(pick(lang, "、", ", ")),
            p1_rows.len()
        ),
        ExportLang::En => format!(
            "1. **The comment gap is concentrated, so it is cheap to close**: {} P1 field comments are missing across only {} tables, and the top {} hold {} ({}). Annotating those {} tables clears the P1 field gap.\n",
            p1_total,
            p1_rows.len(),
            TOP_SHARE_LIMIT.min(p1_rows.len()),
            percent(top_share, p1_total),
            top_two.join(", "),
            p1_rows.len()
        ),
    });
    let largest_view_text = match &largest_view {
        Some((name, fields)) => match lang {
            ExportLang::Zh => format!("其中 `{name}`（{fields} 字段）体量最大，建议优先补"),
            ExportLang::En => {
                format!("`{name}` ({fields} fields) is the largest, so annotate it first")
            }
        },
        None => pick(lang, "无视图", "no views").to_string(),
    };
    bullets.push(match lang {
        ExportLang::Zh => format!(
            "2. **视图是零注释区**：{} 个视图 {} 个字段中 {} 个无注释；{}。\n",
            counts.views,
            view_fields,
            view_fields - view_commented,
            largest_view_text
        ),
        ExportLang::En => format!(
            "2. **Views are a comment-free zone**: {} of the {} fields across {} views carry no comment; {}.\n",
            view_fields - view_commented,
            view_fields,
            counts.views,
            largest_view_text
        ),
    });
    bullets.push(match lang {
        ExportLang::Zh => format!(
            "3. **{} 张表没有表注释，其中 {} 张是临时表**：真正要补的业务表只有 {} 张。{} 张 `tmp_` 日期表贡献了 {} 个缺注释字段——逐字段补是浪费，正确做法是标注归属与保留期限、确认可清理的批次。\n",
            counts.missing_table_comments, tmp_tables, p1_tables, tmp_tables, tmp_missing
        ),
        ExportLang::En => format!(
            "3. **{} tables carry no table comment, and {} of them are temporary**: only {} business tables really need one. The {} `tmp_` date-batched tables contribute {} uncommented fields; annotating them field by field is wasted work. Tag owner and retention instead, then confirm which batches can be dropped.\n",
            counts.missing_table_comments, tmp_tables, p1_tables, tmp_tables, tmp_missing
        ),
    });
    bullets.push(match lang {
        ExportLang::Zh => format!(
            "4. **同名异义是最需要业务参与的一类**：{} 个字段名跨表重复，{} 条语义待复核（出现表数最多的字段名：{}）。建议按「出现表数最多的前 {REVIEW_FOCUS_LIMIT} 个字段名」集中确认一次，一次消掉大量重复条目。\n",
            counts.cross_table_field_names,
            summary.review_total,
            top3_text,
        ),
        ExportLang::En => format!(
            "4. **Same name, different meaning needs the business side most**: {} field names repeat across tables and {} semantics await review (most widespread: {}). Confirm the top {REVIEW_FOCUS_LIMIT} field names in one session and a large share of the duplicates disappears at once.\n",
            counts.cross_table_field_names,
            summary.review_total,
            top3_text,
        ),
    });
    for bullet in bullets {
        out.push_str(&bullet);
    }
    out.push('\n');

    out.push_str(match lang {
        ExportLang::Zh => "## 本周四步\n\n",
        ExportLang::En => "## Four steps this week\n\n",
    });
    out.push_str(&table_header(&match lang {
        ExportLang::Zh => ["阶段", "动作", "完成标志"],
        ExportLang::En => ["Stage", "Action", "Done when"],
    }));
    let after_top = percent(counts.commented_fields + top_fields, counts.fields);
    let after_all = percent(counts.commented_fields + p1_total, counts.fields);
    let steps: Vec<(String, String, String)> = match lang {
        ExportLang::Zh => vec![
            (
                "第 1 天".to_string(),
                format!("{p1_tables} 张业务表补表注释；确认同名视图/重复版本的唯一归属"),
                "P1 表注释 = 0".to_string(),
            ),
            (
                "第 2–3 天".to_string(),
                format!(
                    "前 {} 张热点表补字段注释（{top_fields} 个，占 P1 的 {}）",
                    TOP_SHARE_LIMIT.min(p1_rows.len()),
                    percent(top_fields, p1_total)
                ),
                format!("覆盖率 ≥ {after_top}"),
            ),
            (
                "第 4–5 天".to_string(),
                format!(
                    "剩余 {} 张表补字段注释（{rest_fields} 个）",
                    p1_rows.len().saturating_sub(TOP_SHARE_LIMIT)
                ),
                format!("P1 字段 = 0，覆盖率 ≥ {after_all}"),
            ),
            (
                "并线".to_string(),
                format!("按高频字段名确认同名异义；给出 {tmp_tables} 张 tmp 表去留清单"),
                "复核候选数下降".to_string(),
            ),
        ],
        ExportLang::En => vec![
            (
                "Day 1".to_string(),
                format!("annotate {p1_tables} business tables; agree on the single owner of duplicate views/versions"),
                "P1 table comments = 0".to_string(),
            ),
            (
                "Day 2-3".to_string(),
                format!(
                    "annotate the top {} hotspot tables ({top_fields} fields, {} of P1)",
                    TOP_SHARE_LIMIT.min(p1_rows.len()),
                    percent(top_fields, p1_total)
                ),
                format!("coverage ≥ {after_top}"),
            ),
            (
                "Day 4-5".to_string(),
                format!(
                    "annotate the remaining {} tables ({rest_fields} fields)",
                    p1_rows.len().saturating_sub(TOP_SHARE_LIMIT)
                ),
                format!("P1 fields = 0, coverage ≥ {after_all}"),
            ),
            (
                "In parallel".to_string(),
                format!("confirm same-name semantics; decide the fate of {tmp_tables} tmp tables"),
                "review candidates trending down".to_string(),
            ),
        ],
    };
    for (stage, action, done) in steps {
        out.push_str(&row(&[
            escape_cell(&stage),
            escape_cell(&action),
            escape_cell(&done),
        ]));
    }
    out.push('\n');

    out.push_str(match lang {
        ExportLang::Zh => "## 谁读什么\n\n",
        ExportLang::En => "## Who reads what\n\n",
    });
    let files = layout(lang);
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "- **决策者**：读完本页即可，需要细节再看 `{}` 的问题总览与验收标准。\n- **开发/数据负责人**：`02`（对象在哪层）→ `03`（字段含义）→ `04`（待办与验收）。\n- **业务/口径负责人**：`{}` 是唯一编辑入口；`{}` 列出需业务拍板的同名异义。\n- **AI/程序**：只读 `knowledge/`，它是冻结契约，不要手改。\n",
            files.issue_list, files.confirmed_contract, files.review_csv
        ),
        ExportLang::En => format!(
            "- **Decision makers**: this page is enough; go to `{}` for the issue overview and acceptance criteria.\n- **Engineering / data owners**: `02` (which layer) → `03` (field meaning) → `04` (backlog and acceptance).\n- **Business / semantics owners**: `{}` is the only editing entry; `{}` lists the same-name conflicts that need a decision.\n- **AI / programs**: read only `knowledge/`, the frozen contract. Never edit it by hand.\n",
            files.issue_list, files.confirmed_contract, files.review_csv
        ),
    });
    out.push('\n');
    out
}

fn render_table_list(input: &ReportInput) -> String {
    let lang = input.lang;
    let counts = input.counts;
    let (tables, views) = split_tables(input.catalog);
    let groups = grouped_tables(&tables);
    let view_stat = layer_stat(&views);
    let mut toc: Vec<String> =
        vec![pick(lang, "分组规则与总计", "Grouping rules and totals").to_string()];
    for (index, group) in &groups {
        toc.push(match lang {
            ExportLang::Zh => format!("{}（{} 张）", layer_name(*index, lang), group.len()),
            ExportLang::En => format!("{} ({} tables)", layer_name(*index, lang), group.len()),
        });
    }
    toc.push(pick(lang, "读法与提醒", "How to read this, and cautions").to_string());

    let mut out = String::new();
    out.push_str(&doc_header(
        input,
        "02-1",
        pick(lang, "表清单", "Table list"),
        Some(pick(lang, "按数仓层级分组", "grouped by warehouse layer")),
    ));
    out.push_str(&toc_block(lang, &toc));
    out.push_str(match lang {
        ExportLang::Zh => "## 分组规则与总计\n\n",
        ExportLang::En => "## Grouping rules and totals\n\n",
    });
    out.push_str(match lang {
        ExportLang::Zh => "按表名前缀归属层级，一张表只进一组；分组与源库命名一致，不做业务猜测。未命中层面前缀的对象归入「未分层 / 其他」。\n\n",
        ExportLang::En => "A table belongs to the layer named by its name prefix, and only to one group; the grouping follows source naming instead of guessing business meaning. Objects that match no prefix fall into \"Unclassified / other\".\n\n",
    });
    out.push_str(&table_header(&match lang {
        ExportLang::Zh => [
            "层级",
            "表数",
            "字段数",
            "缺注释字段",
            "注释覆盖",
            "缺表注释",
        ],
        ExportLang::En => [
            "Layer",
            "Tables",
            "Fields",
            "Fields missing comments",
            "Comment coverage",
            "Missing table comments",
        ],
    }));
    let mut total = LayerStat::default();
    for (index, group) in &groups {
        let stat = layer_stat(group);
        total.objects += stat.objects;
        total.fields += stat.fields;
        total.missing_fields += stat.missing_fields;
        total.missing_tables += stat.missing_tables;
        out.push_str(&row(&[
            escape_cell(layer_name(*index, lang)),
            stat.objects.to_string(),
            stat.fields.to_string(),
            stat.missing_fields.to_string(),
            percent(stat.fields - stat.missing_fields, stat.fields),
            stat.missing_tables.to_string(),
        ]));
    }
    out.push_str(&row(&[
        format!(
            "**{}**",
            pick(
                lang,
                "合计（仅表，不含视图）",
                "Total (tables only, views excluded)"
            )
        ),
        format!("**{}**", total.objects),
        format!("**{}**", total.fields),
        format!("**{}**", total.missing_fields),
        format!(
            "**{}**",
            percent(total.fields - total.missing_fields, total.fields)
        ),
        format!("**{}**", total.missing_tables),
    ]));
    out.push('\n');
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "> 本表只统计 {} 张表。{} 个视图共 {} 个字段、{} 张缺表注释不在本表（见 `{}`）；{} + {} = {} 个字段，与总数 {} 一致。含视图后全库覆盖率为 {}（{} / {}）。\n\n",
            counts.tables,
            counts.views,
            view_stat.fields,
            view_stat.missing_tables,
            layout(lang).view_list,
            total.fields,
            view_stat.fields,
            total.fields + view_stat.fields,
            counts.fields,
            percent(counts.commented_fields, counts.fields),
            counts.commented_fields,
            counts.fields
        ),
        ExportLang::En => format!(
            "> This table counts only the {} tables. The {} views hold {} fields and {} missing table comments, both outside this table (see `{}`); {} + {} = {} fields, matching the {} total. Including views, library-wide coverage is {} ({} / {}).\n\n",
            counts.tables,
            counts.views,
            view_stat.fields,
            view_stat.missing_tables,
            layout(lang).view_list,
            total.fields,
            view_stat.fields,
            total.fields + view_stat.fields,
            counts.fields,
            percent(counts.commented_fields, counts.fields),
            counts.commented_fields,
            counts.fields
        ),
    });

    let mut index = 0;
    for (layer_index, group) in &groups {
        let stat = layer_stat(group);
        out.push_str(&match lang {
            ExportLang::Zh => format!(
                "## {}（{} 张 / {} 字段 / 覆盖 {}）\n\n",
                layer_name(*layer_index, lang),
                group.len(),
                stat.fields,
                percent(stat.fields - stat.missing_fields, stat.fields)
            ),
            ExportLang::En => format!(
                "## {} ({} tables / {} fields / coverage {})\n\n",
                layer_name(*layer_index, lang),
                group.len(),
                stat.fields,
                percent(stat.fields - stat.missing_fields, stat.fields)
            ),
        });
        out.push_str(match lang {
            ExportLang::Zh => "按表名前缀归属，组内按表名字母序排列。\n\n",
            ExportLang::En => {
                "Assigned by name prefix; sorted alphabetically inside the group.\n\n"
            }
        });
        out.push_str(&table_header(&match lang {
            ExportLang::Zh => ["#", "表名", "类型", "字段数", "缺注释", "注释覆盖", "标记"],
            ExportLang::En => [
                "#",
                "Table",
                "Kind",
                "Fields",
                "Missing comments",
                "Comment coverage",
                "Marks",
            ],
        }));
        for table in group {
            index += 1;
            let fields = table.columns.len();
            let missing = missing_field_count(table);
            let mut marks: Vec<String> = Vec::new();
            if is_temporary_object(&table.name) {
                marks.push(pick(lang, "临时", "temporary").to_string());
            }
            if looks_like_test(&table.name) {
                marks.push(pick(lang, "测试", "test").to_string());
            }
            if !has_comment(table.comment.as_deref()) {
                marks.push(pick(lang, "缺表注释", "no table comment").to_string());
            }
            let marks_text = if marks.is_empty() {
                empty_cell_marker(lang).to_string()
            } else {
                escape_cell(&marks.join(pick(lang, "、", ", ")))
            };
            out.push_str(&row(&[
                index.to_string(),
                escape_cell(&table.name),
                escape_cell(&table.kind),
                fields.to_string(),
                missing.to_string(),
                percent(fields - missing, fields),
                marks_text,
            ]));
        }
        out.push('\n');
    }

    let zero_coverage = tables
        .iter()
        .filter(|table| {
            let fields = table.columns.len();
            fields > 0 && missing_field_count(table) == fields
        })
        .count();
    let tmp_tables = tables
        .iter()
        .filter(|table| layer_of(&table.name) == 5)
        .count();
    let tmp_missing: usize = tables
        .iter()
        .filter(|table| layer_of(&table.name) == 5)
        .map(|table| missing_field_count(table))
        .sum();
    let test_tables = tables
        .iter()
        .filter(|table| looks_like_test(&table.name))
        .count();
    let marked = tables
        .iter()
        .filter(|table| is_temporary_object(&table.name) || looks_like_test(&table.name))
        .count();
    let unclassified = tables
        .iter()
        .filter(|table| layer_of(&table.name) == UNCLASSIFIED)
        .count();

    out.push_str("---\n\n");
    out.push_str(match lang {
        ExportLang::Zh => "## 读法与提醒\n\n",
        ExportLang::En => "## How to read this, and cautions\n\n",
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "- **注释覆盖 0% 的表有 {} 张**：基本都是临时表、测试表或取数用表，先判断它是否还需要保留，再决定补注释还是清理（见 `{}`）。\n- **标记「临时」「测试」的表共 {} 张**（tmp_ 层 {} 张 + 测试命名 {} 张，可能重叠）。tmp_ 表贡献了 {} 个缺注释字段，占全部字段缺口的 {}，但**不建议逐字段补**。\n- 表名保持源库原样（含大小写混用），便于与 SQL、报表直接对照；不要据此当成命名规范示范。\n- 「未分层 / 其他」共 {} 张，多数是 SAP 原始表、`input_*` 取数表与测试表，下游引用前先确认归属。\n",
            zero_coverage,
            layout(lang).comment_hotspots,
            marked,
            tmp_tables,
            test_tables,
            tmp_missing,
            percent(tmp_missing, counts.missing_field_comments),
            unclassified
        ),
        ExportLang::En => format!(
            "- **{} tables have 0% comment coverage**: mostly temporary, test or staging tables. Decide whether they should exist before annotating or dropping them (see `{}`).\n- **{} tables are marked temporary or test** ({} in the tmp_ layer + {} named like a test, possibly overlapping). The tmp_ tables contribute {} uncommented fields, {} of the whole field gap, and **annotating them field by field is not worth it**.\n- Table names keep the source spelling (mixed case included) so they can be matched against SQL and reports; do not read them as a naming convention.\n- \"Unclassified / other\" holds {} tables, mostly raw SAP tables, `input_*` staging tables and test tables; confirm ownership before referencing them downstream.\n",
            zero_coverage,
            layout(lang).comment_hotspots,
            marked,
            tmp_tables,
            test_tables,
            tmp_missing,
            percent(tmp_missing, counts.missing_field_comments),
            unclassified
        ),
    });
    out.push('\n');
    out
}

fn render_view_list(input: &ReportInput) -> String {
    let lang = input.lang;
    let counts = input.counts;
    let (_, views) = split_tables(input.catalog);
    let view_stat = layer_stat(&views);
    let inventory = view_inventory(input.snapshot, input.dialect);
    let parseable = inventory
        .iter()
        .filter(|view| view.definition_status == VIEW_DEFINITION_PARSEABLE)
        .count();
    let failures: Vec<&str> = inventory
        .iter()
        .filter(|view| view.definition_status == VIEW_DEFINITION_UNPARSEABLE)
        .map(|view| view.name.as_str())
        .collect();
    let conflicts: BTreeMap<&str, usize> = {
        let mut map: BTreeMap<&str, usize> = BTreeMap::new();
        for entry in &input.gaps.actionable {
            if entry.kind == GAP_METRIC_CONFLICT {
                *map.entry(entry.subject.as_str()).or_default() += 1;
            }
        }
        map
    };
    let mut duplicates: Vec<Vec<String>> = Vec::new();
    {
        let mut buckets: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for table in &views {
            let mut key = table.name.to_ascii_lowercase();
            for marker in ["_all", "_rt", "_bak", "_backup"] {
                if let Some(stripped) = key.strip_suffix(marker) {
                    key = stripped.to_string();
                }
            }
            let key = key.replace("_rt_", "_");
            buckets.entry(key).or_default().push(table.name.clone());
        }
        for names in buckets.into_values() {
            if names.len() > 1 {
                duplicates.push(names);
            }
        }
    }

    let mut out = String::new();
    out.push_str(&doc_header(
        input,
        "02-2",
        pick(lang, "视图清单", "View list"),
        Some(pick(
            lang,
            "口径随源表变化",
            "semantics follow the base tables",
        )),
    ));
    out.push_str(match lang {
        ExportLang::Zh => "## 什么情况下看这份表\n\n",
        ExportLang::En => "## When to read this\n\n",
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "视图不存数据，字段含义随底层表变化；改报表或对不上数时，先在这里确认视图是否可用。**{} 个视图的字段里有 {} 个没有注释（覆盖 {}），是覆盖率的第二大缺口。**\n\n",
            counts.views,
            view_stat.missing_fields,
            percent(view_stat.fields - view_stat.missing_fields, view_stat.fields)
        ),
        ExportLang::En => format!(
            "A view stores no data, so field meaning follows the base tables; when a report changes or numbers disagree, check here first whether the view is usable. **{} of the {} view fields carry no comment (coverage {}), the second largest gap in coverage.**\n\n",
            view_stat.missing_fields,
            view_stat.fields,
            percent(view_stat.fields - view_stat.missing_fields, view_stat.fields)
        ),
    });
    out.push_str(&table_header(&match lang {
        ExportLang::Zh => [
            "#",
            "视图",
            "字段数",
            "缺注释",
            "表注释",
            "定义解析",
            "备注",
        ],
        ExportLang::En => [
            "#",
            "View",
            "Fields",
            "Missing comments",
            "Table comment",
            "Definition parse",
            "Notes",
        ],
    }));
    for (index, table) in views.iter().enumerate() {
        let fields = table.columns.len();
        let missing = missing_field_count(table);
        let parse = if failures.contains(&table.name.as_str()) {
            pick(lang, "**失败**", "**failed**")
        } else {
            pick(lang, "通过", "passed")
        };
        let mut notes: Vec<String> = Vec::new();
        if let Some(count) = conflicts.get(table.name.as_str()) {
            notes.push(match lang {
                ExportLang::Zh => format!("{count} 处指标口径冲突"),
                ExportLang::En => format!("{count} metric definition conflict(s)"),
            });
        }
        if !has_comment(table.comment.as_deref()) {
            notes.push(pick(lang, "无表注释", "no table comment").to_string());
        }
        let notes_text = if notes.is_empty() {
            pick(lang, "结构完整", "structure complete").to_string()
        } else {
            notes.join(pick(lang, "；", "; "))
        };
        out.push_str(&row(&[
            (index + 1).to_string(),
            escape_cell(&table.name),
            fields.to_string(),
            missing.to_string(),
            match table.comment.as_deref() {
                Some(comment) if has_comment(Some(comment)) => escape_cell(comment),
                _ => empty_cell_marker(lang).to_string(),
            },
            parse.to_string(),
            escape_cell(&notes_text),
        ]));
    }
    out.push('\n');
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "合计 {} 个视图、{} 个字段，其中 {} 个缺注释；**定义解析 {}/{} 通过**{}。\n\n",
            counts.views,
            view_stat.fields,
            view_stat.missing_fields,
            parseable,
            counts.views,
            if failures.is_empty() {
                "，均可作为口径依据（口径待确认，但 SQL 能还原）".to_string()
            } else {
                format!(
                    "，失败 {} 个：{}",
                    failures.len(),
                    failures.join("、")
                )
            }
        ),
        ExportLang::En => format!(
            "{} views, {} fields, {} of them uncommented; **definition parse {}/{} passed**{}.\n\n",
            counts.views,
            view_stat.fields,
            view_stat.missing_fields,
            parseable,
            counts.views,
            if failures.is_empty() {
                ", so all of them can back a definition (semantics still need confirmation, but the SQL can be reproduced)".to_string()
            } else {
                format!(", {} failed: {}", failures.len(), failures.join(", "))
            }
        ),
    });

    out.push_str(match lang {
        ExportLang::Zh => "## 需要关注的几件事\n\n",
        ExportLang::En => "## Things to watch\n\n",
    });
    let largest = views
        .iter()
        .max_by_key(|table| table.columns.len())
        .map(|table| (table.name.clone(), table.columns.len()));
    if let Some((name, fields)) = largest {
        out.push_str(&match lang {
            ExportLang::Zh => format!(
                "1. **视图注释缺口**：{} 个字段没有注释，其中 `{name}`（{fields} 字段）体量最大，建议优先补。\n",
                view_stat.missing_fields
            ),
            ExportLang::En => format!(
                "1. **View comment gap**: {} fields have no comment, and `{name}` ({fields} fields) is the largest, so annotate it first.\n",
                view_stat.missing_fields
            ),
        });
    }
    if !duplicates.is_empty() {
        let listed = duplicates
            .iter()
            .map(|names| names.join(" / "))
            .collect::<Vec<String>>()
            .join(pick(lang, "；", "; "));
        out.push_str(&match lang {
            ExportLang::Zh => format!(
                "2. **命名只差大小写或后缀的视图共 {} 组**：{listed}。这类视图口径难分辨，建议业务确认唯一版本，其余下线，避免并存各自演化。\n",
                duplicates.len()
            ),
            ExportLang::En => format!(
                "2. **{} groups of views differ only by case or a suffix**: {listed}. Their semantics are hard to tell apart; agree on the single version and retire the rest before they drift apart.\n",
                duplicates.len()
            ),
        });
    }
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "3. **定义解析状态**：本版 {}/{} 通过{}。解析口径为按来源方言 {} 解析视图定义；`--` 注释不要求空格，set 运算前的 ORDER BY 不影响抽取。\n",
            parseable,
            counts.views,
            if failures.is_empty() {
                "，视图 SQL 可以完整还原，可用于血缘与口径推导".to_string()
            } else {
                format!("，{} 个失败的视图 SQL 无法完整还原", failures.len())
            },
            input.dialect.as_str()
        ),
        ExportLang::En => format!(
            "3. **Definition parse status**: {}/{} passed in this release{}. Definitions are parsed with the source dialect {}; `--` comments need no trailing space and an ORDER BY before a set operation does not block extraction.\n",
            parseable,
            counts.views,
            if failures.is_empty() {
                ", so the view SQL can be reproduced in full for lineage and semantics work".to_string()
            } else {
                format!(", and {} view definitions cannot be reproduced", failures.len())
            },
            input.dialect.as_str()
        ),
    });
    out.push('\n');
    out
}

fn render_field_dictionary_csv(input: &ReportInput) -> String {
    let lang = input.lang;
    let header = match lang {
        ExportLang::Zh => [
            "表",
            "字段",
            "数据类型",
            "可空",
            "主键",
            "唯一",
            "字段注释",
            "注释来源",
            "已确认口径",
            "口径说明",
            "来源",
            "确认时间",
        ],
        ExportLang::En => [
            "Table",
            "Field",
            "Data type",
            "Nullable",
            "Primary key",
            "Unique",
            "Column comment",
            "Comment source",
            "Confirmed meaning",
            "Definition",
            "Source",
            "Confirmed at",
        ],
    };
    let mut tables: Vec<&TableMeta> = input.catalog.tables.iter().collect();
    tables.sort_by(|left, right| left.name.cmp(&right.name));
    let definition_by_id: BTreeMap<&str, Option<&str>> = input
        .registry
        .concepts
        .iter()
        .map(|concept| (concept.id.as_str(), concept.definition.as_deref()))
        .collect();
    let mut definition_by_field: BTreeMap<(String, String), String> = BTreeMap::new();
    for mapping in &input.registry.field_mappings {
        if mapping.status != AssetStatus::Confirmed {
            continue;
        }
        if let Some(concept_id) = mapping.concept_id.as_deref() {
            if let Some(Some(definition)) = definition_by_id.get(concept_id) {
                definition_by_field.insert(
                    (mapping.field.table.clone(), mapping.field.column.clone()),
                    (*definition).to_string(),
                );
            }
        }
    }
    let mut rows: Vec<Vec<String>> = Vec::new();
    for table in tables {
        for column in &table.columns {
            let comment = column.comment.clone().unwrap_or_default();
            let source_label = match column
                .comment_source
                .as_deref()
                .and_then(AnnotationSource::from_code)
            {
                Some(source) => annotation_source_label(source, lang).to_string(),
                None => {
                    if has_comment(column.comment.as_deref()) {
                        annotation_source_label(AnnotationSource::SourceDb, lang).to_string()
                    } else {
                        String::new()
                    }
                }
            };
            let semantic = input
                .semantics
                .get(&(table.name.clone(), column.name.clone()));
            let (concept, note, semantic_source) = match semantic {
                Some(entry) => (
                    entry.concept.clone().unwrap_or_default(),
                    definition_by_field
                        .get(&(table.name.clone(), column.name.clone()))
                        .cloned()
                        .or_else(|| entry.note.clone())
                        .unwrap_or_default(),
                    if entry.concept.is_some() {
                        pick(lang, "人工", "human").to_string()
                    } else {
                        String::new()
                    },
                ),
                None => (String::new(), String::new(), String::new()),
            };
            rows.push(vec![
                table.name.clone(),
                column.name.clone(),
                column.data_type.clone(),
                yes_no(column.nullable, lang).to_string(),
                yes_no(column.primary_key, lang).to_string(),
                yes_no(column.unique, lang).to_string(),
                comment,
                source_label,
                concept,
                note,
                semantic_source,
                String::new(),
            ]);
        }
    }
    dbcanon_export::csv::render_csv(&header, &rows)
}

fn render_field_dictionary_guide(input: &ReportInput) -> String {
    let lang = input.lang;
    let counts = input.counts;
    let (_, views) = split_tables(input.catalog);
    let view_stat = layer_stat(&views);
    let confirmed = input
        .registry
        .field_mappings
        .iter()
        .filter(|mapping| mapping.status == AssetStatus::Confirmed)
        .count();
    let files = layout(lang);
    let toc = match lang {
        ExportLang::Zh => vec![
            "这份表是什么".to_string(),
            "12 列各是什么".to_string(),
            "怎么用（Excel 打开后）".to_string(),
            "打开注意".to_string(),
        ],
        ExportLang::En => vec![
            "What this file is".to_string(),
            "What the 12 columns are".to_string(),
            "How to use it (in Excel)".to_string(),
            "Caveats when opening".to_string(),
        ],
    };
    let mut out = String::new();
    out.push_str(&doc_header(
        input,
        "03-2",
        pick(lang, "字段字典说明", "Dictionary guide"),
        None,
    ));
    out.push_str(&toc_block(lang, &toc));
    out.push_str(match lang {
        ExportLang::Zh => "## 这份表是什么\n\n",
        ExportLang::En => "## What this file is\n\n",
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "`{}` 是全库字段清单，一行一个字段，共 {} 行（含 {} 个视图的 {} 个字段）。它是这份报告里唯一「按字段说话」的底表：查某个字段什么意思、哪些字段还没注释、口径确认到哪一步，都在这里。\n\n",
            files.field_dictionary_csv, counts.fields, counts.views, view_stat.fields
        ),
        ExportLang::En => format!(
            "`{}` is the field inventory of the whole library, one field per row, {} rows in total (including {} fields of the {} views). It is the only field-level base table in this report: field meaning, uncommented fields and confirmation state all live here.\n\n",
            files.field_dictionary_csv, counts.fields, counts.views, view_stat.fields
        ),
    });
    out.push_str(match lang {
        ExportLang::Zh => "## 12 列各是什么\n\n",
        ExportLang::En => "## What the 12 columns are\n\n",
    });
    out.push_str(&table_header(&match lang {
        ExportLang::Zh => ["列", "含义", "说明"],
        ExportLang::En => ["Column", "Meaning", "Notes"],
    }));
    let columns: Vec<(&str, &str, String)> = match lang {
        ExportLang::Zh => vec![
            ("表", "表名或视图名", "与源库一致".to_string()),
            ("字段", "字段名", "与源库一致".to_string()),
            (
                "数据类型",
                "varchar / int / decimal / datetime 等",
                "源库原始类型".to_string(),
            ),
            ("可空", "是 / 否", "是否允许 NULL".to_string()),
            (
                "主键",
                "是 / 否",
                format!(
                    "本次扫描返回主键字段 {} 个",
                    input
                        .catalog
                        .tables
                        .iter()
                        .flat_map(|table| table.columns.iter())
                        .filter(|column| column.primary_key)
                        .count()
                ),
            ),
            (
                "唯一",
                "是 / 否",
                format!(
                    "本次扫描返回唯一字段 {} 个",
                    input
                        .catalog
                        .tables
                        .iter()
                        .flat_map(|table| table.columns.iter())
                        .filter(|column| column.unique)
                        .count()
                ),
            ),
            ("字段注释", "源库里的字段注释", "可能为空".to_string()),
            (
                "注释来源",
                "源库 / 人工 / AI建议 / 空",
                "空 = 该字段无注释".to_string(),
            ),
            (
                "**已确认口径**",
                "人工确认后的中文含义",
                format!("由 `{}` 回填", files.confirmed_contract),
            ),
            (
                "**口径说明**",
                "人工确认的计算/统计口径",
                "同上".to_string(),
            ),
            (
                "**来源**",
                "人工 / AI建议 / 源库",
                "口径这条信息从哪来".to_string(),
            ),
            ("**确认时间**", "ISO8601 时间", "人工确认的时间".to_string()),
        ],
        ExportLang::En => vec![
            (
                "Table",
                "Table or view name",
                "as in the source".to_string(),
            ),
            ("Field", "Field name", "as in the source".to_string()),
            (
                "Data type",
                "varchar / int / decimal / datetime ...",
                "original source type".to_string(),
            ),
            (
                "Nullable",
                "Yes / No",
                "whether NULL is allowed".to_string(),
            ),
            (
                "Primary key",
                "Yes / No",
                format!(
                    "{} fields reported as primary keys by this scan",
                    input
                        .catalog
                        .tables
                        .iter()
                        .flat_map(|table| table.columns.iter())
                        .filter(|column| column.primary_key)
                        .count()
                ),
            ),
            (
                "Unique",
                "Yes / No",
                format!(
                    "{} fields reported as unique by this scan",
                    input
                        .catalog
                        .tables
                        .iter()
                        .flat_map(|table| table.columns.iter())
                        .filter(|column| column.unique)
                        .count()
                ),
            ),
            (
                "Column comment",
                "comment stored in the source",
                "may be empty".to_string(),
            ),
            (
                "Comment source",
                "source db / human / AI suggestion / empty",
                "empty means the field has no comment".to_string(),
            ),
            (
                "**Confirmed meaning**",
                "human-confirmed plain-language meaning",
                format!("filled in from `{}`", files.confirmed_contract),
            ),
            (
                "**Definition**",
                "human-confirmed calculation",
                "same as above".to_string(),
            ),
            (
                "**Source**",
                "human / AI suggestion / source db",
                "where the semantics came from".to_string(),
            ),
            (
                "**Confirmed at**",
                "ISO8601 timestamp",
                "when a human confirmed it".to_string(),
            ),
        ],
    };
    for (name, meaning, notes) in columns {
        out.push_str(&row(&[
            escape_cell(name),
            escape_cell(meaning),
            escape_cell(&notes),
        ]));
    }
    out.push('\n');
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "后四列是「人写的」，其余八列是扫描时自动取的。**不要在 CSV 里手改后四列**——下轮重生成会覆盖。正确做法是在 `{}` 里填，重新生成时自动收编。\n\n",
            files.confirmed_contract
        ),
        ExportLang::En => format!(
            "The last four columns are written by humans; the other eight are captured by the scan. **Do not edit the last four columns in the CSV** — the next run overwrites them. Fill them in `{}` instead and regeneration picks them up.\n\n",
            files.confirmed_contract
        ),
    });
    out.push_str(match lang {
        ExportLang::Zh => "## 怎么用（Excel 打开后）\n\n",
        ExportLang::En => "## How to use it (in Excel)\n\n",
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "1. **查某张表**：选中首行 → 数据 → 筛选 → 「表」列搜表名。\n2. **找还没注释的字段**：筛「注释来源」为空，得到 {} 行；再按「表」列透视，就是各表的补注释工作量。\n3. **看某字段在几张表出现**：同名同义/异义看 `{}`，比在这张 {} 行的大表里翻更快。\n4. **抽样核对口径**：筛「来源」= 人工 的行，即已人工确认过的字段（本版 {} 行）。\n\n",
            counts.missing_field_comments,
            files.same_name_csv,
            counts.fields,
            confirmed
        ),
        ExportLang::En => format!(
            "1. **Look up a table**: select the header row → Data → Filter → filter the Table column.\n2. **Find uncommented fields**: filter Comment source is empty, which yields {} rows; pivot by Table to get the annotation workload per table.\n3. **See how wide a field name is**: check `{}` for same-name semantics instead of scrolling this {} row sheet.\n4. **Sample confirmed semantics**: filter Source = human to see the fields already confirmed ({} rows in this release).\n\n",
            counts.missing_field_comments,
            files.same_name_csv,
            counts.fields,
            confirmed
        ),
    });
    out.push_str(match lang {
        ExportLang::Zh => "## 打开注意\n\n",
        ExportLang::En => "## Caveats when opening\n\n",
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "- 文件为 **UTF-8 带 BOM**，Excel 双击不乱码；用程序读取时注意跳过首字节 `\\uFEFF`。\n- {} 行，Excel 直接打开正常；WPS/Numbers 同样可用。\n- 排序为「按表名、表内原始字段序号」，与 `knowledge/tables/<表名>.md` 的顺序一致，可互相核对。\n",
            counts.fields
        ),
        ExportLang::En => format!(
            "- The file is **UTF-8 with BOM**, so Excel opens it correctly; programmatic readers must skip the leading `\\uFEFF`.\n- {} rows; Excel, WPS and Numbers all handle it.\n- Rows are ordered by table name and then by the original field position, matching `knowledge/tables/<table>.md` so the two can be cross-checked.\n",
            counts.fields
        ),
    });
    out.push('\n');
    out
}

fn render_same_name_csv(input: &ReportInput) -> String {
    let lang = input.lang;
    let header = match lang {
        ExportLang::Zh => [
            "字段名",
            "出现表数",
            "数据类型",
            "注释一致性",
            "注释条数",
            "注释样例（最多6条）",
            "示例表（最多6个）",
        ],
        ExportLang::En => [
            "Field name",
            "Tables",
            "Data types",
            "Comment consistency",
            "Distinct comments",
            "Comment samples (up to 6)",
            "Sample tables (up to 6)",
        ],
    };
    let mut rows: Vec<Vec<String>> = Vec::new();
    for entry in same_name_rows(input.catalog) {
        let type_note = if entry.data_types.len() > 1 {
            pick(lang, "类型不一致", "type mismatch")
        } else {
            pick(lang, "类型一致", "types match")
        };
        let comment_note = if entry.comments.len() > 1 {
            pick(lang, "注释不一致", "comments differ")
        } else {
            pick(lang, "注释一致", "comments match")
        };
        let sample = entry
            .comments
            .iter()
            .take(SAME_NAME_SAMPLE_LIMIT)
            .cloned()
            .collect::<Vec<String>>()
            .join(pick(lang, "；", "; "));
        rows.push(vec![
            entry.column,
            entry.tables.len().to_string(),
            entry.data_types.join(" / "),
            format!("{type_note} / {comment_note}"),
            entry.comments.len().to_string(),
            sample,
            entry
                .tables
                .iter()
                .take(SAME_NAME_SAMPLE_LIMIT)
                .cloned()
                .collect::<Vec<String>>()
                .join(pick(lang, "、", ", ")),
        ]);
    }
    dbcanon_export::csv::render_csv(&header, &flatten_rows(rows))
}

fn render_issue_list(input: &ReportInput) -> String {
    let lang = input.lang;
    let counts = input.counts;
    let summary = &input.gaps.summary;
    let p0 = priority_count(input.gaps, PRIORITY_P0);
    let p1 = priority_count(input.gaps, PRIORITY_P1);
    let p2 = priority_count(input.gaps, PRIORITY_P2);
    let p1_table_comments = kind_priority_count(input.gaps, GAP_MISSING_TABLE_COMMENT, PRIORITY_P1);
    let p1_field_comments =
        kind_priority_count(input.gaps, GAP_MISSING_COLUMN_COMMENT, PRIORITY_P1);
    let p2_table_comments = kind_priority_count(input.gaps, GAP_MISSING_TABLE_COMMENT, PRIORITY_P2);
    let p2_field_comments =
        kind_priority_count(input.gaps, GAP_MISSING_COLUMN_COMMENT, PRIORITY_P2);
    let (p1_rows, p1_total) = p1_field_groups(input.gaps);
    let top_share: usize = p1_rows
        .iter()
        .take(TOP_SHARE_LIMIT)
        .map(|item| item.1)
        .sum();
    let semantic_conflicts = review_kind_count(input.gaps, GAP_SAME_NAME_DIFFERENT_MEANING);
    let cross_table = review_kind_count(input.gaps, GAP_CROSS_TABLE_FIELD);
    let top_fields = top_same_name_fields(input.catalog, REVIEW_TOP_FIELD_LIMIT)
        .iter()
        .map(|(name, count)| format!("`{name}` {count}"))
        .collect::<Vec<String>>()
        .join(pick(lang, "、", ", "));
    let coverage = percent(counts.commented_fields, counts.fields);
    let mut toc: Vec<String> = Vec::new();
    toc.push(pick(lang, "问题总览", "Issue overview").to_string());
    toc.push(match lang {
        ExportLang::Zh => format!("P1 缺表注释（{p1_table_comments} 条）"),
        ExportLang::En => format!("P1 missing table comments ({p1_table_comments})"),
    });
    toc.push(match lang {
        ExportLang::Zh => format!("P1 字段缺注释（{} 张表）", p1_rows.len()),
        ExportLang::En => format!("P1 missing field comments ({} tables)", p1_rows.len()),
    });
    toc.push(pick(lang, "P2 批量补注释", "P2 bulk annotation").to_string());
    toc.push(match lang {
        ExportLang::Zh => format!("待复核：同名字段语义（{} 条）", summary.review_total),
        ExportLang::En => format!(
            "Awaiting review: same-name semantics ({})",
            summary.review_total
        ),
    });
    toc.push(pick(lang, "验收标准", "Acceptance criteria").to_string());

    let mut out = String::new();
    out.push_str(&doc_header(
        input,
        "04-1",
        pick(lang, "问题清单", "Issue list"),
        Some(pick(
            lang,
            "先修哪些、怎么验收",
            "what to fix first and how it is accepted",
        )),
    ));
    out.push_str(&toc_block(lang, &toc));
    out.push_str(match lang {
        ExportLang::Zh => "## 问题总览\n\n",
        ExportLang::En => "## Issue overview\n\n",
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "扫描把问题分两层：**可执行（actionable，{} 条）**——现在就能动手修，本文件逐条给处理办法；**待复核（review，{} 条）**——需要业务判断同名字段是不是一回事，清单里只列前 {} 条（`{}`）。\n\n",
            summary.actionable_total,
            summary.review_total,
            summary.review_listed,
            layout(lang).review_csv
        ),
        ExportLang::En => format!(
            "The scan splits issues in two: **actionable ({} items)**, fixable right now and covered item by item here; and **awaiting review ({} items)**, which need a business decision on whether same-name fields mean the same thing — only the first {} are listed (`{}`).\n\n",
            summary.actionable_total,
            summary.review_total,
            summary.review_listed,
            layout(lang).review_csv
        ),
    });
    out.push_str(&table_header(&match lang {
        ExportLang::Zh => ["级别", "条数", "是什么", "处理时点"],
        ExportLang::En => ["Priority", "Count", "What it is", "When"],
    }));
    out.push_str(&row(&[
        pick(lang, "P0 阻断", "P0 blocker").to_string(),
        p0.to_string(),
        match lang {
            ExportLang::Zh => {
                if p0 == 0 {
                    "无（视图定义解析已全部通过）".to_string()
                } else {
                    format!("视图定义解析失败 {p0} 个")
                }
            }
            ExportLang::En => {
                if p0 == 0 {
                    "none (every view definition parses)".to_string()
                } else {
                    format!("{p0} unparseable view definitions")
                }
            }
        },
        empty_cell_marker(lang).to_string(),
    ]));
    out.push_str(&row(&[
        pick(lang, "P1 高", "P1 high").to_string(),
        p1.to_string(),
        match lang {
            ExportLang::Zh => format!(
                "缺表注释 {p1_table_comments} + 缺字段注释 {p1_field_comments}"
            ),
            ExportLang::En => format!(
                "{p1_table_comments} missing table comments + {p1_field_comments} missing field comments"
            ),
        },
        pick(lang, "本周", "this week").to_string(),
    ]));
    out.push_str(&row(&[
        pick(lang, "P2 批量", "P2 bulk").to_string(),
        p2.to_string(),
        match lang {
            ExportLang::Zh => format!("表注释 {p2_table_comments} + 字段注释 {p2_field_comments}"),
            ExportLang::En => {
                format!("{p2_table_comments} table comments + {p2_field_comments} field comments")
            }
        },
        pick(lang, "本月或随清理", "this month or with cleanup").to_string(),
    ]));
    out.push_str(&row(&[
        format!("**{}**", pick(lang, "合计", "Total")),
        format!("**{}**", summary.actionable_total),
        String::new(),
        String::new(),
    ]));
    out.push('\n');
    let parse_failures = input.gaps.summary.parse_failures;
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "> P0 状态：本版视图定义解析失败 {parse_failures} 个；指标口径冲突 {} 个。P0 为 0 表示视图 SQL 均可完整还原。\n\n",
            input.gaps.summary.metric_conflicts
        ),
        ExportLang::En => format!(
            "> P0 status: {parse_failures} unparseable view definitions and {} metric conflicts in this release. P0 = 0 means every view SQL can be reproduced.\n\n",
            input.gaps.summary.metric_conflicts
        ),
    });

    out.push_str(&match lang {
        ExportLang::Zh => format!("## P1 缺表注释（{p1_table_comments} 条）\n\n"),
        ExportLang::En => format!("## P1 missing table comments ({p1_table_comments})\n\n"),
    });
    out.push_str(match lang {
        ExportLang::Zh => "表注释是报表选表时唯一能看懂的说明，优先级高于字段注释。逐条如下，处理动作统一为「补表注释」：\n\n",
        ExportLang::En => "A table comment is the only explanation available when picking a table for a report, so it ranks above field comments. Each item follows; the action is always \"add the table comment\":\n\n",
    });
    out.push_str(&table_header(&match lang {
        ExportLang::Zh => ["#", "对象", "归属", "为什么重要"],
        ExportLang::En => ["#", "Object", "Layer", "Why it matters"],
    }));
    let mut ordered: Vec<&GapEntry> = input
        .gaps
        .actionable
        .iter()
        .filter(|entry| entry.kind == GAP_MISSING_TABLE_COMMENT && entry.priority == PRIORITY_P1)
        .collect();
    ordered.sort_by(|left, right| left.subject.cmp(&right.subject));
    for (index, entry) in ordered.iter().enumerate() {
        let layer = input
            .catalog
            .tables
            .iter()
            .find(|table| table.name == entry.subject)
            .map(|table| layer_of(&table.name))
            .unwrap_or(UNCLASSIFIED);
        let why = match lang {
            ExportLang::Zh => {
                if layer == 6 {
                    "视图，下游报表直接引用，无注释会被误用"
                } else if layer == 2 {
                    "DWD 明细层，被上层汇总与指标引用"
                } else {
                    "贴源/主题表，取数与核对常用"
                }
            }
            ExportLang::En => {
                if layer == 6 {
                    "view referenced directly by downstream reports; without a comment it is misused"
                } else if layer == 2 {
                    "DWD detail layer, referenced by upper summaries and metrics"
                } else {
                    "source/subject table, used for extraction and reconciliation"
                }
            }
        };
        out.push_str(&row(&[
            (index + 1).to_string(),
            escape_cell(&entry.subject),
            escape_cell(layer_name(layer, lang)),
            why.to_string(),
        ]));
    }
    out.push('\n');

    out.push_str(&match lang {
        ExportLang::Zh => format!("## P1 字段缺注释（{} 张表）\n\n", p1_rows.len()),
        ExportLang::En => format!(
            "## P1 missing field comments ({} tables)\n\n",
            p1_rows.len()
        ),
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "**全部 {p1_total} 个 P1 字段缺口只分布在 {} 张表上**，补完这 {} 张，P1 字段缺口清零。前 {} 张占 {}。\n\n",
            p1_rows.len(),
            p1_rows.len(),
            TOP_SHARE_LIMIT.min(p1_rows.len()),
            percent(top_share, p1_total)
        ),
        ExportLang::En => format!(
            "**All {p1_total} P1 field gaps sit on only {} tables**; annotating those {} clears the P1 field gap. The first {} hold {}.\n\n",
            p1_rows.len(),
            p1_rows.len(),
            TOP_SHARE_LIMIT.min(p1_rows.len()),
            percent(top_share, p1_total)
        ),
    });
    out.push_str(&table_header(&match lang {
        ExportLang::Zh => ["#", "表", "字段数", "缺注释字段", "占 P1 合计"],
        ExportLang::En => [
            "#",
            "Table",
            "Fields",
            "Fields missing comments",
            "Share of P1",
        ],
    }));
    for (index, (table, missing)) in p1_rows.iter().enumerate() {
        let fields = input
            .catalog
            .tables
            .iter()
            .find(|item| &item.name == table)
            .map(|item| item.columns.len())
            .unwrap_or(0);
        out.push_str(&row(&[
            (index + 1).to_string(),
            escape_cell(table),
            fields.to_string(),
            missing.to_string(),
            percent(*missing, p1_total),
        ]));
    }
    out.push('\n');

    out.push_str(match lang {
        ExportLang::Zh => "## P2 批量补注释（临时表）\n\n",
        ExportLang::En => "## P2 bulk annotation (temporary tables)\n\n",
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "P2 共 {p2} 条，主体是 {p2_table_comments} 张 `tmp_` 日期表缺表注释和 {p2_field_comments} 个字段注释。临时表是「用完即弃」的加工中间产物，**不建议逐字段补注释**，正确做法是标注归属人与保留期限、确认可清理批次（见 `{}` 第三节）。\n\n",
            layout(lang).comment_hotspots
        ),
        ExportLang::En => format!(
            "P2 holds {p2} items, dominated by {p2_table_comments} `tmp_` date tables without a table comment and {p2_field_comments} field comments. Temporary tables are disposable intermediates, so **do not annotate them field by field**; tag owner and retention and confirm which batches can be dropped instead (see section three of `{}`).\n\n",
            layout(lang).comment_hotspots
        ),
    });

    out.push_str(&match lang {
        ExportLang::Zh => format!("## 待复核：同名字段语义（{} 条）\n\n", summary.review_total),
        ExportLang::En => format!(
            "## Awaiting review: same-name semantics ({})\n\n",
            summary.review_total
        ),
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "同一个字段名在不同表里含义不同（例：`status`、`shop_code` 在多张表里有多种注释），这是最需要业务参与的一类。全库 {} 条，产品清单最多列 {} 条（`{}`）：其中「同名字段语义冲突」{semantic_conflicts} 条、「跨表同名字段」{cross_table} 条。建议先按「出现表数最多」的前 {REVIEW_FOCUS_LIMIT} 个字段名集中确认（{top_fields} 等），一次确认能消掉大量重复条目。\n\n",
            summary.review_total,
            summary.review_listed,
            layout(lang).review_csv,
        ),
        ExportLang::En => format!(
            "The same field name carries different meanings in different tables (for example `status` and `shop_code` are commented in many ways), which is the category that needs the business side most. {} items library-wide; the product lists at most {} of them (`{}`): {semantic_conflicts} same-name semantic conflicts and {cross_table} cross-table field names. Confirm the {REVIEW_FOCUS_LIMIT} most widespread field names in one session ({top_fields}) and a large share of the duplicates disappears at once.\n\n",
            summary.review_total,
            summary.review_listed,
            layout(lang).review_csv,
        ),
    });

    out.push_str(match lang {
        ExportLang::Zh => "## 验收标准\n\n",
        ExportLang::En => "## Acceptance criteria\n\n",
    });
    out.push_str(&table_header(&match lang {
        ExportLang::Zh => ["目标", "怎么算达成"],
        ExportLang::En => ["Goal", "Done when"],
    }));
    let acceptance: Vec<(String, String)> = match lang {
        ExportLang::Zh => vec![
            (
                "P1 清零".to_string(),
                format!(
                    "{p1_table_comments} 张表补上表注释 + 该 {} 张表 {p1_total} 个字段补上注释后，P1 = 0",
                    p1_rows.len()
                ),
            ),
            (
                "覆盖率".to_string(),
                format!(
                    "字段注释覆盖率从 {coverage} 提升到 ≥{}",
                    percent(counts.commented_fields + p1_total, counts.fields)
                ),
            ),
            (
                "可复核".to_string(),
                format!(
                    "每轮重新生成后，`{}` 行数下降，且同一对象不重复出现",
                    layout(lang).gap_ledger_csv
                ),
            ),
            (
                "口径可追溯".to_string(),
                format!(
                    "`{}` 新增确认后，`{}` 后四列与 `knowledge/` 同步更新",
                    layout(lang).confirmed_contract,
                    layout(lang).field_dictionary_csv
                ),
            ),
        ],
        ExportLang::En => vec![
            (
                "P1 closed".to_string(),
                format!(
                    "after {p1_table_comments} table comments and the {p1_total} fields of {} tables are annotated, P1 = 0",
                    p1_rows.len()
                ),
            ),
            (
                "Coverage".to_string(),
                format!(
                    "field comment coverage rises from {coverage} to ≥{}",
                    percent(counts.commented_fields + p1_total, counts.fields)
                ),
            ),
            (
                "Auditable".to_string(),
                format!(
                    "after each regeneration the row count of `{}` drops and no object appears twice",
                    layout(lang).gap_ledger_csv
                ),
            ),
            (
                "Traceable semantics".to_string(),
                format!(
                    "after a confirmation in `{}`, the last four columns of `{}` and `knowledge/` are updated together",
                    layout(lang).confirmed_contract,
                    layout(lang).field_dictionary_csv
                ),
            ),
        ],
    };
    for (goal, how) in acceptance {
        out.push_str(&row(&[escape_cell(&goal), escape_cell(&how)]));
    }
    out.push('\n');
    out
}

fn render_gap_ledger_csv(input: &ReportInput) -> String {
    let lang = input.lang;
    let header = match lang {
        ExportLang::Zh => [
            "编号",
            "问题类别",
            "优先级",
            "严重度",
            "可执行性",
            "对象",
            "问题明细",
            "建议动作",
            "涉及数量",
        ],
        ExportLang::En => [
            "Id",
            "Category",
            "Priority",
            "Severity",
            "Actionability",
            "Object",
            "Detail",
            "Suggested action",
            "Count",
        ],
    };
    let mut rows: Vec<Vec<String>> = Vec::new();
    for entry in sorted_actionable(input.gaps) {
        rows.push(vec![
            entry.id.clone(),
            gap_kind_label(&entry.kind, lang).to_string(),
            entry.priority.clone(),
            severity_label(&entry.severity, lang).to_string(),
            entry.actionability.clone(),
            entry.subject.clone(),
            entry.detail.clone(),
            entry.action.clone(),
            entry.count.to_string(),
        ]);
    }
    dbcanon_export::csv::render_csv(&header, &flatten_rows(rows))
}

fn render_comment_hotspots(input: &ReportInput) -> String {
    let lang = input.lang;
    let counts = input.counts;
    let (tables, _) = split_tables(input.catalog);
    let missing_table_comment: Vec<&TableMeta> = input
        .catalog
        .tables
        .iter()
        .filter(|table| !has_comment(table.comment.as_deref()))
        .collect();
    let mut buckets: Vec<(usize, Vec<String>)> = vec![(0, Vec::new()); LAYERS.len()];
    for table in &missing_table_comment {
        let index = layer_of(&table.name);
        buckets[index].0 += 1;
        buckets[index].1.push(table.name.clone());
    }
    let (p1_rows, p1_total) = p1_field_groups(input.gaps);
    let p1_table_comments = kind_priority_count(input.gaps, GAP_MISSING_TABLE_COMMENT, PRIORITY_P1);
    let tmp_tables = tables
        .iter()
        .filter(|table| layer_of(&table.name) == 5)
        .count();
    let tmp_stat = layer_stat(
        &tables
            .iter()
            .copied()
            .filter(|table| layer_of(&table.name) == 5)
            .collect::<Vec<&TableMeta>>(),
    );
    let tests: Vec<&str> = tables
        .iter()
        .filter(|table| looks_like_test(&table.name))
        .map(|table| table.name.as_str())
        .collect();
    let top_fields: usize = p1_rows
        .iter()
        .take(TOP_SHARE_LIMIT)
        .map(|item| item.1)
        .sum();
    let rest_fields = p1_total.saturating_sub(top_fields);

    let toc = match lang {
        ExportLang::Zh => vec![
            format!("一、缺表注释的 {} 张表", counts.missing_table_comments),
            format!(
                "二、缺字段注释最集中的 {} 张表",
                HOTSPOT_LIMIT.min(p1_rows.len())
            ),
            "三、临时表：不要补，先决定去留".to_string(),
            "四、建议的执行顺序".to_string(),
        ],
        ExportLang::En => vec![
            format!(
                "1. The {} tables without a table comment",
                counts.missing_table_comments
            ),
            format!(
                "2. The {} tables with the most missing field comments",
                HOTSPOT_LIMIT.min(p1_rows.len())
            ),
            "3. Temporary tables: do not annotate, decide first".to_string(),
            "4. Suggested execution order".to_string(),
        ],
    };
    let mut out = String::new();
    out.push_str(&doc_header(
        input,
        "04-3",
        pick(lang, "补注释热点", "Comment hotspots"),
        Some(pick(lang, "按投入产出排序", "ranked by return on effort")),
    ));
    out.push_str(&toc_block(lang, &toc));
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "## 一、缺表注释的 {} 张表\n\n",
            counts.missing_table_comments
        ),
        ExportLang::En => format!(
            "## 1. The {} tables without a table comment\n\n",
            counts.missing_table_comments
        ),
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "表注释决定「报表选表时看不看得懂」，优先级高于字段注释。这 {} 张按层级分布：\n\n",
            counts.missing_table_comments
        ),
        ExportLang::En => format!(
            "A table comment decides whether the next reader understands a table, so it ranks above field comments. The {} tables distribute by layer as follows:\n\n",
            counts.missing_table_comments
        ),
    });
    for (index, (count, names)) in buckets.iter().enumerate() {
        if *count == 0 {
            continue;
        }
        let listed = if names.len() > LAYER_LIST_PREVIEW {
            format!(
                "{} {}",
                names
                    .iter()
                    .take(LAYER_LIST_PREVIEW / 2)
                    .cloned()
                    .collect::<Vec<String>>()
                    .join(pick(lang, "、", ", ")),
                match lang {
                    ExportLang::Zh =>
                        format!("等 {count} 张（全量见 {}）", layout(lang).gap_ledger_csv),
                    ExportLang::En => format!(
                        "and others, {count} in total (see {})",
                        layout(lang).gap_ledger_csv
                    ),
                }
            )
        } else {
            names.join(pick(lang, "、", ", "))
        };
        out.push_str(&match lang {
            ExportLang::Zh => format!(
                "- **{}（{count} 张）**：{listed}\n",
                layer_name(index, lang)
            ),
            ExportLang::En => format!("- **{} ({count})**: {listed}\n", layer_name(index, lang)),
        });
    }
    out.push('\n');
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "> 其中 {} 张是 `tmp_` 临时表，**真正需要补注释的业务表只有 {p1_table_comments} 张**（见 `{}` 的 P1 段）。\n\n",
            buckets[5].0,
            layout(lang).issue_list
        ),
        ExportLang::En => format!(
            "> {} of them are `tmp_` temporary tables, so **only {p1_table_comments} business tables really need a comment** (see the P1 section of `{}`).\n\n",
            buckets[5].0,
            layout(lang).issue_list
        ),
    });

    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "## 二、缺字段注释最集中的 {} 张表\n\n",
            HOTSPOT_LIMIT.min(p1_rows.len())
        ),
        ExportLang::En => format!(
            "## 2. The {} tables with the most missing field comments\n\n",
            HOTSPOT_LIMIT.min(p1_rows.len())
        ),
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "按「缺注释字段数」排序。**补完这些表 = 清零全部 P1 字段缺口（{p1_total} 个）**；前 {} 张就占 {}。\n\n",
            TOP_SHARE_LIMIT.min(p1_rows.len()),
            percent(top_fields, p1_total)
        ),
        ExportLang::En => format!(
            "Ordered by number of uncommented fields. **Annotating them clears every P1 field gap ({p1_total})**; the first {} alone hold {}.\n\n",
            TOP_SHARE_LIMIT.min(p1_rows.len()),
            percent(top_fields, p1_total)
        ),
    });
    out.push_str(&table_header(&match lang {
        ExportLang::Zh => ["#", "表", "字段数", "缺注释", "覆盖率", "累计占 P1"],
        ExportLang::En => [
            "#",
            "Table",
            "Fields",
            "Missing comments",
            "Coverage",
            "Cumulative share of P1",
        ],
    }));
    let mut running = 0usize;
    for (index, (table, missing)) in p1_rows.iter().take(HOTSPOT_LIMIT).enumerate() {
        running += missing;
        let fields = input
            .catalog
            .tables
            .iter()
            .find(|item| &item.name == table)
            .map(|item| item.columns.len())
            .unwrap_or(0);
        out.push_str(&row(&[
            (index + 1).to_string(),
            escape_cell(table),
            fields.to_string(),
            missing.to_string(),
            percent(fields.saturating_sub(*missing), fields),
            percent(running, p1_total),
        ]));
    }
    out.push('\n');

    out.push_str(match lang {
        ExportLang::Zh => "## 三、临时表：不要补，先决定去留\n\n",
        ExportLang::En => "## 3. Temporary tables: do not annotate, decide first\n\n",
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "`tmp_` 开头的 {tmp_tables} 张表共 {} 个字段，其中 {} 个无注释（覆盖率 {}）。这类表按日期批次生成，**逐字段补注释是浪费**。正确做法二选一：\n\n1. **仍在用**：只补一行表注释，写清「归属人 / 来源 / 保留到哪天」，字段注释不补。\n2. **已过期**：确认后清理。\n",
            tmp_stat.fields,
            tmp_stat.missing_fields,
            percent(tmp_stat.fields - tmp_stat.missing_fields, tmp_stat.fields)
        ),
        ExportLang::En => format!(
            "The {tmp_tables} `tmp_` tables hold {} fields, {} of them uncommented (coverage {}). They are generated per date batch, so **annotating them field by field is a waste**. Pick one of two options:\n\n1. **Still in use**: add a single table comment naming owner, source and retention date; leave fields alone.\n2. **Expired**: confirm and drop them.\n",
            tmp_stat.fields,
            tmp_stat.missing_fields,
            percent(tmp_stat.fields - tmp_stat.missing_fields, tmp_stat.fields)
        ),
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "\n另有 {} 张测试表：{}。测试表原则上不进资产报告，建议清理或迁出生产库。\n\n",
            tests.len(),
            tests
                .iter()
                .map(|name| format!("`{name}`"))
                .collect::<Vec<String>>()
                .join("、")
        ),
        ExportLang::En => format!(
            "\nA further {} tables look like tests: {}. Test tables do not belong in an asset report; drop them or move them out of production.\n\n",
            tests.len(),
            tests
                .iter()
                .map(|name| format!("`{name}`"))
                .collect::<Vec<String>>()
                .join(", ")
        ),
    });

    out.push_str(match lang {
        ExportLang::Zh => "## 四、建议的执行顺序\n\n",
        ExportLang::En => "## 4. Suggested execution order\n\n",
    });
    let steps: Vec<String> = match lang {
        ExportLang::Zh => vec![
            format!(
                "1. **第 1 天**：{p1_table_comments} 张业务表补表注释；确定重复视图/重复版本的唯一版本，其余下线。"
            ),
            format!(
                "2. **第 2–3 天**：前 {} 张热点表（{top_fields} 个字段，占 P1 的 {}）。",
                TOP_SHARE_LIMIT.min(p1_rows.len()),
                percent(top_fields, p1_total)
            ),
            format!(
                "3. **第 4–5 天**：剩余 {} 张表的 {rest_fields} 个字段。",
                p1_rows.len().saturating_sub(TOP_SHARE_LIMIT)
            ),
            format!(
                "4. **并线**：按出现表数最多的 {REVIEW_FOCUS_LIMIT} 个字段名，集中确认同名异义（`{}`）。",
                layout(lang).review_csv
            ),
            format!(
                "5. **收尾**：重新生成报告，核对覆盖率 ≥{}、P1 = 0。",
                percent(counts.commented_fields + p1_total, counts.fields)
            ),
        ],
        ExportLang::En => vec![
            format!(
                "1. **Day 1**: annotate {p1_table_comments} business tables; agree on the single version among duplicate views and retire the rest."
            ),
            format!(
                "2. **Day 2-3**: the top {} hotspot tables ({top_fields} fields, {} of P1).",
                TOP_SHARE_LIMIT.min(p1_rows.len()),
                percent(top_fields, p1_total)
            ),
            format!(
                "3. **Day 4-5**: the remaining {} tables, {rest_fields} fields.",
                p1_rows.len().saturating_sub(TOP_SHARE_LIMIT)
            ),
            format!(
                "4. **In parallel**: confirm same-name semantics for the {REVIEW_FOCUS_LIMIT} most widespread field names (`{}`).",
                layout(lang).review_csv
            ),
            format!(
                "5. **Wrap up**: regenerate the report and check coverage ≥{} and P1 = 0.",
                percent(counts.commented_fields + p1_total, counts.fields)
            ),
        ],
    };
    for step in steps {
        out.push_str(&step);
        out.push('\n');
    }
    out.push('\n');
    out
}

fn render_review_csv(input: &ReportInput) -> String {
    let lang = input.lang;
    let header = match lang {
        ExportLang::Zh => ["编号", "类别", "优先级", "对象", "问题明细", "建议动作"],
        ExportLang::En => [
            "Id",
            "Category",
            "Priority",
            "Object",
            "Detail",
            "Suggested action",
        ],
    };
    let mut rows: Vec<Vec<String>> = Vec::new();
    for entry in &input.gaps.review {
        rows.push(vec![
            entry.id.clone(),
            gap_kind_label(&entry.kind, lang).to_string(),
            entry.priority.clone(),
            entry.subject.clone(),
            entry.detail.clone(),
            entry.action.clone(),
        ]);
    }
    dbcanon_export::csv::render_csv(&header, &flatten_rows(rows))
}

fn render_sql_draft_guide(input: &ReportInput) -> String {
    let lang = input.lang;
    let files = layout(lang);
    let mut out = String::new();
    out.push_str(&doc_header(
        input,
        "05-2",
        pick(lang, "SQL 草稿说明", "SQL draft guide"),
        None,
    ));
    out.push_str(match lang {
        ExportLang::Zh => "## 这是什么\n\n",
        ExportLang::En => "## What this is\n\n",
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "口径确认之后，常常需要一段 SQL 去验证「按这个口径算出来对不对」。生成的 SQL 草稿放在 `{}`，跟 `{}` 一起交付给开发。\n\n",
            files.sql_draft_dir, files.confirmed_contract
        ),
        ExportLang::En => format!(
            "Once semantics are confirmed, a SQL snippet is often needed to check whether the numbers come out right. Generated drafts land in `{}` and ship with `{}`.\n\n",
            files.sql_draft_dir, files.confirmed_contract
        ),
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!("## 当前状态：{} 份草稿\n\n", input.sql_documents),
        ExportLang::En => format!("## Current state: {} drafts\n\n", input.sql_documents),
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "本版随快照带入了 {} 份 SQL 草稿、{} 条读取失败记录。草稿不会被执行，只作为「这个口径当时是怎么验的」的证据保存。\n\n",
            input.sql_documents, input.sql_failures
        ),
        ExportLang::En => format!(
            "This release carries {} SQL drafts and {} read failures. Drafts are never executed; they are kept as evidence of how a definition was verified.\n\n",
            input.sql_documents, input.sql_failures
        ),
    });
    out.push_str(match lang {
        ExportLang::Zh => "## 约定\n\n",
        ExportLang::En => "## Conventions\n\n",
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "- **命名**：`<表名>-<用途>.sql`，例：`DWD_MEMBER_NEWREORT-会员编码校验.sql`。\n- **内容**：一段可直接在目标库执行的只读查询，用注释标出它验证的是哪个口径。\n- **不放凭据**：SQL 里不写连接串、账号、密码。\n- **与口径对齐**：每份草稿对应 `{}` 里的一个或多个字段，便于回查。\n",
            files.confirmed_contract
        ),
        ExportLang::En => format!(
            "- **Naming**: `<table>-<purpose>.sql`, for example `DWD_MEMBER_NEWREORT-member-code-check.sql`.\n- **Content**: a read-only query that runs on the target database, with a comment naming the definition it verifies.\n- **No credentials**: never put a connection string, account or password in the SQL.\n- **Tied to semantics**: every draft maps to one or more fields in `{}` so it can be traced back.\n",
            files.confirmed_contract
        ),
    });
    out.push('\n');
    out
}

fn render_change_diff(lang: ExportLang, set: &ChangeSet) -> String {
    let mut out = String::new();
    out.push_str(&table_header(&match lang {
        ExportLang::Zh => ["项目", "数量", "明细"],
        ExportLang::En => ["Item", "Count", "Detail"],
    }));
    let rows: Vec<(String, usize, String)> = match lang {
        ExportLang::Zh => vec![
            (
                "新增表".to_string(),
                set.tables_added.len(),
                set.tables_added.join("、"),
            ),
            (
                "删除表".to_string(),
                set.tables_removed.len(),
                set.tables_removed.join("、"),
            ),
            (
                "新增字段".to_string(),
                set.columns_added.len(),
                set.columns_added
                    .iter()
                    .map(|change| format!("{}.{}", change.table, change.column))
                    .collect::<Vec<String>>()
                    .join("、"),
            ),
            (
                "删除字段".to_string(),
                set.columns_removed.len(),
                set.columns_removed
                    .iter()
                    .map(|change| format!("{}.{}", change.table, change.column))
                    .collect::<Vec<String>>()
                    .join("、"),
            ),
            (
                "类型变化".to_string(),
                set.type_changes.len(),
                set.type_changes
                    .iter()
                    .map(|change| {
                        format!(
                            "{}.{}（{} → {}）",
                            change.table,
                            change.column,
                            change.before.clone().unwrap_or_else(|| "—".to_string()),
                            change.after.clone().unwrap_or_else(|| "—".to_string())
                        )
                    })
                    .collect::<Vec<String>>()
                    .join("、"),
            ),
            (
                "注释变化".to_string(),
                set.comment_changes.len(),
                set.comment_changes
                    .iter()
                    .map(|change| format!("{}.{}", change.table, change.column))
                    .collect::<Vec<String>>()
                    .join("、"),
            ),
            (
                "主键变化".to_string(),
                set.primary_key_changes.len(),
                set.primary_key_changes
                    .iter()
                    .map(|change| change.table.clone())
                    .collect::<Vec<String>>()
                    .join("、"),
            ),
            (
                "唯一键变化".to_string(),
                set.unique_key_changes.len(),
                set.unique_key_changes
                    .iter()
                    .map(|change| change.table.clone())
                    .collect::<Vec<String>>()
                    .join("、"),
            ),
            (
                "新增口径".to_string(),
                set.concepts_added.len(),
                set.concepts_added.join("、"),
            ),
            (
                "移除口径".to_string(),
                set.concepts_removed.len(),
                set.concepts_removed.join("、"),
            ),
            (
                "移除指标".to_string(),
                set.metrics_removed.len(),
                set.metrics_removed.join("、"),
            ),
        ],
        ExportLang::En => vec![
            (
                "Tables added".to_string(),
                set.tables_added.len(),
                set.tables_added.join(", "),
            ),
            (
                "Tables removed".to_string(),
                set.tables_removed.len(),
                set.tables_removed.join(", "),
            ),
            (
                "Fields added".to_string(),
                set.columns_added.len(),
                set.columns_added
                    .iter()
                    .map(|change| format!("{}.{}", change.table, change.column))
                    .collect::<Vec<String>>()
                    .join(", "),
            ),
            (
                "Fields removed".to_string(),
                set.columns_removed.len(),
                set.columns_removed
                    .iter()
                    .map(|change| format!("{}.{}", change.table, change.column))
                    .collect::<Vec<String>>()
                    .join(", "),
            ),
            (
                "Type changes".to_string(),
                set.type_changes.len(),
                set.type_changes
                    .iter()
                    .map(|change| {
                        format!(
                            "{}.{} ({} → {})",
                            change.table,
                            change.column,
                            change.before.clone().unwrap_or_else(|| "—".to_string()),
                            change.after.clone().unwrap_or_else(|| "—".to_string())
                        )
                    })
                    .collect::<Vec<String>>()
                    .join(", "),
            ),
            (
                "Comment changes".to_string(),
                set.comment_changes.len(),
                set.comment_changes
                    .iter()
                    .map(|change| format!("{}.{}", change.table, change.column))
                    .collect::<Vec<String>>()
                    .join(", "),
            ),
            (
                "Primary key changes".to_string(),
                set.primary_key_changes.len(),
                set.primary_key_changes
                    .iter()
                    .map(|change| change.table.clone())
                    .collect::<Vec<String>>()
                    .join(", "),
            ),
            (
                "Unique key changes".to_string(),
                set.unique_key_changes.len(),
                set.unique_key_changes
                    .iter()
                    .map(|change| change.table.clone())
                    .collect::<Vec<String>>()
                    .join(", "),
            ),
            (
                "Concepts added".to_string(),
                set.concepts_added.len(),
                set.concepts_added.join(", "),
            ),
            (
                "Concepts removed".to_string(),
                set.concepts_removed.len(),
                set.concepts_removed.join(", "),
            ),
            (
                "Metrics removed".to_string(),
                set.metrics_removed.len(),
                set.metrics_removed.join(", "),
            ),
        ],
    };
    for (item, count, detail) in rows {
        out.push_str(&row(&[
            escape_cell(&item),
            count.to_string(),
            escape_cell(&detail),
        ]));
    }
    out
}

fn render_change_log(input: &ReportInput) -> String {
    let lang = input.lang;
    let files = layout(lang);
    let toc = match lang {
        ExportLang::Zh => vec![
            "一、版本历史".to_string(),
            "二、与上一版的差异".to_string(),
            "三、生成参数与可复现".to_string(),
            "四、已知偏差与说明".to_string(),
        ],
        ExportLang::En => vec![
            "1. Version history".to_string(),
            "2. Differences from the previous release".to_string(),
            "3. Generation parameters and reproducibility".to_string(),
            "4. Known deviations and notes".to_string(),
        ],
    };
    let mut out = String::new();
    out.push_str(&doc_header(
        input,
        "06",
        pick(lang, "变更记录", "Change log"),
        None,
    ));
    out.push_str(&toc_block(lang, &toc));
    out.push_str(match lang {
        ExportLang::Zh => "## 一、版本历史\n\n",
        ExportLang::En => "## 1. Version history\n\n",
    });
    out.push_str(&table_header(&match lang {
        ExportLang::Zh => ["版本", "采集时间", "生成时间", "说明"],
        ExportLang::En => ["Version", "Scanned at", "Generated at", "Notes"],
    }));
    out.push_str(&row(&[
        REPORT_VERSION.to_string(),
        escape_cell(input.generated_at),
        escape_cell(input.generated_at),
        match lang {
            ExportLang::Zh => format!(
                "规范版交付目录：编号文档 + 分层清单 + 逐条待办；数字全部由本次生成算出（对象 {} / 字段 {}）",
                input.counts.objects, input.counts.fields
            ),
            ExportLang::En => format!(
                "Numbered delivery layout: numbered documents, layered inventory, itemised backlog; every number is computed by this run ({} objects / {} fields)",
                input.counts.objects, input.counts.fields
            ),
        },
    ]));
    out.push('\n');

    out.push_str(match lang {
        ExportLang::Zh => "## 二、与上一版的差异\n\n",
        ExportLang::En => "## 2. Differences from the previous release\n\n",
    });
    match input.changeset {
        Some(set) => {
            out.push_str(&match lang {
                ExportLang::Zh => format!(
                    "基线 `{}`，本次 `{}`，共 {} 处差异。\n\n",
                    escape_cell(&set.from_label),
                    escape_cell(&set.to_label),
                    set.summary.total
                ),
                ExportLang::En => format!(
                    "Baseline `{}`, current `{}`, {} differences in total.\n\n",
                    escape_cell(&set.from_label),
                    escape_cell(&set.to_label),
                    set.summary.total
                ),
            });
            out.push_str(&render_change_diff(lang, set));
            out.push('\n');
        }
        None => {
            out.push_str(match lang {
                ExportLang::Zh => "本版为首版，暂无上一版可比。下一版发布时按本表填写，供复核「哪些对象/口径动了」：\n\n",
                ExportLang::En => "This is the first release, so there is nothing to compare against yet. The next release fills this table in so a reviewer can see which objects or semantics moved:\n\n",
            });
            out.push_str(&table_header(&match lang {
                ExportLang::Zh => ["项目", "数量", "明细"],
                ExportLang::En => ["Item", "Count", "Detail"],
            }));
            let rows: Vec<(String, String)> = match lang {
                ExportLang::Zh => vec![
                    ("新增对象".to_string(), "表/视图名".to_string()),
                    (
                        "删除对象".to_string(),
                        "表/视图名（附删除原因、下钻确认）".to_string(),
                    ),
                    ("字段增减".to_string(), "表名.字段名（+/-）".to_string()),
                    (
                        "注释覆盖变化".to_string(),
                        format!(
                            "{} → __%",
                            percent(input.counts.commented_fields, input.counts.fields)
                        ),
                    ),
                    (
                        "可执行缺口变化".to_string(),
                        format!(
                            "{} → __（按 P0/P1/P2 拆分）",
                            input.gaps.summary.actionable_total
                        ),
                    ),
                    (
                        "人工确认变化".to_string(),
                        "新增/修改/取消 各几条".to_string(),
                    ),
                ],
                ExportLang::En => vec![
                    ("Objects added".to_string(), "table/view names".to_string()),
                    (
                        "Objects removed".to_string(),
                        "table/view names, with the reason and a drill-down check".to_string(),
                    ),
                    (
                        "Fields added or removed".to_string(),
                        "table.field (+/-)".to_string(),
                    ),
                    (
                        "Comment coverage".to_string(),
                        format!(
                            "{} → __%",
                            percent(input.counts.commented_fields, input.counts.fields)
                        ),
                    ),
                    (
                        "Actionable gaps".to_string(),
                        format!(
                            "{} → __ (split by P0/P1/P2)",
                            input.gaps.summary.actionable_total
                        ),
                    ),
                    (
                        "Confirmations".to_string(),
                        "how many added / changed / withdrawn".to_string(),
                    ),
                ],
            };
            for (item, detail) in rows {
                out.push_str(&row(&[
                    escape_cell(&item),
                    empty_cell_marker(lang).to_string(),
                    escape_cell(&detail),
                ]));
            }
            out.push('\n');
        }
    }

    out.push_str(match lang {
        ExportLang::Zh => "## 三、生成参数与可复现\n\n",
        ExportLang::En => "## 3. Generation parameters and reproducibility\n\n",
    });
    out.push_str(&table_header(&match lang {
        ExportLang::Zh => ["项", "值"],
        ExportLang::En => ["Item", "Value"],
    }));
    let params: Vec<(String, String)> = match lang {
        ExportLang::Zh => vec![
            (
                "工具".to_string(),
                format!(
                    "dbcanon {}（schema {}）",
                    env!("CARGO_PKG_VERSION"),
                    ASSETS_SCHEMA_VERSION
                ),
            ),
            ("数据来源".to_string(), escape_cell(input.source_label)),
            ("来源方言".to_string(), input.dialect.as_str().to_string()),
            (
                "覆盖范围".to_string(),
                format!(
                    "{} 个对象（表 {}、视图 {}）、{} 个字段",
                    input.counts.objects,
                    input.counts.tables,
                    input.counts.views,
                    input.counts.fields
                ),
            ),
            (
                "注释覆盖".to_string(),
                format!(
                    "{}（{} / {}）",
                    percent(input.counts.commented_fields, input.counts.fields),
                    input.counts.commented_fields,
                    input.counts.fields
                ),
            ),
            (
                "可执行缺口".to_string(),
                format!(
                    "{}（P0 {} / P1 {} / P2 {}）",
                    input.gaps.summary.actionable_total,
                    priority_count(input.gaps, PRIORITY_P0),
                    priority_count(input.gaps, PRIORITY_P1),
                    priority_count(input.gaps, PRIORITY_P2)
                ),
            ),
            (
                "待复核候选".to_string(),
                format!(
                    "{}（清单列 {}）",
                    input.gaps.summary.review_total, input.gaps.summary.review_listed
                ),
            ),
            ("生成时间".to_string(), escape_cell(input.generated_at)),
        ],
        ExportLang::En => vec![
            (
                "Tool".to_string(),
                format!(
                    "dbcanon {} (schema {})",
                    env!("CARGO_PKG_VERSION"),
                    ASSETS_SCHEMA_VERSION
                ),
            ),
            ("Data source".to_string(), escape_cell(input.source_label)),
            (
                "Source dialect".to_string(),
                input.dialect.as_str().to_string(),
            ),
            (
                "Coverage".to_string(),
                format!(
                    "{} objects ({} tables, {} views), {} fields",
                    input.counts.objects,
                    input.counts.tables,
                    input.counts.views,
                    input.counts.fields
                ),
            ),
            (
                "Comment coverage".to_string(),
                format!(
                    "{} ({} / {})",
                    percent(input.counts.commented_fields, input.counts.fields),
                    input.counts.commented_fields,
                    input.counts.fields
                ),
            ),
            (
                "Actionable gaps".to_string(),
                format!(
                    "{} (P0 {} / P1 {} / P2 {})",
                    input.gaps.summary.actionable_total,
                    priority_count(input.gaps, PRIORITY_P0),
                    priority_count(input.gaps, PRIORITY_P1),
                    priority_count(input.gaps, PRIORITY_P2)
                ),
            ),
            (
                "Review candidates".to_string(),
                format!(
                    "{} ({} listed)",
                    input.gaps.summary.review_total, input.gaps.summary.review_listed
                ),
            ),
            ("Generated at".to_string(), escape_cell(input.generated_at)),
        ],
    };
    for (item, value) in params {
        out.push_str(&row(&[escape_cell(&item), value]));
    }
    out.push('\n');
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "复现方式：对同一份快照执行 `dbcanon assets generate --snapshot <file> --out <dir> --driver {} --lang zh`。所有计数由 `manifest.json` 校验，改动后以 manifest 为准。\n\n",
            input.dialect.as_str()
        ),
        ExportLang::En => format!(
            "To reproduce: run `dbcanon assets generate --snapshot <file> --out <dir> --driver {} --lang en` on the same snapshot. Every count is validated by `manifest.json`, which is the source of truth after changes.\n\n",
            input.dialect.as_str()
        ),
    });

    out.push_str(match lang {
        ExportLang::Zh => "## 四、已知偏差与说明\n\n",
        ExportLang::En => "## 4. Known deviations and notes\n\n",
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "- **人工确认 {} 个字段**：本版由注册表里的确认状态算出，`{}` 是唯一编辑入口。\n- **来源标签**：人读文档显示的是本次输入标识（`{}`），从快照生成时即快照文件名；机器侧 `manifest.json` 记录同一个值。\n- **知识库不动**：`knowledge/` 是给 AI 的冻结契约，本版未改其目录与内容，与 `01`–`06` 只差在排版和读者。\n- **CSV 编码**：全部 UTF-8 带 BOM、CRLF 行尾，Excel 直接打开不乱码。\n",
            confirmed_field_count(input.registry),
            files.confirmed_contract,
            escape_cell(input.source_label)
        ),
        ExportLang::En => format!(
            "- **{} confirmed fields**: computed from the registry's confirmation state; `{}` is the only editing entry.\n- **Source label**: human documents show the input identifier (`{}`), which is the snapshot file name when generating from a snapshot; `manifest.json` records the same value.\n- **Knowledge untouched**: `knowledge/` is the frozen contract for AI, so its layout and content are unchanged; it differs from `01`–`06` only in formatting and audience.\n- **CSV encoding**: all files are UTF-8 with BOM and CRLF line endings, so Excel opens them correctly.\n",
            confirmed_field_count(input.registry),
            files.confirmed_contract,
            escape_cell(input.source_label)
        ),
    });
    out.push('\n');
    out
}

pub fn render_asset_reports(input: &ReportInput) -> Vec<(String, String)> {
    let lang = input.lang;
    let files = layout(lang);
    let entries = [
        (files.readme, render_readme(input)),
        (files.overview, render_overview(input)),
        (files.table_list, render_table_list(input)),
        (files.view_list, render_view_list(input)),
        (
            files.field_dictionary_csv,
            render_field_dictionary_csv(input),
        ),
        (
            files.field_dictionary_guide,
            render_field_dictionary_guide(input),
        ),
        (files.same_name_csv, render_same_name_csv(input)),
        (files.issue_list, render_issue_list(input)),
        (files.gap_ledger_csv, render_gap_ledger_csv(input)),
        (files.comment_hotspots, render_comment_hotspots(input)),
        (files.review_csv, render_review_csv(input)),
        (files.sql_draft_guide, render_sql_draft_guide(input)),
        (files.change_log, render_change_log(input)),
    ];
    entries
        .into_iter()
        .map(|(relative, body)| (report_path(relative), body))
        .collect()
}

pub fn render_contract_file(rows: &[ConfirmedFieldRow], lang: ExportLang) -> (String, String) {
    (
        confirmed_contract_path_for(lang),
        dbcanon_export::confirmed::render_confirmed_contract(rows, lang),
    )
}

pub fn render_changeset_report(set: &ChangeSet, lang: ExportLang) -> String {
    let mut out = String::new();
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "# 06 · 变更记录\n\n> **文档**　06 变更记录　｜　**报告**　数据资产报告 {REPORT_VERSION}\n> **数据**　{} → {}\n> **密级**　内部 · 含客户数据库结构与字段口径，仅在项目内流转\n\n",
            escape_cell(&set.from_label),
            escape_cell(&set.to_label)
        ),
        ExportLang::En => format!(
            "# 06 · Change log\n\n> **Document**　06 Change log　｜　**Report**　Data asset report {REPORT_VERSION}\n> **Data**　{} → {}\n> **Classification**　Internal · contains customer schema and field semantics, keep it inside the project\n\n",
            escape_cell(&set.from_label),
            escape_cell(&set.to_label)
        ),
    });
    out.push_str(&toc_block(
        lang,
        &match lang {
            ExportLang::Zh => vec!["一、差异汇总".to_string(), "二、明细".to_string()],
            ExportLang::En => vec!["1. Summary".to_string(), "2. Details".to_string()],
        },
    ));
    out.push_str(match lang {
        ExportLang::Zh => "## 一、差异汇总\n\n",
        ExportLang::En => "## 1. Summary\n\n",
    });
    out.push_str(&match lang {
        ExportLang::Zh => format!(
            "基线 `{}`，本次 `{}`，共 {} 处差异。\n\n",
            escape_cell(&set.from_label),
            escape_cell(&set.to_label),
            set.summary.total
        ),
        ExportLang::En => format!(
            "Baseline `{}`, current `{}`, {} differences in total.\n\n",
            escape_cell(&set.from_label),
            escape_cell(&set.to_label),
            set.summary.total
        ),
    });
    out.push_str(&render_change_diff(lang, set));
    out.push('\n');
    out.push_str(match lang {
        ExportLang::Zh => "## 二、明细\n\n",
        ExportLang::En => "## 2. Details\n\n",
    });
    out.push_str(match lang {
        ExportLang::Zh => "按表与字段逐条列出的差异见下表；空的段落表示该类别本版无变化。\n\n",
        ExportLang::En => "The table above counts the differences per category; an empty detail column means nothing changed in that category.\n\n",
    });
    if !set.columns_removed.is_empty() {
        let removed = set
            .columns_removed
            .iter()
            .map(|change| format!("{}.{}", change.table, change.column))
            .collect::<Vec<String>>()
            .join(pick(lang, "、", ", "));
        out.push_str(&format!(
            "{}\n\n",
            match lang {
                ExportLang::Zh => format!("- 字段已不存在：{removed}"),
                ExportLang::En => format!("- fields gone: {removed}"),
            }
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::assets::{GapSummary, GAP_MISSING_COLUMN_COMMENT};
    use dbcanon_types::changeset::FieldChange;
    use dbcanon_types::{ColumnMeta, ColumnRef, Concept, Evidence, FieldMapping};

    fn column(
        name: &str,
        data_type: &str,
        comment: Option<&str>,
        pk: bool,
        unique: bool,
    ) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable: !pk,
            comment: comment.map(str::to_string),
            primary_key: pk,
            unique,
            comment_source: None,
        }
    }

    fn catalog() -> Catalog {
        Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "ods_orders".to_string(),
                    kind: "table".to_string(),
                    comment: Some("订单".to_string()),
                    columns: vec![
                        column("id", "BIGINT", Some("主键"), true, false),
                        column("amount", "DECIMAL", None, false, false),
                    ],
                },
                TableMeta {
                    name: "dwd_user".to_string(),
                    kind: "table".to_string(),
                    comment: Some("用户".to_string()),
                    columns: vec![column("uid", "BIGINT", Some("用户ID"), true, true)],
                },
                TableMeta {
                    name: "tmp_probe".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![column("amount", "DECIMAL", None, false, false)],
                },
                TableMeta {
                    name: "v_orders".to_string(),
                    kind: "view".to_string(),
                    comment: None,
                    columns: vec![column("amount", "DECIMAL", Some("金额"), false, false)],
                },
            ],
        }
    }

    fn registry() -> RegistryDocument {
        let mut registry = RegistryDocument::new();
        registry.concepts.push(Concept {
            id: "c_amount".to_string(),
            name: "订单金额".to_string(),
            kind: "concept".to_string(),
            entity: None,
            definition: Some("含税成交金额".to_string()),
            aliases: Vec::new(),
            status: AssetStatus::Confirmed,
            confidence: None,
        });
        registry.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "ods_orders".to_string(),
                column: "amount".to_string(),
            },
            concept_id: Some("c_amount".to_string()),
            status: AssetStatus::Confirmed,
            confidence: None,
            evidence: vec![Evidence {
                kind: "manual_confirmation".to_string(),
                summary: "人工确认".to_string(),
                source: Some("manual".to_string()),
                score: None,
                data_verified: false,
            }],
            draft: None,
            updated_at: None,
            updated_by: None,
        });
        registry
    }

    fn gaps() -> GapReport {
        GapReport {
            schema_version: "v0.01".to_string(),
            headline: 3,
            summary: GapSummary {
                missing_table_comments: 2,
                missing_column_comments: 2,
                actionable_total: 3,
                total: 3,
                ..GapSummary::default()
            },
            actionable: vec![
                GapEntry {
                    id: "gap_missing_table_comment_1".to_string(),
                    kind: GAP_MISSING_TABLE_COMMENT.to_string(),
                    group: "actionable".to_string(),
                    priority: PRIORITY_P1.to_string(),
                    action: "补表注释".to_string(),
                    severity: SEVERITY_HIGH.to_string(),
                    actionability: "immediate".to_string(),
                    subject: "dwd_user".to_string(),
                    detail: "对象缺少注释".to_string(),
                    count: 1,
                    temporary: false,
                    related: Vec::new(),
                },
                GapEntry {
                    id: "gap_missing_column_comment_1".to_string(),
                    kind: GAP_MISSING_COLUMN_COMMENT.to_string(),
                    group: "actionable".to_string(),
                    priority: PRIORITY_P1.to_string(),
                    action: "补字段注释".to_string(),
                    severity: SEVERITY_MEDIUM.to_string(),
                    actionability: "batch".to_string(),
                    subject: "ods_orders.amount".to_string(),
                    detail: "字段缺少注释".to_string(),
                    count: 1,
                    temporary: false,
                    related: Vec::new(),
                },
                GapEntry {
                    id: "gap_missing_table_comment_2".to_string(),
                    kind: GAP_MISSING_TABLE_COMMENT.to_string(),
                    group: "actionable".to_string(),
                    priority: PRIORITY_P2.to_string(),
                    action: "补表注释".to_string(),
                    severity: SEVERITY_LOW.to_string(),
                    actionability: "batch".to_string(),
                    subject: "tmp_probe".to_string(),
                    detail: "对象缺少注释".to_string(),
                    count: 1,
                    temporary: true,
                    related: Vec::new(),
                },
            ],
            review: Vec::new(),
        }
    }

    fn render(lang: ExportLang) -> Vec<(String, String)> {
        let catalog = catalog();
        let registry = registry();
        let gap_report = gaps();
        let semantics = crate::publish::build_semantics(&registry, &catalog);
        let counts = dbcanon_export::knowledge::knowledge_counts(&catalog);
        let snapshot = ScanSnapshot {
            catalog: catalog.clone(),
            routines: vec![dbcanon_types::Routine {
                name: "v_orders".to_string(),
                kind: "view".to_string(),
                sql: Some("CREATE VIEW v_orders AS SELECT amount FROM orders".to_string()),
                unavailable_reason: None,
            }],
            profiles: Vec::new(),
        };
        render_asset_reports(&ReportInput {
            snapshot: &snapshot,
            catalog: &catalog,
            gaps: &gap_report,
            registry: &registry,
            semantics: &semantics,
            counts: &counts,
            source_label: "test",
            generated_at: "2026-12-10T03:00:00Z",
            lang,
            dialect: SqlDialect::Generic,
            changeset: None,
            sql_documents: 0,
            sql_failures: 0,
        })
    }

    fn find<'a>(files: &'a [(String, String)], suffix: &str) -> &'a str {
        &files
            .iter()
            .find(|(path, _)| path.ends_with(suffix))
            .unwrap_or_else(|| panic!("missing {suffix}"))
            .1
    }

    #[test]
    fn report_set_matches_the_numbered_layout() {
        let files = render(ExportLang::Zh);
        assert_eq!(files.len(), 13);
        for relative in [
            "00-报告说明.md",
            "01-资产总览.md",
            "02-资产清单/02-1-表清单.md",
            "02-资产清单/02-2-视图清单.md",
            "03-字段字典/03-1-字段字典.csv",
            "03-字段字典/03-2-字段字典说明.md",
            "03-字段字典/03-3-同名字段索引.csv",
            "04-问题与风险/04-1-问题清单.md",
            "04-问题与风险/04-2-缺口台账.csv",
            "04-问题与风险/04-3-补注释热点.md",
            "04-问题与风险/04-4-复核候选.csv",
            "05-口径确认/05-2-SQL草稿说明.md",
            "06-变更记录.md",
        ] {
            let path = format!("{ASSET_REPORT_DIR}/{relative}");
            assert!(files.iter().any(|(p, _)| p == &path), "missing {path}");
        }
    }

    #[test]
    fn english_layout_uses_english_names_and_content() {
        let files = render(ExportLang::En);
        assert_eq!(files.len(), 13);
        for relative in [
            "00-readme.md",
            "01-overview.md",
            "02-inventory/02-1-tables.md",
            "02-inventory/02-2-views.md",
            "03-dictionary/03-1-field-dictionary.csv",
            "03-dictionary/03-2-dictionary-guide.md",
            "03-dictionary/03-3-same-name-index.csv",
            "04-issues/04-1-issue-list.md",
            "04-issues/04-2-gap-ledger.csv",
            "04-issues/04-3-comment-hotspots.md",
            "04-issues/04-4-review-candidates.csv",
            "05-confirmed/05-2-sql-draft-guide.md",
            "06-changes.md",
        ] {
            let path = format!("{ASSET_REPORT_DIR}/{relative}");
            assert!(files.iter().any(|(p, _)| p == &path), "missing {path}");
        }
        let overview = find(&files, "01-overview.md");
        assert!(overview.contains("One-sentence conclusion"));
        assert!(!overview.contains("一句话结论"));
        for (path, body) in &files {
            assert!(!body.trim().is_empty(), "empty document {path}");
        }
    }

    #[test]
    fn markdown_documents_carry_the_standard_header() {
        let files = render(ExportLang::Zh);
        for (path, body) in &files {
            if path.ends_with(".csv") || path.ends_with("00-报告说明.md") {
                continue;
            }
            assert!(body.contains("> **文档**"), "{path} misses the header");
            assert!(body.contains("> **数据**"), "{path} misses the data line");
            assert!(
                body.contains("> **密级**"),
                "{path} misses the classification line"
            );
        }
    }

    #[test]
    fn overview_numbers_come_from_the_input() {
        let files = render(ExportLang::Zh);
        let overview = find(&files, "01-资产总览.md");
        assert!(overview.contains("## 关键数字"));
        assert!(
            overview.contains("| 4 | 3 | 1 | 5 | **60.0%** | **3** | **1** |"),
            "{overview}"
        );
        assert!(overview.contains("## 分层体检"));
        assert!(overview.contains("## 本周四步"));
    }

    #[test]
    fn table_list_groups_by_prefix_with_subtotals() {
        let files = render(ExportLang::Zh);
        let tables = find(&files, "02-1-表清单.md");
        assert!(tables.contains("ODS 贴源层（1 张"));
        assert!(tables.contains("DWD 明细层（1 张"));
        assert!(tables.contains("临时表 tmp_（1 张"));
        assert!(tables.contains("合计（仅表，不含视图）"));
        assert!(tables.contains("## 读法与提醒"));
    }

    #[test]
    fn view_list_reports_parse_status() {
        let files = render(ExportLang::Zh);
        let views = find(&files, "02-2-视图清单.md");
        assert!(views.contains("v_orders"));
        assert!(views.contains("定义解析 1/1 通过"));
    }

    #[test]
    fn same_name_index_only_lists_repeated_field_names() {
        let files = render(ExportLang::Zh);
        let csv = find(&files, "03-3-同名字段索引.csv");
        assert!(csv.starts_with(dbcanon_export::csv::UTF8_BOM));
        assert!(csv.contains("\"amount\""));
        assert!(!csv.contains("\"uid\""));
    }

    #[test]
    fn gap_ledger_is_a_bom_csv_ordered_by_priority() {
        let files = render(ExportLang::Zh);
        let csv = find(&files, "04-2-缺口台账.csv");
        assert!(csv.starts_with(dbcanon_export::csv::UTF8_BOM));
        let first = csv
            .find("gap_missing_table_comment_1")
            .unwrap_or(usize::MAX);
        let last = csv
            .find("gap_missing_table_comment_2")
            .unwrap_or(usize::MAX);
        assert!(first < last);
        assert!(csv.contains("字段缺注释"));
    }

    #[test]
    fn layer_prefix_rules_follow_the_warehouse_tiers() {
        assert_eq!(layer_of("ods_orders"), 4);
        assert_eq!(layer_of("DWD_order_detail"), 2);
        assert_eq!(layer_of("dws_sales"), 3);
        assert_eq!(layer_of("ads_dashboard"), 0);
        assert_eq!(layer_of("dim_date"), 1);
        assert_eq!(layer_of("tmp_probe"), 5);
        assert_eq!(layer_of("v_orders"), 6);
        assert_eq!(layer_of("mystery"), UNCLASSIFIED);
    }

    #[test]
    fn confirmed_meaning_reaches_the_field_dictionary_csv() {
        let files = render(ExportLang::Zh);
        let csv = find(&files, "03-1-字段字典.csv");
        assert!(csv.contains("订单金额"));
        assert!(csv.contains("含税成交金额"));
        assert!(csv.contains("ods_orders"));
        assert!(csv.contains("人工"));
    }

    #[test]
    fn contract_file_round_trips_confirmed_rows() {
        let registry = registry();
        let rows = crate::confirmed::contract_rows_from_registry(&registry);
        let (path, body) = render_contract_file(&rows, ExportLang::Zh);
        assert_eq!(
            path,
            format!("{ASSET_REPORT_DIR}/05-口径确认/05-1-已确认口径.md")
        );
        assert!(body.contains("ods_orders.amount"));
        assert!(body.contains("订单金额"));
        let parsed = dbcanon_export::confirmed::parse_confirmed_contract(&body).unwrap();
        assert_eq!(parsed.len(), 1);
        let (english_path, _) = render_contract_file(&rows, ExportLang::En);
        assert_eq!(
            english_path,
            format!("{ASSET_REPORT_DIR}/05-confirmed/05-1-confirmed-semantics.md")
        );
    }

    #[test]
    fn legacy_report_files_are_removed_and_others_are_kept() {
        let root = std::env::temp_dir().join(format!("dbcanon-legacy-{}", std::process::id()));
        let report = root.join(ASSET_REPORT_DIR);
        std::fs::create_dir_all(report.join("sql草稿")).unwrap();
        std::fs::write(report.join("00-一页纸.md"), "old").unwrap();
        std::fs::write(report.join("02-字段字典.csv"), "old").unwrap();
        std::fs::write(report.join("已确认口径.md"), "old").unwrap();
        std::fs::write(report.join("变更清单.md"), "old").unwrap();
        std::fs::write(report.join("01-资产总览.md"), "new").unwrap();
        std::fs::write(report.join("sql草稿").join("a.sql"), "select 1").unwrap();
        remove_legacy_report_files(&root);
        assert!(!report.join("00-一页纸.md").exists());
        assert!(!report.join("02-字段字典.csv").exists());
        assert!(!report.join("已确认口径.md").exists());
        assert!(!report.join("变更清单.md").exists());
        assert!(!report.join("sql草稿").exists());
        assert!(report.join("01-资产总览.md").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn contract_lookup_falls_back_to_the_legacy_location() {
        let root = std::env::temp_dir().join(format!("dbcanon-contract-{}", std::process::id()));
        let report = root.join(ASSET_REPORT_DIR);
        std::fs::create_dir_all(&report).unwrap();
        std::fs::write(report.join(LEGACY_CONFIRMED_CONTRACT_FILE), "old").unwrap();
        let found = locate_confirmed_contract(&root);
        assert_eq!(found, report.join(LEGACY_CONFIRMED_CONTRACT_FILE));
        std::fs::create_dir_all(report.join("05-口径确认")).unwrap();
        std::fs::write(report.join("05-口径确认").join("05-1-已确认口径.md"), "new").unwrap();
        let preferred = locate_confirmed_contract(&root);
        assert!(preferred.ends_with("05-口径确认/05-1-已确认口径.md"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn changeset_report_renders_the_diff() {
        let mut set = ChangeSet::empty("上次", "本次");
        set.tables_added.push("ods_new".to_string());
        set.type_changes.push(FieldChange {
            table: "ods_orders".to_string(),
            column: "amount".to_string(),
            before: Some("DECIMAL".to_string()),
            after: Some("NUMERIC".to_string()),
        });
        set.columns_removed.push(FieldChange {
            table: "ods_orders".to_string(),
            column: "old_col".to_string(),
            before: Some("INT".to_string()),
            after: None,
        });
        let report = render_changeset_report(&set, ExportLang::Zh);
        assert!(report.contains("# 06 · 变更记录"));
        assert!(report.contains("> **文档**"));
        assert!(report.contains("新增表"));
        assert!(report.contains("ods_new"));
        assert!(report.contains("DECIMAL → NUMERIC"));
        assert!(report.contains("old_col"));
        let english = render_changeset_report(&set, ExportLang::En);
        assert!(english.contains("# 06 · Change log"));
    }

    #[test]
    fn change_log_states_the_first_release_when_no_changeset_is_given() {
        let files = render(ExportLang::Zh);
        let log = find(&files, "06-变更记录.md");
        assert!(log.contains("本版为首版"));
        assert!(log.contains("三、生成参数与可复现"));
    }
}
