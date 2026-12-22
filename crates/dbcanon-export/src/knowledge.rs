use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_types::annotations::AnnotationSource;
use dbcanon_types::assets::{SameNameField, UnrepresentableItem};
use dbcanon_types::{Catalog, ColumnMeta, DbCanonError, ExportLang, TableMeta};

use crate::markdown::{
    decode_cell, encode_cell, escape_cell, is_separator_row, parse_field_line, render_field_line,
    render_row, render_separator, split_row,
};

pub const KNOWLEDGE_DIR: &str = "knowledge";
pub const README_FILE: &str = "README.md";
pub const NAVIGATION_FILE: &str = "NAVIGATION.md";
pub const DICTIONARY_FILE: &str = "dictionary.md";
pub const GAPS_FILE: &str = "gaps.md";
pub const TABLES_DIR: &str = "tables";
pub const COMMENT_INDEX_FILE: &str = "comment-index.md";

const MAX_DOCUMENT_STEM_BYTES: usize = 200;
const MAX_REPORTED_PROBLEMS: usize = 20;
const DICTIONARY_COMMENT_LIMIT: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KnowledgeCounts {
    pub objects: usize,
    pub tables: usize,
    pub views: usize,
    pub fields: usize,
    pub commented_fields: usize,
    pub missing_field_comments: usize,
    pub commented_tables: usize,
    pub missing_table_comments: usize,
    pub distinct_field_names: usize,
    pub cross_table_field_names: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnowledgeBundle {
    pub files: Vec<(String, String)>,
    pub unrepresentable: Vec<UnrepresentableItem>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedKnowledge {
    pub catalog: Catalog,
    pub counts: KnowledgeCounts,
    pub unrepresentable: Vec<UnrepresentableItem>,
    pub notes: Vec<String>,
    pub lang: ExportLang,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FieldSemantic {
    pub concept: Option<String>,
    pub concept_id: Option<String>,
    pub note: Option<String>,
}

pub type SemanticMap = BTreeMap<(String, String), FieldSemantic>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KnowledgeRenderOptions {
    pub lang: ExportLang,
    pub context_files: bool,
    pub source_inside_folder: bool,
}

pub fn annotation_source_label(source: AnnotationSource, lang: ExportLang) -> &'static str {
    match (lang, source) {
        (ExportLang::En, AnnotationSource::SourceDb) => "Source DB",
        (ExportLang::En, AnnotationSource::Human) => "Human",
        (ExportLang::En, AnnotationSource::Ai) => "AI Suggestion",
        (ExportLang::Zh, AnnotationSource::SourceDb) => "源库",
        (ExportLang::Zh, AnnotationSource::Human) => "人工",
        (ExportLang::Zh, AnnotationSource::Ai) => "AI建议",
    }
}

pub fn is_folder_relative_path(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return false;
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        return false;
    }
    !trimmed.split(['/', '\\']).any(|part| part == "..")
}

pub fn source_display(label: &str, lang: ExportLang, inside_folder: bool) -> String {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return match lang {
            ExportLang::En => "unknown source".to_string(),
            ExportLang::Zh => "未知来源".to_string(),
        };
    }
    if inside_folder && is_folder_relative_path(trimmed) {
        return trimmed.to_string();
    }
    const FILE_EXTENSIONS: [&str; 10] = [
        ".json", ".yaml", ".yml", ".db", ".sqlite", ".sqlite3", ".sql", ".csv", ".md", ".txt",
    ];
    let lowered = trimmed.to_ascii_lowercase();
    let names_file = FILE_EXTENSIONS
        .iter()
        .any(|extension| lowered.ends_with(extension));
    let looks_like_path =
        trimmed.contains('/') || trimmed.contains('\\') || !is_folder_relative_path(trimmed);
    if !looks_like_path && !names_file {
        return trimmed.to_string();
    }
    let file = trimmed
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    let (kind_en, kind_zh) = if file == "snapshot.json" {
        ("database snapshot", "数据库快照")
    } else if file.ends_with(".db") || file.ends_with(".sqlite") || file.ends_with(".sqlite3") {
        ("local database file", "本地数据库文件")
    } else if file.ends_with(".sql") {
        ("SQL file", "SQL 文件")
    } else {
        ("external file", "外部文件")
    };
    match lang {
        ExportLang::En => format!("{kind_en} (file not inside this folder)"),
        ExportLang::Zh => format!("{kind_zh}（文件不在本文件夹内）"),
    }
}

pub fn has_comment(comment: Option<&str>) -> bool {
    comment
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false)
}

pub fn column_comment_confirmed(column: &ColumnMeta) -> bool {
    if !has_comment(column.comment.as_deref()) {
        return false;
    }
    !matches!(
        column
            .comment_source
            .as_deref()
            .and_then(AnnotationSource::from_code),
        Some(AnnotationSource::Ai)
    )
}

pub fn knowledge_counts(catalog: &Catalog) -> KnowledgeCounts {
    let mut counts = KnowledgeCounts {
        objects: catalog.tables.len(),
        ..KnowledgeCounts::default()
    };
    for table in &catalog.tables {
        if table.kind.eq_ignore_ascii_case("table") {
            counts.tables += 1;
        }
        if table.kind.eq_ignore_ascii_case("view") {
            counts.views += 1;
        }
        if has_comment(table.comment.as_deref()) {
            counts.commented_tables += 1;
        } else {
            counts.missing_table_comments += 1;
        }
        for column in &table.columns {
            counts.fields += 1;
            if column_comment_confirmed(column) {
                counts.commented_fields += 1;
            } else {
                counts.missing_field_comments += 1;
            }
        }
    }
    let index = field_name_index(catalog);
    counts.distinct_field_names = index.len();
    counts.cross_table_field_names = index.values().filter(|tables| tables.len() > 1).count();
    counts
}

pub fn field_name_index(catalog: &Catalog) -> BTreeMap<String, Vec<String>> {
    let mut index: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for table in &catalog.tables {
        for column in &table.columns {
            index
                .entry(column.name.clone())
                .or_default()
                .insert(table.name.clone());
        }
    }
    index
        .into_iter()
        .map(|(name, tables)| (name, tables.into_iter().collect()))
        .collect()
}

pub fn table_name_counts(catalog: &Catalog) -> BTreeMap<String, usize> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for table in &catalog.tables {
        *counts.entry(table.name.clone()).or_insert(0) += 1;
    }
    counts
}

pub fn encode_document_stem(table_name: &str) -> Option<String> {
    if table_name.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(table_name.len());
    for byte in table_name.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_') {
            out.push(*byte as char);
        } else {
            out.push('~');
            out.push_str(&format!("{byte:02X}"));
        }
    }
    if out.starts_with('.') || is_reserved_stem(&out) {
        let first = out.as_bytes()[0];
        out.replace_range(0..1, &format!("~{first:02X}"));
    }
    if out.len() > MAX_DOCUMENT_STEM_BYTES {
        return None;
    }
    Some(out)
}

fn is_reserved_stem(stem: &str) -> bool {
    const RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    RESERVED
        .iter()
        .any(|reserved| stem.eq_ignore_ascii_case(reserved))
}

fn sorted_tables(catalog: &Catalog) -> Vec<&TableMeta> {
    let mut tables: Vec<&TableMeta> = catalog.tables.iter().collect();
    tables.sort_by(|left, right| left.name.cmp(&right.name));
    tables
}

pub fn document_paths_for_sorted_names(names: &[&str]) -> Vec<Option<String>> {
    let mut assigned: Vec<Option<String>> = Vec::with_capacity(names.len());
    let mut used: BTreeSet<String> = BTreeSet::new();
    for name in names {
        let Some(stem) = encode_document_stem(name) else {
            assigned.push(None);
            continue;
        };
        let mut candidate = stem.clone();
        let mut sequence = 1usize;
        while used.contains(&candidate.to_ascii_lowercase()) {
            sequence += 1;
            candidate = format!("{stem}-{sequence}");
        }
        used.insert(candidate.to_ascii_lowercase());
        assigned.push(Some(format!("{TABLES_DIR}/{candidate}.md")));
    }
    assigned
}

fn assign_documents(
    catalog: &Catalog,
    lang: ExportLang,
) -> (Vec<Option<String>>, Vec<UnrepresentableItem>) {
    let tables = sorted_tables(catalog);
    let names: Vec<&str> = tables.iter().map(|table| table.name.as_str()).collect();
    let paths = document_paths_for_sorted_names(&names);
    let mut assigned: Vec<Option<String>> = Vec::new();
    let mut unrepresentable: Vec<UnrepresentableItem> = Vec::new();
    for (table, path) in tables.into_iter().zip(paths) {
        match path {
            Some(path) => assigned.push(Some(path)),
            None => {
                unrepresentable.push(UnrepresentableItem {
                    kind: dbcanon_types::assets::UNREPRESENTABLE_TABLE.to_string(),
                    subject: table.name.clone(),
                    reason: match lang {
                        ExportLang::En => {
                            "table name cannot be mapped to a safe filename".to_string()
                        }
                        ExportLang::Zh => "表名无法映射为安全文件名".to_string(),
                    },
                });
            }
        }
    }
    (assigned, unrepresentable)
}

fn nullable_label(nullable: bool, lang: ExportLang) -> &'static str {
    match (lang, nullable) {
        (ExportLang::En, true) => "Yes",
        (ExportLang::En, false) => "No",
        (ExportLang::Zh, true) => "是",
        (ExportLang::Zh, false) => "否",
    }
}

fn parse_nullable(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "是" | "yes" | "true" => Some(true),
        "否" | "no" | "false" => Some(false),
        _ => None,
    }
}

fn table_key_text(table: &TableMeta, primary: bool) -> Option<String> {
    let mut names: Vec<String> = table
        .columns
        .iter()
        .filter(|column| {
            if primary {
                column.primary_key
            } else {
                column.unique
            }
        })
        .map(|column| column.name.clone())
        .collect();
    if names.is_empty() {
        None
    } else {
        names.sort();
        Some(names.join(", "))
    }
}

fn column_key_text(column: &ColumnMeta, lang: ExportLang) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if column.primary_key {
        parts.push(match lang {
            ExportLang::En => "PK",
            ExportLang::Zh => "主键",
        });
    }
    if column.unique {
        parts.push(match lang {
            ExportLang::En => "Unique",
            ExportLang::Zh => "唯一",
        });
    }
    if parts.is_empty() {
        encode_cell(None)
    } else {
        escape_cell(&parts.join(","))
    }
}

fn comment_source_label(column: &ColumnMeta, lang: ExportLang) -> String {
    match column
        .comment_source
        .as_deref()
        .and_then(AnnotationSource::from_code)
    {
        Some(source) => annotation_source_label(source, lang).to_string(),
        None => {
            if has_comment(column.comment.as_deref()) {
                annotation_source_label(AnnotationSource::SourceDb, lang).to_string()
            } else {
                match lang {
                    ExportLang::En => "None".to_string(),
                    ExportLang::Zh => "无".to_string(),
                }
            }
        }
    }
}

fn parse_comment_source_label(label: &str) -> Option<String> {
    match label.trim() {
        "源库" | "Source DB" => Some(AnnotationSource::SourceDb.as_str().to_string()),
        "人工" | "Human" => Some(AnnotationSource::Human.as_str().to_string()),
        "AI建议" | "AI Suggestion" => Some(AnnotationSource::Ai.as_str().to_string()),
        _ => None,
    }
}

fn semantic_column_title(lang: ExportLang) -> &'static str {
    match lang {
        ExportLang::En => "Confirmed Concept",
        ExportLang::Zh => "已确认口径",
    }
}

fn ddl_identifier(value: &str) -> String {
    format!("`{}`", value.replace('`', "``"))
}

fn ddl_comment_text(value: &str) -> String {
    value
        .replace('\'', "''")
        .replace('\n', " ")
        .replace('\r', " ")
        .replace('\t', " ")
        .trim()
        .to_string()
}

fn ddl_comment_clause(comment: Option<&str>) -> String {
    match comment.map(ddl_comment_text) {
        Some(text) if !text.is_empty() => format!(" COMMENT '{text}'"),
        _ => String::new(),
    }
}

fn render_table_ddl(table: &TableMeta, lang: ExportLang) -> Option<String> {
    if table.kind.eq_ignore_ascii_case("view") {
        return None;
    }
    let heading = match lang {
        ExportLang::En => "## DDL",
        ExportLang::Zh => "## 建表语句（DDL）",
    };
    let mut lines: Vec<String> = Vec::with_capacity(table.columns.len() + 1);
    for column in &table.columns {
        let mut line = format!("  {}", ddl_identifier(&column.name));
        let data_type = column.data_type.trim();
        if !data_type.is_empty() {
            line.push(' ');
            line.push_str(data_type);
        }
        line.push_str(if column.nullable {
            " NULL"
        } else {
            " NOT NULL"
        });
        line.push_str(&ddl_comment_clause(column.comment.as_deref()));
        lines.push(line);
    }
    let primary_keys: Vec<String> = table
        .columns
        .iter()
        .filter(|column| column.primary_key)
        .map(|column| ddl_identifier(&column.name))
        .collect();
    if !primary_keys.is_empty() {
        lines.push(format!("  PRIMARY KEY ({})", primary_keys.join(", ")));
    }
    let mut out = String::new();
    out.push_str(heading);
    out.push_str("\n\n```sql\n");
    out.push_str(&format!("CREATE TABLE {} (\n", ddl_identifier(&table.name)));
    out.push_str(&lines.join(",\n"));
    out.push_str("\n)");
    out.push_str(&ddl_comment_clause(table.comment.as_deref()));
    out.push_str(";\n```\n");
    Some(out)
}

fn render_table_document(
    table: &TableMeta,
    document: &str,
    same_name_tables: &BTreeMap<String, usize>,
    table_occurrences: usize,
    semantics: &SemanticMap,
    lang: ExportLang,
) -> String {
    let (k_table, k_kind, k_comment, k_field_count, k_same_name_tables, k_pk, k_uk, k_doc, headers) =
        match lang {
            ExportLang::En => (
                "Table",
                "Kind",
                "Table Comment",
                "Field Count",
                "Same-Name Tables",
                "Primary Key",
                "Unique Key",
                "Document",
                [
                    "#",
                    "Column",
                    "Data Type",
                    "Nullable",
                    "Comment",
                    "Same-Name Tables",
                    "Keys",
                    "Comment Source",
                    "Confirmed Concept",
                ],
            ),
            ExportLang::Zh => (
                "表名",
                "类型",
                "表注释",
                "字段数",
                "同名表数",
                "主键",
                "唯一键",
                "文档",
                [
                    "序号",
                    "字段名",
                    "数据类型",
                    "可空",
                    "字段注释",
                    "同名表数",
                    "键",
                    "注释来源",
                    "已确认口径",
                ],
            ),
        };
    let mut out = String::new();
    out.push_str(&format!("# {}\n\n", escape_cell(&table.name)));
    out.push_str(&render_field_line(k_table, &escape_cell(&table.name)));
    out.push('\n');
    out.push_str(&render_field_line(k_kind, &escape_cell(&table.kind)));
    out.push('\n');
    out.push_str(&render_field_line(
        k_comment,
        &encode_cell(table.comment.as_deref()),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        k_field_count,
        &table.columns.len().to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        k_same_name_tables,
        &table_occurrences.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        k_pk,
        &encode_cell(table_key_text(table, true).as_deref()),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        k_uk,
        &encode_cell(table_key_text(table, false).as_deref()),
    ));
    out.push('\n');
    out.push_str(&render_field_line(k_doc, document));
    out.push_str("\n\n");
    let header_row: Vec<String> = headers.iter().map(|value| (*value).to_string()).collect();
    out.push_str(&render_row(&header_row));
    out.push('\n');
    out.push_str(&render_separator(9));
    out.push('\n');
    for (index, column) in table.columns.iter().enumerate() {
        let same_name = same_name_tables
            .get(&column.name)
            .copied()
            .unwrap_or(1)
            .to_string();
        out.push_str(&render_row(&[
            (index + 1).to_string(),
            escape_cell(&column.name),
            escape_cell(&column.data_type),
            nullable_label(column.nullable, lang).to_string(),
            encode_cell(column.comment.as_deref()),
            same_name,
            column_key_text(column, lang),
            escape_cell(&comment_source_label(column, lang)),
            semantic_cell(
                semantics.get(&(table.name.clone(), column.name.clone())),
                lang,
            ),
        ]));
        out.push('\n');
    }
    if let Some(ddl) = render_table_ddl(table, lang) {
        out.push('\n');
        out.push_str(&ddl);
    }
    out
}

fn render_navigation(
    catalog: &Catalog,
    documents: &[Option<String>],
    counts: &KnowledgeCounts,
    source_label: &str,
    generated_at: &str,
    lang: ExportLang,
    source_inside_folder: bool,
) -> String {
    let (
        title,
        k_source,
        k_generated,
        k_objects,
        k_tables,
        k_views,
        k_fields,
        k_commented_fields,
        k_missing_field_comments,
        k_commented_tables,
        k_missing_table_comments,
        k_distinct_fields,
        k_cross_table,
        section_heading,
        headers,
    ) = match lang {
        ExportLang::En => (
            "# Digital Asset Navigation\n\n",
            "Source",
            "Generated",
            "Objects",
            "Tables",
            "Views",
            "Fields",
            "Commented Fields",
            "Missing Field Comments",
            "Commented Tables",
            "Missing Table Comments",
            "Distinct Field Names",
            "Cross-Table Field Names",
            "\n\n## Table Index\n\n",
            ["Table", "Kind", "Field Count", "Table Comment", "Document"],
        ),
        ExportLang::Zh => (
            "# 数字资产导航\n\n",
            "来源",
            "生成时间",
            "对象",
            "表",
            "视图",
            "字段",
            "已注释字段",
            "缺注释字段",
            "已注释表",
            "缺表注释",
            "字段名去重",
            "同名跨表字段名",
            "\n\n## 表清单\n\n",
            ["表名", "类型", "字段数", "表注释", "文档"],
        ),
    };
    let mut out = String::from(title);
    out.push_str(&render_field_line(
        k_source,
        &escape_cell(&source_display(source_label, lang, source_inside_folder)),
    ));
    out.push('\n');
    out.push_str(&render_field_line(k_generated, &escape_cell(generated_at)));
    out.push('\n');
    out.push_str(&render_field_line(k_objects, &counts.objects.to_string()));
    out.push('\n');
    out.push_str(&render_field_line(k_tables, &counts.tables.to_string()));
    out.push('\n');
    out.push_str(&render_field_line(k_views, &counts.views.to_string()));
    out.push('\n');
    out.push_str(&render_field_line(k_fields, &counts.fields.to_string()));
    out.push('\n');
    out.push_str(&render_field_line(
        k_commented_fields,
        &counts.commented_fields.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        k_missing_field_comments,
        &counts.missing_field_comments.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        k_commented_tables,
        &counts.commented_tables.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        k_missing_table_comments,
        &counts.missing_table_comments.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        k_distinct_fields,
        &counts.distinct_field_names.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        k_cross_table,
        &counts.cross_table_field_names.to_string(),
    ));
    out.push_str(section_heading);
    let header_row: Vec<String> = headers.iter().map(|value| (*value).to_string()).collect();
    out.push_str(&render_row(&header_row));
    out.push('\n');
    out.push_str(&render_separator(5));
    out.push('\n');
    for (index, table) in sorted_tables(catalog).into_iter().enumerate() {
        let Some(document) = documents.get(index).and_then(|value| value.as_ref()) else {
            continue;
        };
        out.push_str(&render_row(&[
            escape_cell(&table.name),
            escape_cell(&table.kind),
            table.columns.len().to_string(),
            encode_cell(table.comment.as_deref()),
            document.clone(),
        ]));
        out.push('\n');
    }
    out
}

pub fn field_comment_counts(catalog: &Catalog) -> BTreeMap<String, Vec<(String, usize)>> {
    let mut counts: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for table in &catalog.tables {
        for column in &table.columns {
            if has_comment(column.comment.as_deref()) {
                *counts
                    .entry(column.name.clone())
                    .or_default()
                    .entry(column.comment.clone().unwrap_or_default())
                    .or_insert(0) += 1;
            }
        }
    }
    counts
        .into_iter()
        .map(|(name, values)| {
            let mut list: Vec<(String, usize)> = values.into_iter().collect();
            list.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
            (name, list)
        })
        .collect()
}

pub fn same_name_fields(catalog: &Catalog) -> Vec<SameNameField> {
    let index = field_name_index(catalog);
    let mut types: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for table in &catalog.tables {
        for column in &table.columns {
            types
                .entry(column.name.clone())
                .or_default()
                .insert(column.data_type.clone());
        }
    }
    let comment_counts = field_comment_counts(catalog);
    let mut entries: Vec<SameNameField> = index
        .into_iter()
        .map(|(name, tables)| SameNameField {
            table_count: tables.len(),
            data_types: types
                .get(&name)
                .map(|values| values.iter().cloned().collect())
                .unwrap_or_default(),
            comments: comment_counts
                .get(&name)
                .map(|values| values.iter().map(|(text, _)| text.clone()).collect())
                .unwrap_or_default(),
            column: name,
            tables,
        })
        .collect();
    entries.sort_by(|a, b| {
        b.table_count
            .cmp(&a.table_count)
            .then_with(|| a.column.cmp(&b.column))
    });
    entries
}

fn dictionary_comment_text(values: &[(String, usize)], lang: ExportLang) -> String {
    let sep = match lang {
        ExportLang::En => "; ",
        ExportLang::Zh => "；",
    };
    let render = |items: &[(String, usize)]| -> String {
        items
            .iter()
            .map(|(text, count)| match lang {
                ExportLang::En => format!("{text} ({count})"),
                ExportLang::Zh => format!("{text}（{count}）"),
            })
            .collect::<Vec<String>>()
            .join(sep)
    };
    if values.len() > DICTIONARY_COMMENT_LIMIT {
        match lang {
            ExportLang::En => format!(
                "{} ... ({} total)",
                render(&values[..DICTIONARY_COMMENT_LIMIT]),
                values.len()
            ),
            ExportLang::Zh => format!(
                "{} …等{}种",
                render(&values[..DICTIONARY_COMMENT_LIMIT]),
                values.len()
            ),
        }
    } else {
        render(values)
    }
}

fn semantic_cell(entry: Option<&FieldSemantic>, lang: ExportLang) -> String {
    let Some(entry) = entry else {
        return encode_cell(None);
    };
    let mut parts: Vec<String> = Vec::new();
    if let Some(concept) = entry.concept.as_deref() {
        if !concept.trim().is_empty() {
            parts.push(concept.to_string());
        }
    }
    if let Some(note) = entry.note.as_deref() {
        if !note.trim().is_empty() {
            parts.push(match lang {
                ExportLang::En => format!("Note: {note}"),
                ExportLang::Zh => format!("备注：{note}"),
            });
        }
    }
    if parts.is_empty() {
        return encode_cell(None);
    }
    let sep = match lang {
        ExportLang::En => "; ",
        ExportLang::Zh => "；",
    };
    encode_cell(Some(parts.join(sep).as_str()))
}

fn dictionary_semantic_text(
    entry: &SameNameField,
    semantics: &SemanticMap,
    lang: ExportLang,
) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for table in &entry.tables {
        let Some(semantic) = semantics.get(&(table.clone(), entry.column.clone())) else {
            continue;
        };
        let Some(concept) = semantic.concept.as_deref() else {
            continue;
        };
        if concept.trim().is_empty() {
            continue;
        }
        parts.push(format!("{}:{}", table, concept));
    }
    if parts.is_empty() {
        return None;
    }
    let sep = match lang {
        ExportLang::En => "; ",
        ExportLang::Zh => "；",
    };
    if parts.len() > DICTIONARY_COMMENT_LIMIT {
        Some(match lang {
            ExportLang::En => format!(
                "{} ... ({} total)",
                parts[..DICTIONARY_COMMENT_LIMIT].join(sep),
                parts.len()
            ),
            ExportLang::Zh => format!(
                "{} …等{}处",
                parts[..DICTIONARY_COMMENT_LIMIT].join(sep),
                parts.len()
            ),
        })
    } else {
        Some(parts.join(sep))
    }
}

pub fn render_dictionary_csv(entries: &[SameNameField]) -> String {
    render_dictionary_csv_with_lang(entries, ExportLang::En)
}

pub fn render_dictionary_csv_with_lang(entries: &[SameNameField], lang: ExportLang) -> String {
    let header = match lang {
        ExportLang::En => [
            "Field Name",
            "Table Count",
            "Data Types",
            "Comments",
            "Tables",
        ],
        ExportLang::Zh => ["字段名", "出现表数", "数据类型", "注释", "涉及表"],
    };
    let comment_sep = match lang {
        ExportLang::En => "; ",
        ExportLang::Zh => "；",
    };
    let cells: Vec<Vec<String>> = entries
        .iter()
        .map(|entry| {
            vec![
                entry.column.clone(),
                entry.table_count.to_string(),
                entry.data_types.join(", "),
                entry.comments.join(comment_sep),
                entry.tables.join(", "),
            ]
        })
        .collect();
    crate::csv::render_csv(&header, &cells)
}

fn render_dictionary(
    catalog: &Catalog,
    counts: &KnowledgeCounts,
    semantics: &SemanticMap,
    lang: ExportLang,
) -> String {
    let entries = same_name_fields(catalog);
    let comment_counts = field_comment_counts(catalog);
    let with_semantics = !semantics.is_empty();
    let (title, k_total, k_distinct, k_cross, intro, mut header) = match lang {
        ExportLang::En => (
            "# Field Dictionary\n\n",
            "Total Fields",
            "Distinct Field Names",
            "Cross-Table Field Names",
            "\n\nRows with Table Count > 1 appear across multiple tables; field name matching is case-sensitive, so `id` and `ID` are two separate rows.\n\nThe Comments cell lists the distinct raw source comments of that field name, most used first, each followed by the number of fields using it, e.g. `comment A (12); comment B (3) ... (7 total)` (format example only, not data from this database). Comments are raw source text, not meanings; the full list of wordings is in `comment-index.md`.\n\nThe Confirmed Concept cell uses the inline form `table:concept`, several entries separated by `; `, e.g. `orders:Order Amount; refunds:Refund Amount` (format example only, not data from this database); `—` means no confirmed meaning exists for that field name.\n\n",
            vec![
                "Field Name".to_string(),
                "Table Count".to_string(),
                "Data Types".to_string(),
                "Comments".to_string(),
                "Tables".to_string(),
            ],
        ),
        ExportLang::Zh => (
            "# 字段字典\n\n",
            "字段总数",
            "字段名去重",
            "同名跨表字段名",
            "\n\n出现表数大于 1 的行即同名跨表字段；字段名按大小写敏感比较，`id` 与 `ID` 是两行。\n\n「注释」列列出该字段名的各种源库注释原文，按出现次数从多到少排序，每种后面的括号是使用该写法的字段数，例如 `注释甲（12）；注释乙（3）…等7种`（仅是格式示例，不是本库数据）；注释是源库原文，不是口径，完整写法清单见 `comment-index.md`。\n\n「已确认口径」列用 `表名:口径` 的内嵌格式，多个之间用 `；` 分隔，例如 `orders:订单金额；refunds:退款金额`（仅是格式示例，不是本库数据）；`—` 表示该字段名没有任何已确认口径。\n\n",
            vec![
                "字段名".to_string(),
                "出现表数".to_string(),
                "数据类型".to_string(),
                "注释".to_string(),
                "涉及表".to_string(),
            ],
        ),
    };
    let mut out = String::from(title);
    out.push_str(&render_field_line(k_total, &counts.fields.to_string()));
    out.push('\n');
    out.push_str(&render_field_line(
        k_distinct,
        &counts.distinct_field_names.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        k_cross,
        &counts.cross_table_field_names.to_string(),
    ));
    out.push_str(intro);
    if with_semantics {
        header.push(semantic_column_title(lang).to_string());
    }
    out.push_str(&render_row(&header));
    out.push('\n');
    out.push_str(&render_separator(header.len()));
    out.push('\n');
    for entry in &entries {
        let comment_text = comment_counts
            .get(&entry.column)
            .map(|values| dictionary_comment_text(values, lang))
            .unwrap_or_default();
        let mut cells = vec![
            escape_cell(&entry.column),
            entry.table_count.to_string(),
            escape_cell(&entry.data_types.join(", ")),
            encode_cell(if comment_text.is_empty() {
                None
            } else {
                Some(comment_text.as_str())
            }),
            escape_cell(&entry.tables.join(", ")),
        ];
        if with_semantics {
            cells.push(encode_cell(
                dictionary_semantic_text(entry, semantics, lang).as_deref(),
            ));
        }
        out.push_str(&render_row(&cells));
        out.push('\n');
    }
    out
}

fn render_comment_index(catalog: &Catalog, semantics: &SemanticMap, lang: ExportLang) -> String {
    let mut by_comment: BTreeMap<String, BTreeMap<String, (usize, BTreeSet<String>)>> =
        BTreeMap::new();
    for table in &catalog.tables {
        for column in &table.columns {
            if !has_comment(column.comment.as_deref()) {
                continue;
            }
            let comment = column.comment.clone().unwrap_or_default();
            let entry = by_comment
                .entry(comment)
                .or_default()
                .entry(column.name.clone())
                .or_insert((0, BTreeSet::new()));
            entry.0 += 1;
            entry.1.insert(table.name.clone());
        }
    }

    let mut by_concept: BTreeMap<String, BTreeMap<String, (usize, BTreeSet<String>)>> =
        BTreeMap::new();
    for ((table, column), semantic) in semantics {
        let Some(concept) = semantic.concept.as_deref() else {
            continue;
        };
        if concept.trim().is_empty() {
            continue;
        }
        let entry = by_concept
            .entry(concept.to_string())
            .or_default()
            .entry(column.clone())
            .or_insert((0, BTreeSet::new()));
        entry.0 += 1;
        entry.1.insert(table.clone());
    }

    let (title, intro, comment_heading, comment_headers, concept_heading, concept_headers, empty) =
        match lang {
            ExportLang::En => (
                "# Comment & Meaning Reverse Index\n\n",
                "For one wording, which field names use it. Field names are compared case-sensitively, so `id` and `ID` are separate rows.\n\nComments are raw source-database text matched exactly; they locate field names but are not meanings. Only the Confirmed Concept section carries human-confirmed meanings. The same wording can appear in both sections with different counts, so read the section heading first.\n\nField Count = number of columns with that field name and that exact wording; Table Count = number of distinct tables holding them.\n\n",
                "## By Source Comment\n\n",
                ["Comment", "Field Name", "Field Count", "Table Count"],
                "## By Confirmed Concept\n\n",
                ["Confirmed Concept", "Field Name", "Field Count", "Table Count"],
                "- (none)\n",
            ),
            ExportLang::Zh => (
                "# 注释与口径反向索引\n\n",
                "同一个说法对应哪些字段名。字段名按大小写敏感比较，`id` 与 `ID` 是两行。\n\n注释是源库原文、逐字匹配，只用来定位字段名，不代表口径；只有「已确认口径」一节是人工确认过的口径。同一行文字可能同时出现在两个小节里且数字不同，请先看小节标题。\n\n字段数 = 该字段名使用该写法的列数；表数 = 这些列分布的表数。\n\n",
                "## 按源库注释\n\n",
                ["注释", "字段名", "字段数", "表数"],
                "## 按已确认口径\n\n",
                ["已确认口径", "字段名", "字段数", "表数"],
                "- （无）\n",
            ),
        };

    let mut out = String::from(title);
    out.push_str(intro);
    out.push_str(comment_heading);
    let render_section =
        |out: &mut String,
         source: &BTreeMap<String, BTreeMap<String, (usize, BTreeSet<String>)>>,
         headers: [&str; 4]| {
            if source.is_empty() {
                out.push_str(empty);
                return;
            }
            out.push_str(&render_row(
                &headers
                    .iter()
                    .map(|value| value.to_string())
                    .collect::<Vec<String>>(),
            ));
            out.push('\n');
            out.push_str(&render_separator(headers.len()));
            out.push('\n');
            for (wording, fields) in source {
                let mut rows: Vec<(&String, &(usize, BTreeSet<String>))> = fields.iter().collect();
                rows.sort_by(|left, right| {
                    right.1 .0.cmp(&left.1 .0).then_with(|| left.0.cmp(right.0))
                });
                for (name, (fields_count, tables)) in rows {
                    out.push_str(&render_row(&[
                        encode_cell(Some(wording.as_str())),
                        escape_cell(name),
                        fields_count.to_string(),
                        tables.len().to_string(),
                    ]));
                    out.push('\n');
                }
            }
        };
    render_section(&mut out, &by_comment, comment_headers);
    out.push_str(concept_heading);
    render_section(&mut out, &by_concept, concept_headers);
    out
}

struct ReadmeInput<'a> {
    counts: &'a KnowledgeCounts,
    source_label: &'a str,
    generated_at: &'a str,
    unrepresentable: &'a [UnrepresentableItem],
    with_semantics: bool,
    context_files: bool,
    source_inside_folder: bool,
}

fn render_readme(input: ReadmeInput<'_>, lang: ExportLang) -> String {
    match lang {
        ExportLang::En => render_readme_en(
            input.counts,
            input.source_label,
            input.generated_at,
            input.unrepresentable,
            input.with_semantics,
            input.context_files,
            input.source_inside_folder,
        ),

        ExportLang::Zh => render_readme_zh(
            input.counts,
            input.source_label,
            input.generated_at,
            input.unrepresentable,
            input.with_semantics,
            input.context_files,
            input.source_inside_folder,
        ),
    }
}

fn render_readme_en(
    counts: &KnowledgeCounts,
    source_label: &str,
    generated_at: &str,
    unrepresentable: &[UnrepresentableItem],
    with_semantics: bool,
    context_files: bool,
    source_inside_folder: bool,
) -> String {
    let mut out = String::from("# Database Semantic Knowledge Base\n\n");
    out.push_str(
        "This directory is a Markdown knowledge base generated by dbcanon for both humans and AI coding tools to read, search, and import.\n\n",
    );
    out.push_str(&render_field_line(
        "Source",
        &escape_cell(&source_display(
            source_label,
            ExportLang::En,
            source_inside_folder,
        )),
    ));
    out.push('\n');
    out.push_str(&render_field_line("Generated", &escape_cell(generated_at)));
    out.push('\n');
    out.push_str(&render_field_line("Objects", &counts.objects.to_string()));
    out.push('\n');
    out.push_str(&render_field_line("Tables", &counts.tables.to_string()));
    out.push('\n');
    out.push_str(&render_field_line("Views", &counts.views.to_string()));
    out.push('\n');
    out.push_str(&render_field_line("Fields", &counts.fields.to_string()));
    out.push('\n');
    out.push_str(&render_field_line(
        "Missing Table Comments",
        &counts.missing_table_comments.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "Missing Field Comments",
        &counts.missing_field_comments.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "Cross-Table Field Names",
        &counts.cross_table_field_names.to_string(),
    ));
    out.push_str("\n\n## Files\n\n");
    out.push_str("- `README.md`: Overview and summary counts.\n");
    out.push_str("- `NAVIGATION.md`: Object index and per-table documentation links.\n");
    out.push_str("- `dictionary.md`: Field dictionary grouped by column name, including cross-table fields.\n");
    out.push_str("- `gaps.md`: Prioritized metadata and semantic gaps.\n");
    out.push_str("- `tables/<table>.md`: Per-table schema, data types, nullability, comments, keys, and cross-table hints.\n");
    out.push_str("- `comment-index.md`: Reverse index from each raw comment or confirmed meaning to the field names using it, with field and table counts.\n");
    if context_files {
        out.push_str("- `llms.txt`: Entry points for AI tools.\n");
        out.push_str("- `schema.json`: Machine-readable schema with human-confirmed concepts and metrics only.\n");
        out.push_str("- `concepts.inferred.json`: Unconfirmed inferred concepts and metrics; leads only, never an answer source.\n");
        out.push_str("- `traps.md`: Metric conflicts, semantic traps, cross-table fields, and temporary objects.\n");
        out.push_str("- `registry.yaml`: Full governance registry. Confirmed and unconfirmed items are mixed in one list and are NOT separated here; never read a meaning from it, use `schema.json` and the `Confirmed Concept` columns instead.\n");
    }
    out.push_str("\n## Conventions\n\n");
    out.push_str(
        "- Contains schema metadata only; zero business rows and zero database credentials.\n",
    );
    out.push_str(
        "- Deterministic ordering: objects sorted ascending by name; columns in ordinal order.\n",
    );
    out.push_str(
        "- Cell escaping: `\\|` for pipe, `\\n` for newline, `\\s` for leading/trailing space, `—` for null/empty.\n",
    );
    out.push_str("- `tables/*.md` is the source of truth for columns; counts in `dictionary.md` and `NAVIGATION.md` are cross-checked on import.\n");
    out.push_str("- View SQL, routines, and column profiles are excluded from this knowledge base and require a rescan after import.\n");
    if with_semantics {
        out.push_str(
            "- The `Confirmed Concept` column in `dictionary.md` and `tables/*.md` comes from confirmed semantic governance; unconfirmed fields show `—`.\n",
        );
    }
    out.push_str("\n## How To Read This (read first)\n\n");
    out.push_str("- A `Comment` column holds raw source-database comment text, not a meaning. The same field name can carry different comments in different tables, and identical comments do not prove the same meaning. Only a `Confirmed Concept` column holds human-confirmed meanings; everything else is a lead.\n");
    if context_files {
        out.push_str("- Confirmed vs inferred: the `Confirmed Concept` columns of `dictionary.md` and `tables/*.md`, and `concepts`, `metrics`, `concept_id` and `concept_name` in `schema.json`, carry human-confirmed results only. Unconfirmed inferred concepts and metrics are not in those files; they are isolated in `concepts.inferred.json` and must never be used as answers.\n");
    } else {
        out.push_str("- Confirmed vs inferred: this directory carries human-confirmed results only, in the `Confirmed Concept` columns of `dictionary.md` and `tables/*.md`. Unconfirmed inferred concepts and metrics are not written here and must never be used as answers.\n");
    }
    out.push_str("- The `Confirmed Concept` cell of `dictionary.md` uses the inline form `table:concept`, several entries separated by `; `, e.g. `orders:Order Amount; refunds:Refund Amount` (format example only, not data from this database); `—` means that field name has no confirmed meaning.\n");
    out.push_str(
        "- Field names are compared case-sensitively: `id` and `ID` are two separate rows.\n",
    );
    out.push_str("\n## How The Numbers Are Counted\n\n");
    out.push_str(
        "- `Table Count` = number of tables containing that field name (case-sensitive).\n",
    );
    out.push_str("- `... (N total)` in the dictionary Comments cell = number of distinct raw comment strings of that field name; any character difference, including punctuation or spaces, counts as a different string.\n");
    out.push_str("- `K meanings` in the same-name conflict summaries of `traps.md` and `gaps.md` = number of distinct normalized comments; normalization drops every non-alphanumeric character and lowercases Latin letters, and fields whose comment is empty or generic (金额, 状态, 类型, 备注, 创建, 更新, 时间, 名称, 日期, 创建时间, 更新时间) are left out. Meanings are therefore never more than comments.\n");
    out.push_str("- `M fields / M tables / P field pairs` in those summaries count only the fields that entered the semantic check, so they can be smaller than the table count in `dictionary.md`.\n");
    out.push_str("- `P field pairs` also leaves out pairs that the governance run already merged into one concept, including unconfirmed inferred concepts, so it can be smaller than the plain cross-meaning combination of the fields counted.\n");
    out.push_str("- Because generic comments are left out, in the largest same-name groups (for example a field named `create_time` commented 创建时间 in most tables) the generically commented fields never enter the conflict summaries, so only the few remaining fields show up there; a clean summary is not proof that those fields share one meaning.\n");
    out.push_str("- One table can hold the same field name more than once, so a field count is never smaller than a table count.\n");
    if !unrepresentable.is_empty() {
        out.push_str("\n## Unrepresentable Objects\n\n");
        for item in unrepresentable {
            out.push_str(&format!(
                "- {} {}: {}\n",
                item.kind,
                escape_cell(&item.subject),
                escape_cell(&item.reason)
            ));
        }
    }
    out
}

fn render_readme_zh(
    counts: &KnowledgeCounts,
    source_label: &str,
    generated_at: &str,
    unrepresentable: &[UnrepresentableItem],
    with_semantics: bool,
    context_files: bool,
    source_inside_folder: bool,
) -> String {
    let mut out = String::from("# 数字资产知识库\n\n");
    out.push_str(
        "本目录是 dbcanon 一键生成的 Markdown 知识库，供人和 AI 直接阅读、检索与导入。\n\n",
    );
    out.push_str(&render_field_line(
        "来源",
        &escape_cell(&source_display(
            source_label,
            ExportLang::Zh,
            source_inside_folder,
        )),
    ));
    out.push('\n');
    out.push_str(&render_field_line("生成时间", &escape_cell(generated_at)));
    out.push('\n');
    out.push_str(&render_field_line("对象", &counts.objects.to_string()));
    out.push('\n');
    out.push_str(&render_field_line("表", &counts.tables.to_string()));
    out.push('\n');
    out.push_str(&render_field_line("视图", &counts.views.to_string()));
    out.push('\n');
    out.push_str(&render_field_line("字段", &counts.fields.to_string()));
    out.push('\n');
    out.push_str(&render_field_line(
        "缺表注释",
        &counts.missing_table_comments.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "缺注释字段",
        &counts.missing_field_comments.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "同名跨表字段名",
        &counts.cross_table_field_names.to_string(),
    ));
    out.push_str("\n\n## 文件\n\n");
    out.push_str("- `README.md`：本说明与计数。\n");
    out.push_str("- `NAVIGATION.md`：对象清单与每张表的文档入口。\n");
    out.push_str("- `dictionary.md`：按字段名归并的字段字典与同名跨表字段。\n");
    out.push_str("- `gaps.md`：缺口清单与先补哪些表的建议。\n");
    out.push_str("- `tables/<表名>.md`：单表字段、类型、可空、注释与同名提示。\n");
    out.push_str("- `comment-index.md`：注释/口径 → 字段名 → 字段数与表数 的反向索引。\n");
    if context_files {
        out.push_str("- `llms.txt`：面向 AI 工具的入口清单。\n");
        out.push_str("- `schema.json`：结构化 Schema，只含人工确认的概念与指标。\n");
        out.push_str("- `concepts.inferred.json`：未经人工确认的推断概念与指标，仅作线索，不得作为答案依据。\n");
        out.push_str("- `traps.md`：指标冲突、语义陷阱、同名跨表字段与需规避的临时表。\n");
        out.push_str("- `registry.yaml`：完整治理注册表；已确认与未确认内容混在同一份列表里，没有做隔离，不能从它直接取口径，请用 `schema.json` 与「已确认口径」列。\n");
    }
    out.push_str("\n## 约定\n\n");
    out.push_str("- 只含结构元数据，不含任何业务行、不含连接凭据。\n");
    out.push_str("- 排序确定：对象按表名升序，字段按表内原始序号。\n");
    out.push_str(
        "- 单元格转义：`\\|` 表示竖线，`\\n` 表示换行，`\\s` 表示单元格首尾空格，`—` 表示无值。\n",
    );
    out.push_str("- `tables/*.md` 是字段真相；`dictionary.md` 与 `NAVIGATION.md` 的计数由同一份数据生成，导入时会校验。\n");
    out.push_str("- 视图 SQL、存储过程与列画像不在本知识库内，导入后需要重新扫描。\n");
    if with_semantics {
        out.push_str(
            "- `dictionary.md` 与 `tables/*.md` 的「已确认口径」列来自语义治理结果，未确认的字段显示 —。\n",
        );
    }
    out.push_str("\n## 怎么读这份知识库（先看这段）\n\n");
    out.push_str("- 「字段注释」是源库里的原始注释文本，不是口径。同一个字段名在不同表可以有不同注释，注释相同也不代表同一个意思。只有「已确认口径」列是人工确认过的口径，其余一律只能当线索。\n");
    if context_files {
        out.push_str("- 已确认与推断的边界：`dictionary.md` 与 `tables/*.md` 的「已确认口径」列，以及 `schema.json` 里的 concepts、metrics、concept_id、concept_name，只包含人工确认的结果；未经确认的推断概念与指标不在这些文件里，全部隔离在 `concepts.inferred.json`，仅作线索，不得作为答案依据。\n");
    } else {
        out.push_str("- 已确认与推断的边界：本目录只写人工确认的结果，即 `dictionary.md` 与 `tables/*.md` 的「已确认口径」列；未经确认的推断概念与指标不写入本目录，也不得作为答案依据。\n");
    }
    out.push_str("- `dictionary.md` 的「已确认口径」列用 `表名:口径` 的内嵌格式，多个之间用 `；` 分隔，例如 `orders:订单金额；refunds:退款金额`（仅是格式示例，不是本库数据）；`—` 表示该字段名没有任何已确认口径。\n");
    out.push_str("- 字段名按大小写敏感比较：`id` 与 `ID` 是两行。\n");
    out.push_str("\n## 数字怎么算\n\n");
    out.push_str("- 「出现表数」= 出现该字段名（大小写敏感）的表数。\n");
    out.push_str("- `dictionary.md` 注释列的 `…等N种` = 该字段名源库注释原文去重后的条数；只要字符串不同（哪怕只差标点或空格）就算不同种。\n");
    out.push_str("- `traps.md` / `gaps.md` 同名字段冲突汇总里的「K 种含义」= 归一化注释去重后的条数；归一化会去掉所有非字母数字字符并把拉丁字母转小写，注释为空或属于通用词（金额、状态、类型、备注、创建、更新、时间、名称、日期、创建时间、更新时间）的字段不参与，所以含义数不会多于注释种数。\n");
    out.push_str("- 汇总里的「M 个字段 / M 个表 / P 个字段对」只统计进入语义判定的字段，所以可能小于 `dictionary.md` 里的出现表数。\n");
    out.push_str("- 「P 个字段对」还会剔除已被归并进同一个概念的组合（包括未经确认的推断概念），所以可能少于按含义两两组合的数目。\n");
    out.push_str("- 通用词被排除后，最大的几批同名字段（例如注释多为「创建时间」的 `create_time`）不会出现在冲突汇总里；汇总干净不代表这些字段是同一个意思。\n");
    out.push_str("- 同一张表里可能多次出现同一个字段名，所以字段数不会小于表数。\n");
    if !unrepresentable.is_empty() {
        out.push_str("\n## 未能写入知识库的对象\n\n");
        for item in unrepresentable {
            out.push_str(&format!(
                "- {} {}：{}\n",
                item.kind,
                escape_cell(&item.subject),
                escape_cell(&item.reason)
            ));
        }
    }
    out
}

pub fn render_knowledge(
    catalog: &Catalog,
    gaps_markdown: &str,
    source_label: &str,
    generated_at: &str,
) -> KnowledgeBundle {
    render_knowledge_with_lang(
        catalog,
        gaps_markdown,
        source_label,
        generated_at,
        ExportLang::En,
    )
}

pub fn render_knowledge_with_lang(
    catalog: &Catalog,
    gaps_markdown: &str,
    source_label: &str,
    generated_at: &str,
    lang: ExportLang,
) -> KnowledgeBundle {
    render_knowledge_with_semantics_and_lang(
        catalog,
        gaps_markdown,
        source_label,
        generated_at,
        &SemanticMap::new(),
        lang,
    )
}

pub fn render_knowledge_with_semantics(
    catalog: &Catalog,
    gaps_markdown: &str,
    source_label: &str,
    generated_at: &str,
    semantics: &SemanticMap,
) -> KnowledgeBundle {
    render_knowledge_with_semantics_and_lang(
        catalog,
        gaps_markdown,
        source_label,
        generated_at,
        semantics,
        ExportLang::En,
    )
}

pub fn render_knowledge_with_options(
    catalog: &Catalog,
    gaps_markdown: &str,
    source_label: &str,
    generated_at: &str,
    semantics: &SemanticMap,
    options: KnowledgeRenderOptions,
) -> KnowledgeBundle {
    render_knowledge_bundle(
        catalog,
        gaps_markdown,
        source_label,
        generated_at,
        semantics,
        options,
    )
}

pub fn render_knowledge_with_semantics_and_lang(
    catalog: &Catalog,
    gaps_markdown: &str,
    source_label: &str,
    generated_at: &str,
    semantics: &SemanticMap,
    lang: ExportLang,
) -> KnowledgeBundle {
    render_knowledge_bundle(
        catalog,
        gaps_markdown,
        source_label,
        generated_at,
        semantics,
        KnowledgeRenderOptions {
            lang,
            context_files: false,
            source_inside_folder: false,
        },
    )
}

fn render_knowledge_bundle(
    catalog: &Catalog,
    gaps_markdown: &str,
    source_label: &str,
    generated_at: &str,
    semantics: &SemanticMap,
    options: KnowledgeRenderOptions,
) -> KnowledgeBundle {
    let lang = options.lang;
    let counts = knowledge_counts(catalog);
    let (documents, unrepresentable) = assign_documents(catalog, lang);
    let same_name_tables: BTreeMap<String, usize> = field_name_index(catalog)
        .into_iter()
        .map(|(name, tables)| (name, tables.len()))
        .collect();
    let table_occurrences = table_name_counts(catalog);
    let mut files: Vec<(String, String)> = vec![
        (
            README_FILE.to_string(),
            render_readme(
                ReadmeInput {
                    counts: &counts,
                    source_label,
                    generated_at,
                    unrepresentable: &unrepresentable,
                    with_semantics: !semantics.is_empty(),
                    context_files: options.context_files,
                    source_inside_folder: options.source_inside_folder,
                },
                lang,
            ),
        ),
        (
            NAVIGATION_FILE.to_string(),
            render_navigation(
                catalog,
                &documents,
                &counts,
                source_label,
                generated_at,
                lang,
                options.source_inside_folder,
            ),
        ),
        (
            DICTIONARY_FILE.to_string(),
            render_dictionary(catalog, &counts, semantics, lang),
        ),
        (GAPS_FILE.to_string(), gaps_markdown.to_string()),
        (
            COMMENT_INDEX_FILE.to_string(),
            render_comment_index(catalog, semantics, lang),
        ),
    ];
    for (index, table) in sorted_tables(catalog).into_iter().enumerate() {
        let Some(document) = documents.get(index).and_then(|value| value.as_ref()) else {
            continue;
        };
        files.push((
            document.clone(),
            render_table_document(
                table,
                document,
                &same_name_tables,
                table_occurrences.get(&table.name).copied().unwrap_or(1),
                semantics,
                lang,
            ),
        ));
    }
    let mut notes = Vec::new();
    if !unrepresentable.is_empty() {
        notes.push(match lang {
            ExportLang::En => format!(
                "{} object(s) could not be written to knowledge base and were recorded in manifest.unrepresentable",
                unrepresentable.len()
            ),
            ExportLang::Zh => format!(
                "{} 个对象未能写入知识库，已记入 manifest.unrepresentable",
                unrepresentable.len()
            ),
        });
    }
    if !semantics.is_empty() {
        notes.push(match lang {
            ExportLang::En => format!(
                "{} field(s) include confirmed semantic concepts",
                semantics.len()
            ),
            ExportLang::Zh => format!("{} 个字段带上已确认口径", semantics.len()),
        });
    }
    KnowledgeBundle {
        files,
        unrepresentable,
        notes,
    }
}

fn io_error(error: std::io::Error) -> DbCanonError {
    DbCanonError::Io(error.to_string())
}

fn read_required(directory: &Path, name: &str, problems: &mut Vec<String>) -> Option<String> {
    let path = directory.join(name);
    if !path.is_file() {
        problems.push(format!("missing file: {name}"));
        return None;
    }
    match fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(error) => {
            problems.push(format!("failed to read {name}: {error}"));
            None
        }
    }
}

fn field_lines(text: &str) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    for line in text.lines() {
        if let Some((key, value)) = parse_field_line(line) {
            values.insert(key, value);
        }
    }
    values
}

fn get_field_any<'a>(values: &'a BTreeMap<String, String>, keys: &[&str]) -> Option<&'a String> {
    keys.iter().find_map(|key| values.get(*key))
}

fn declared_count_any(
    values: &BTreeMap<String, String>,
    keys: &[&str],
    problems: &mut Vec<String>,
) -> Option<usize> {
    let Some(raw) = get_field_any(values, keys) else {
        problems.push(format!("missing count field: {}", keys.join(" / ")));
        return None;
    };
    match raw.trim().parse::<usize>() {
        Ok(value) => Some(value),
        Err(_) => {
            problems.push(format!(
                "count field is not a non-negative integer: {}={raw}",
                keys[0]
            ));
            None
        }
    }
}

fn data_rows_any(text: &str, header_first_cells: &[&str]) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut seen_header = false;
    for line in text.lines() {
        let cells = split_row(line);
        if cells.is_empty() || is_separator_row(line) {
            continue;
        }
        if !seen_header {
            if cells
                .first()
                .map(|first| header_first_cells.contains(&first.as_str()))
                .unwrap_or(false)
            {
                seen_header = true;
            }
            continue;
        }
        rows.push(cells);
    }
    rows
}

fn detect_knowledge_lang(navigation_values: &BTreeMap<String, String>) -> ExportLang {
    if navigation_values.contains_key("对象") || navigation_values.contains_key("来源") {
        ExportLang::Zh
    } else {
        ExportLang::En
    }
}

fn parse_table_document(
    text: &str,
    expected_name: &str,
    expected_kind: &str,
    expected_columns: usize,
    expected_comment: Option<&str>,
    document: &str,
    problems: &mut Vec<String>,
) -> Option<TableMeta> {
    let values = field_lines(text);
    let name = match get_field_any(&values, &["Table", "表名"]).map(|raw| decode_cell(raw)) {
        Some(Some(name)) => name,
        _ => {
            problems.push(format!("{document}: missing parseable table name"));
            return None;
        }
    };
    if name != expected_name {
        problems.push(format!(
            "{document}: table name {name} disagrees with navigation {expected_name}"
        ));
    }
    let kind = match get_field_any(&values, &["Kind", "类型"]).map(|raw| decode_cell(raw)) {
        Some(Some(kind)) => kind,
        _ => {
            problems.push(format!("{document}: missing parseable table kind"));
            return None;
        }
    };
    if kind != expected_kind {
        problems.push(format!(
            "{document}: kind {kind} disagrees with navigation {expected_kind}"
        ));
    }
    let comment =
        get_field_any(&values, &["Table Comment", "表注释"]).and_then(|raw| decode_cell(raw));
    if comment.as_deref() != expected_comment {
        problems.push(format!(
            "{document}: table comment disagrees with navigation"
        ));
    }
    let declared = get_field_any(&values, &["Field Count", "字段数"])
        .and_then(|raw| raw.trim().parse::<usize>().ok());
    if declared != Some(expected_columns) {
        problems.push(format!(
            "{document}: field count {:?} disagrees with navigation {expected_columns}",
            declared
        ));
    }
    let rows = data_rows_any(text, &["#", "序号"]);
    if rows.len() != expected_columns {
        problems.push(format!(
            "{document}: parsed {} column(s), navigation declares {expected_columns}",
            rows.len()
        ));
    }
    let mut columns = Vec::with_capacity(rows.len());
    for (index, cells) in rows.iter().enumerate() {
        if cells.len() < 6 {
            problems.push(format!(
                "{document}: row {} has fewer than 6 columns",
                index + 1
            ));
            continue;
        }
        let ordinal = cells[0].trim().parse::<usize>().ok();
        if ordinal != Some(index + 1) {
            problems.push(format!(
                "{document}: row {} ordinal {:?} is not contiguous",
                index + 1,
                cells[0]
            ));
        }
        let Some(column_name) = decode_cell(&cells[1]) else {
            problems.push(format!(
                "{document}: row {} column name is empty marker",
                index + 1
            ));
            continue;
        };
        let Some(nullable) = parse_nullable(&cells[3]) else {
            problems.push(format!(
                "{document}: row {} nullable value {:?} is not Yes/No or 是/否",
                index + 1,
                cells[3]
            ));
            continue;
        };
        if cells[5].trim().parse::<usize>().is_err() {
            problems.push(format!(
                "{document}: row {} same-name table count {:?} is not an integer",
                index + 1,
                cells[5]
            ));
        }
        let key_text = cells
            .get(6)
            .map(|cell| decode_cell(cell).unwrap_or_default())
            .unwrap_or_default();
        let primary_key = key_text.contains("主键")
            || key_text
                .split(',')
                .any(|part| part.trim().eq_ignore_ascii_case("PK"));
        let unique = key_text.contains("唯一")
            || key_text
                .split(',')
                .any(|part| part.trim().eq_ignore_ascii_case("Unique"));
        let comment_source = cells
            .get(7)
            .map(|cell| decode_cell(cell).unwrap_or_default())
            .and_then(|label| parse_comment_source_label(&label));
        columns.push(ColumnMeta {
            name: column_name,
            data_type: decode_cell(&cells[2]).unwrap_or_default(),
            nullable,
            comment: decode_cell(&cells[4]),
            primary_key,
            unique,
            comment_source,
        });
    }
    Some(TableMeta {
        name,
        kind,
        comment,
        columns,
    })
}

fn fail(problems: Vec<String>) -> DbCanonError {
    let total = problems.len();
    let mut message = format!("knowledge base validation failed with {total} problem(s):");
    for problem in problems.iter().take(MAX_REPORTED_PROBLEMS) {
        message.push_str("\n  - ");
        message.push_str(problem);
    }
    if total > MAX_REPORTED_PROBLEMS {
        message.push_str(&format!(
            "\n  - ... and {} more problem(s)",
            total - MAX_REPORTED_PROBLEMS
        ));
    }
    DbCanonError::InvalidInput(message)
}

pub fn parse_knowledge(directory: &Path) -> Result<ParsedKnowledge, DbCanonError> {
    let mut problems: Vec<String> = Vec::new();
    let readme = read_required(directory, README_FILE, &mut problems);
    let navigation = read_required(directory, NAVIGATION_FILE, &mut problems);
    let dictionary = read_required(directory, DICTIONARY_FILE, &mut problems);
    let gaps = read_required(directory, GAPS_FILE, &mut problems);
    if readme.is_none() || navigation.is_none() || dictionary.is_none() || gaps.is_none() {
        return Err(fail(problems));
    }
    let navigation = navigation.unwrap_or_default();
    let dictionary = dictionary.unwrap_or_default();
    let gaps = gaps.unwrap_or_default();

    let navigation_values = field_lines(&navigation);
    let lang = detect_knowledge_lang(&navigation_values);
    let declared_objects =
        declared_count_any(&navigation_values, &["Objects", "对象"], &mut problems);
    let declared_tables = declared_count_any(&navigation_values, &["Tables", "表"], &mut problems);
    let declared_views = declared_count_any(&navigation_values, &["Views", "视图"], &mut problems);
    let declared_fields =
        declared_count_any(&navigation_values, &["Fields", "字段"], &mut problems);
    let declared_commented_fields = declared_count_any(
        &navigation_values,
        &["Commented Fields", "已注释字段"],
        &mut problems,
    );
    let declared_missing_fields = declared_count_any(
        &navigation_values,
        &["Missing Field Comments", "缺注释字段"],
        &mut problems,
    );
    let declared_commented_tables = declared_count_any(
        &navigation_values,
        &["Commented Tables", "已注释表"],
        &mut problems,
    );
    let declared_missing_tables = declared_count_any(
        &navigation_values,
        &["Missing Table Comments", "缺表注释"],
        &mut problems,
    );
    let declared_distinct = declared_count_any(
        &navigation_values,
        &["Distinct Field Names", "字段名去重"],
        &mut problems,
    );
    let declared_cross = declared_count_any(
        &navigation_values,
        &["Cross-Table Field Names", "同名跨表字段名"],
        &mut problems,
    );

    let rows = data_rows_any(&navigation, &["Table", "表名"]);
    if Some(rows.len()) != declared_objects {
        problems.push(format!(
            "navigation table list has {} row(s), declared Objects={:?}",
            rows.len(),
            declared_objects
        ));
    }

    let mut tables: Vec<TableMeta> = Vec::with_capacity(rows.len());
    let mut referenced: BTreeSet<String> = BTreeSet::new();
    for (index, cells) in rows.iter().enumerate() {
        if cells.len() < 5 {
            problems.push(format!(
                "navigation row {} has fewer than 5 columns",
                index + 1
            ));
            continue;
        }
        let Some(name) = decode_cell(&cells[0]) else {
            problems.push(format!(
                "navigation row {} table name is empty marker",
                index + 1
            ));
            continue;
        };
        let kind = decode_cell(&cells[1]).unwrap_or_default();
        let columns = match cells[2].trim().parse::<usize>() {
            Ok(value) => value,
            Err(_) => {
                problems.push(format!(
                    "navigation row {} field count is not an integer",
                    index + 1
                ));
                continue;
            }
        };
        let comment = decode_cell(&cells[3]);
        let document = cells[4].trim().to_string();
        if !document.starts_with(&format!("{TABLES_DIR}/")) || document.contains("..") {
            problems.push(format!(
                "navigation row {} invalid document path: {document}",
                index + 1
            ));
            continue;
        }
        if !referenced.insert(document.clone()) {
            problems.push(format!(
                "navigation references duplicate document: {document}"
            ));
            continue;
        }
        let path: PathBuf = directory.join(&document);
        if !path.is_file() {
            problems.push(format!("missing table document: {document}"));
            continue;
        }
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                problems.push(format!("failed to read {document}: {error}"));
                continue;
            }
        };
        if let Some(table) = parse_table_document(
            &text,
            &name,
            &kind,
            columns,
            comment.as_deref(),
            &document,
            &mut problems,
        ) {
            tables.push(table);
        }
    }

    let tables_dir = directory.join(TABLES_DIR);
    if tables_dir.is_dir() {
        let entries = fs::read_dir(&tables_dir).map_err(io_error)?;
        for entry in entries {
            let entry = entry.map_err(io_error)?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let relative = format!(
                "{TABLES_DIR}/{}",
                path.file_name().unwrap_or_default().to_string_lossy()
            );
            if !referenced.contains(&relative) {
                problems.push(format!("unreferenced table document: {relative}"));
            }
        }
    } else {
        problems.push(format!("missing directory: {TABLES_DIR}"));
    }

    let catalog = Catalog {
        tables,
        foreign_keys: Default::default(),
    };
    let counts = knowledge_counts(&catalog);
    let checks: [(&str, Option<usize>, usize); 10] = [
        ("Objects", declared_objects, counts.objects),
        ("Tables", declared_tables, counts.tables),
        ("Views", declared_views, counts.views),
        ("Fields", declared_fields, counts.fields),
        (
            "Commented Fields",
            declared_commented_fields,
            counts.commented_fields,
        ),
        (
            "Missing Field Comments",
            declared_missing_fields,
            counts.missing_field_comments,
        ),
        (
            "Commented Tables",
            declared_commented_tables,
            counts.commented_tables,
        ),
        (
            "Missing Table Comments",
            declared_missing_tables,
            counts.missing_table_comments,
        ),
        (
            "Distinct Field Names",
            declared_distinct,
            counts.distinct_field_names,
        ),
        (
            "Cross-Table Field Names",
            declared_cross,
            counts.cross_table_field_names,
        ),
    ];
    for (key, declared, actual) in checks {
        if let Some(declared) = declared {
            if declared != actual {
                problems.push(format!(
                    "navigation declared {key}={declared}, actual {actual}"
                ));
            }
        }
    }

    let dictionary_values = field_lines(&dictionary);
    let dictionary_fields = declared_count_any(
        &dictionary_values,
        &["Total Fields", "字段总数"],
        &mut problems,
    );
    let dictionary_distinct = declared_count_any(
        &dictionary_values,
        &["Distinct Field Names", "字段名去重"],
        &mut problems,
    );
    let dictionary_cross = declared_count_any(
        &dictionary_values,
        &["Cross-Table Field Names", "同名跨表字段名"],
        &mut problems,
    );
    for (key, declared, actual) in [
        ("Total Fields", dictionary_fields, counts.fields),
        (
            "Distinct Field Names",
            dictionary_distinct,
            counts.distinct_field_names,
        ),
        (
            "Cross-Table Field Names",
            dictionary_cross,
            counts.cross_table_field_names,
        ),
    ] {
        if let Some(declared) = declared {
            if declared != actual {
                problems.push(format!(
                    "dictionary declared {key}={declared}, actual {actual}"
                ));
            }
        }
    }
    let dictionary_rows = data_rows_any(&dictionary, &["Field Name", "字段名"]);
    if dictionary_rows.len() != counts.distinct_field_names {
        problems.push(format!(
            "dictionary has {} row(s), actual distinct field names {}",
            dictionary_rows.len(),
            counts.distinct_field_names
        ));
    }

    let gaps_values = field_lines(&gaps);
    for keys in [
        ["Actionable Gaps", "可行动缺口总数"],
        ["Review Candidates", "待复核候选总数"],
        ["Missing Table Comments", "缺表注释"],
        ["Missing Field Comments", "缺字段注释"],
        ["Cross-Table Field Names", "同名跨表字段名"],
    ] {
        let _ = declared_count_any(&gaps_values, &keys, &mut problems);
    }
    if let Some(declared) = declared_count_any(
        &gaps_values,
        &["Missing Table Comments", "缺表注释"],
        &mut problems,
    ) {
        if declared != counts.missing_table_comments {
            problems.push(format!(
                "gaps declared Missing Table Comments={declared}, actual {}",
                counts.missing_table_comments
            ));
        }
    }
    if let Some(declared) = declared_count_any(
        &gaps_values,
        &["Missing Field Comments", "缺字段注释"],
        &mut problems,
    ) {
        if declared != counts.missing_field_comments {
            problems.push(format!(
                "gaps declared Missing Field Comments={declared}, actual {}",
                counts.missing_field_comments
            ));
        }
    }
    if let Some(declared) = declared_count_any(
        &gaps_values,
        &["Cross-Table Field Names", "同名跨表字段名"],
        &mut problems,
    ) {
        if declared != counts.cross_table_field_names {
            problems.push(format!(
                "gaps declared Cross-Table Field Names={declared}, actual {}",
                counts.cross_table_field_names
            ));
        }
    }

    if !problems.is_empty() {
        return Err(fail(problems));
    }

    let note = match lang {
        ExportLang::En => {
            "Knowledge base excludes view SQL, routines, and column profiles; rescan to restore metrics and profiles."
        }
        ExportLang::Zh => "知识库不携带视图 SQL、存储过程与列画像，导入后指标与画像需要重新扫描",
    };

    Ok(ParsedKnowledge {
        catalog,
        counts,
        unrepresentable: Vec::new(),
        notes: vec![note.to_string()],
        lang,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::assets::{GapReport, GapSummary, ASSETS_SCHEMA_VERSION};

    fn table(name: &str, kind: &str, comment: Option<&str>, columns: Vec<ColumnMeta>) -> TableMeta {
        TableMeta {
            name: name.to_string(),
            kind: kind.to_string(),
            comment: comment.map(str::to_string),
            columns,
        }
    }

    fn column(name: &str, data_type: &str, nullable: bool, comment: Option<&str>) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable,
            comment: comment.map(str::to_string),
            primary_key: false,
            unique: false,
            comment_source: if comment
                .map(|value| !value.trim().is_empty())
                .unwrap_or(false)
            {
                Some(dbcanon_types::annotations::COMMENT_SOURCE_DB.to_string())
            } else {
                None
            },
        }
    }

    fn sample_catalog() -> Catalog {
        Catalog {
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
                    "订单 明细",
                    "table",
                    Some(""),
                    vec![column("id", "BIGINT", false, Some(""))],
                ),
            ],
        }
    }

    fn gap_report() -> GapReport {
        GapReport {
            schema_version: ASSETS_SCHEMA_VERSION.to_string(),
            headline: 0,
            summary: GapSummary::default(),
            actionable: Vec::new(),
            review: Vec::new(),
        }
    }

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "dbcanon-knowledge-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn write_bundle(directory: &Path, bundle: &KnowledgeBundle) {
        for (name, content) in &bundle.files {
            let path = directory.join(name);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(path, content).unwrap();
        }
    }

    fn gaps_markdown_with_lang(counts: &KnowledgeCounts, lang: ExportLang) -> String {
        let mut out = match lang {
            ExportLang::En => String::from("# Data Gaps\n\n"),
            ExportLang::Zh => String::from("# 数据缺口\n\n"),
        };
        let (k_actionable, k_review, k_tables, k_fields, k_cross) = match lang {
            ExportLang::En => (
                "Actionable Gaps",
                "Review Candidates",
                "Missing Table Comments",
                "Missing Field Comments",
                "Cross-Table Field Names",
            ),
            ExportLang::Zh => (
                "可行动缺口总数",
                "待复核候选总数",
                "缺表注释",
                "缺字段注释",
                "同名跨表字段名",
            ),
        };
        out.push_str(&render_field_line(k_actionable, "0"));
        out.push('\n');
        out.push_str(&render_field_line(k_review, "0"));
        out.push('\n');
        out.push_str(&render_field_line(
            k_tables,
            &counts.missing_table_comments.to_string(),
        ));
        out.push('\n');
        out.push_str(&render_field_line(
            k_fields,
            &counts.missing_field_comments.to_string(),
        ));
        out.push('\n');
        out.push_str(&render_field_line(
            k_cross,
            &counts.cross_table_field_names.to_string(),
        ));
        out.push('\n');
        out
    }

    #[test]
    fn counts_split_tables_views_and_comment_coverage() {
        let counts = knowledge_counts(&sample_catalog());
        assert_eq!(counts.objects, 3);
        assert_eq!(counts.tables, 2);
        assert_eq!(counts.views, 1);
        assert_eq!(counts.fields, 6);
        assert_eq!(counts.commented_fields, 4);
        assert_eq!(counts.missing_field_comments, 2);
        assert_eq!(counts.commented_tables, 1);
        assert_eq!(counts.missing_table_comments, 2);
        assert_eq!(counts.distinct_field_names, 3);
        assert_eq!(counts.cross_table_field_names, 2);
    }

    #[test]
    fn document_names_are_safe_and_stable() {
        assert_eq!(
            encode_document_stem("CUSTOMERS").as_deref(),
            Some("CUSTOMERS")
        );
        assert_eq!(encode_document_stem("a b").as_deref(), Some("a~20b"));
        assert_eq!(encode_document_stem("a/b").as_deref(), Some("a~2Fb"));
        assert_eq!(encode_document_stem("CON").as_deref(), Some("~43ON"));
        assert_eq!(
            encode_document_stem(".hidden").as_deref(),
            Some("~2Ehidden")
        );
        assert_eq!(encode_document_stem("").as_deref(), None);
        let long = "x".repeat(MAX_DOCUMENT_STEM_BYTES + 1);
        assert_eq!(encode_document_stem(&long), None);
    }

    #[test]
    fn default_render_is_english_and_round_trips_both_en_and_zh() {
        let catalog = sample_catalog();
        let counts = knowledge_counts(&catalog);
        let mut expected = catalog.clone();
        expected
            .tables
            .sort_by(|left, right| left.name.cmp(&right.name));

        let en_bundle = render_knowledge(
            &catalog,
            &gaps_markdown_with_lang(&counts, ExportLang::En),
            "snapshot.json",
            "2026-12-09T00:00:00Z",
        );
        let en_nav = en_bundle
            .files
            .iter()
            .find(|(name, _)| name == NAVIGATION_FILE)
            .map(|(_, content)| content.as_str())
            .unwrap();
        assert!(en_nav.contains("- Source: database snapshot (file not inside this folder)"));
        assert!(en_nav.contains("| Table | Kind | Field Count |"));
        let en_dir = temp_dir("roundtrip-en");
        write_bundle(&en_dir, &en_bundle);
        let parsed_en = parse_knowledge(&en_dir).unwrap();
        assert_eq!(parsed_en.lang, ExportLang::En);
        assert_eq!(parsed_en.catalog, expected);
        assert_eq!(parsed_en.counts, counts);
        assert!(parsed_en.unrepresentable.is_empty());
        fs::remove_dir_all(&en_dir).unwrap();

        let zh_bundle = render_knowledge_with_lang(
            &catalog,
            &gaps_markdown_with_lang(&counts, ExportLang::Zh),
            "snapshot.json",
            "2026-12-09T00:00:00Z",
            ExportLang::Zh,
        );
        let zh_nav = zh_bundle
            .files
            .iter()
            .find(|(name, _)| name == NAVIGATION_FILE)
            .map(|(_, content)| content.as_str())
            .unwrap();
        assert!(zh_nav.contains("- 来源: 数据库快照（文件不在本文件夹内）"));
        assert!(zh_nav.contains("| 表名 | 类型 | 字段数 |"));
        let zh_dir = temp_dir("roundtrip-zh");
        write_bundle(&zh_dir, &zh_bundle);
        let parsed_zh = parse_knowledge(&zh_dir).unwrap();
        assert_eq!(parsed_zh.lang, ExportLang::Zh);
        assert_eq!(parsed_zh.catalog, expected);
        assert_eq!(parsed_zh.counts, counts);
        fs::remove_dir_all(&zh_dir).unwrap();
    }

    #[test]
    fn every_object_gets_its_own_document_even_with_colliding_names() {
        let catalog = Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                table(
                    "orders",
                    "table",
                    None,
                    vec![column("id", "INT", false, None)],
                ),
                table(
                    "ORDERS",
                    "table",
                    None,
                    vec![column("id", "INT", false, None)],
                ),
                table(
                    "orders",
                    "table",
                    None,
                    vec![column("id", "INT", false, None)],
                ),
            ],
        };
        let counts = knowledge_counts(&catalog);
        let bundle = render_knowledge(
            &catalog,
            &gaps_markdown_with_lang(&counts, ExportLang::En),
            "x",
            "t",
        );
        let documents: Vec<&String> = bundle
            .files
            .iter()
            .filter(|(name, _)| name.starts_with("tables/"))
            .map(|(name, _)| name)
            .collect();
        assert_eq!(documents.len(), 3);
        let unique: BTreeSet<String> = documents
            .iter()
            .map(|name| name.to_ascii_lowercase())
            .collect();
        assert_eq!(unique.len(), 3);
        let directory = temp_dir("collide");
        write_bundle(&directory, &bundle);
        let parsed = parse_knowledge(&directory).unwrap();
        assert_eq!(parsed.catalog.tables.len(), 3);
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_missing_table_document_is_reported_instead_of_dropped() {
        let catalog = sample_catalog();
        let counts = knowledge_counts(&catalog);
        let bundle = render_knowledge(
            &catalog,
            &gaps_markdown_with_lang(&counts, ExportLang::En),
            "x",
            "t",
        );
        let directory = temp_dir("missing");
        write_bundle(&directory, &bundle);
        fs::remove_file(directory.join("tables/orders.md")).unwrap();
        let error = parse_knowledge(&directory).unwrap_err().to_string();
        assert!(error.contains("missing table document"), "{error}");
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_missing_top_level_file_is_reported() {
        let catalog = sample_catalog();
        let counts = knowledge_counts(&catalog);
        let bundle = render_knowledge(
            &catalog,
            &gaps_markdown_with_lang(&counts, ExportLang::En),
            "x",
            "t",
        );
        let directory = temp_dir("missing-top");
        write_bundle(&directory, &bundle);
        fs::remove_file(directory.join(DICTIONARY_FILE)).unwrap();
        let error = parse_knowledge(&directory).unwrap_err().to_string();
        assert!(error.contains("missing file"), "{error}");
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_count_drift_between_navigation_and_tables_is_reported() {
        let catalog = sample_catalog();
        let counts = knowledge_counts(&catalog);
        let bundle = render_knowledge(
            &catalog,
            &gaps_markdown_with_lang(&counts, ExportLang::En),
            "x",
            "t",
        );
        let directory = temp_dir("drift");
        write_bundle(&directory, &bundle);
        let navigation = fs::read_to_string(directory.join(NAVIGATION_FILE)).unwrap();
        let drifted = navigation.replace("- Fields: 6", "- Fields: 7");
        fs::write(directory.join(NAVIGATION_FILE), drifted).unwrap();
        let error = parse_knowledge(&directory).unwrap_err().to_string();
        assert!(error.contains("navigation declared Fields=7"), "{error}");
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn an_unreferenced_table_document_is_reported() {
        let catalog = sample_catalog();
        let counts = knowledge_counts(&catalog);
        let bundle = render_knowledge(
            &catalog,
            &gaps_markdown_with_lang(&counts, ExportLang::En),
            "x",
            "t",
        );
        let directory = temp_dir("extra");
        write_bundle(&directory, &bundle);
        fs::write(directory.join("tables/stray.md"), "# stray\n").unwrap();
        let error = parse_knowledge(&directory).unwrap_err().to_string();
        assert!(error.contains("unreferenced table document"), "{error}");
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_field_count_drift_inside_a_table_document_is_reported() {
        let catalog = sample_catalog();
        let counts = knowledge_counts(&catalog);
        let bundle = render_knowledge(
            &catalog,
            &gaps_markdown_with_lang(&counts, ExportLang::En),
            "x",
            "t",
        );
        let directory = temp_dir("field-drift");
        write_bundle(&directory, &bundle);
        let path = directory.join("tables/orders.md");
        let text = fs::read_to_string(&path).unwrap();
        let broken = text.replace("- Field Count: 3", "- Field Count: 2");
        fs::write(&path, broken).unwrap();
        let error = parse_knowledge(&directory).unwrap_err().to_string();
        assert!(error.contains("field count"), "{error}");
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn unrepresentable_objects_are_listed_instead_of_silently_dropped() {
        let catalog = Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                table("", "table", None, vec![column("id", "INT", false, None)]),
                table("ok", "table", None, vec![column("id", "INT", false, None)]),
            ],
        };
        let counts = knowledge_counts(&catalog);
        let bundle = render_knowledge(
            &catalog,
            &gaps_markdown_with_lang(&counts, ExportLang::En),
            "x",
            "t",
        );
        assert_eq!(bundle.unrepresentable.len(), 1);
        assert_eq!(bundle.unrepresentable[0].subject, "");
        assert!(bundle.files.iter().any(|(name, _)| name == "tables/ok.md"));
        assert_eq!(
            bundle
                .files
                .iter()
                .filter(|(name, _)| name.starts_with("tables/"))
                .count(),
            1
        );
        assert_eq!(gap_report().actionable.len() + gap_report().review.len(), 0);
    }

    #[test]
    fn table_document_round_trips_primary_key_and_unique_metadata_in_en_and_zh() {
        use dbcanon_types::annotations::{
            COMMENT_SOURCE_AI, COMMENT_SOURCE_DB, COMMENT_SOURCE_HUMAN,
        };
        let catalog = Catalog {
            foreign_keys: Default::default(),
            tables: vec![table(
                "orders",
                "table",
                Some("订单"),
                vec![
                    ColumnMeta {
                        name: "id".to_string(),
                        data_type: "BIGINT".to_string(),
                        nullable: false,
                        comment: Some("主键".to_string()),
                        primary_key: true,
                        unique: false,
                        comment_source: Some(COMMENT_SOURCE_DB.to_string()),
                    },
                    ColumnMeta {
                        name: "code".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        comment: Some("编码".to_string()),
                        primary_key: false,
                        unique: true,
                        comment_source: Some(COMMENT_SOURCE_HUMAN.to_string()),
                    },
                    ColumnMeta {
                        name: "hint".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        comment: Some("AI提示".to_string()),
                        primary_key: true,
                        unique: true,
                        comment_source: Some(COMMENT_SOURCE_AI.to_string()),
                    },
                ],
            )],
        };
        let counts = knowledge_counts(&catalog);
        for lang in [ExportLang::En, ExportLang::Zh] {
            let bundle = render_knowledge_with_options(
                &catalog,
                &gaps_markdown_with_lang(&counts, lang),
                "x",
                "t",
                &SemanticMap::new(),
                KnowledgeRenderOptions {
                    lang,
                    context_files: false,
                    source_inside_folder: false,
                },
            );
            let directory = temp_dir(&format!("pk-roundtrip-{}", lang.as_str()));
            write_bundle(&directory, &bundle);
            let parsed = parse_knowledge(&directory).unwrap();
            assert_eq!(parsed.lang, lang);
            let orders = parsed
                .catalog
                .tables
                .iter()
                .find(|table| table.name == "orders")
                .unwrap();
            let id = orders
                .columns
                .iter()
                .find(|column| column.name == "id")
                .unwrap();
            let code = orders
                .columns
                .iter()
                .find(|column| column.name == "code")
                .unwrap();
            let hint = orders
                .columns
                .iter()
                .find(|column| column.name == "hint")
                .unwrap();
            assert!(id.primary_key);
            assert!(!id.unique);
            assert_eq!(id.comment_source.as_deref(), Some(COMMENT_SOURCE_DB));
            assert!(code.unique);
            assert!(!code.primary_key);
            assert_eq!(code.comment_source.as_deref(), Some(COMMENT_SOURCE_HUMAN));
            assert!(hint.primary_key);
            assert!(hint.unique);
            assert_eq!(hint.comment_source.as_deref(), Some(COMMENT_SOURCE_AI));
            fs::remove_dir_all(&directory).unwrap();
        }
    }

    #[test]
    fn dictionary_empty_cells_render_as_clean_placeholder() {
        let catalog = sample_catalog();
        let counts = knowledge_counts(&catalog);
        let dict = render_dictionary(&catalog, &counts, &SemanticMap::new(), ExportLang::Zh);
        assert!(
            !dict.contains('\u{2205}'),
            "dictionary must not show the null marker: {dict}"
        );
        assert!(
            !dict.contains("\\∅"),
            "dictionary must not show the escaped null marker: {dict}"
        );
        assert!(
            dict.contains('—'),
            "empty cells should render the clean placeholder"
        );
    }

    #[test]
    fn unconfirmed_semantic_cell_uses_clean_placeholder() {
        let cell = semantic_cell(None, ExportLang::Zh);
        assert_eq!(cell, "—");
        assert!(!cell.contains('\u{2205}'));
        assert!(!cell.contains('\\'));
    }
    #[test]
    fn dictionary_comments_are_ordered_by_field_count_and_carry_counts() {
        let catalog = Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                table(
                    "a",
                    "table",
                    None,
                    vec![
                        column("id", "BIGINT", false, Some("创建时间")),
                        column("id", "BIGINT", false, Some("任务创建时间")),
                    ],
                ),
                table(
                    "b",
                    "table",
                    None,
                    vec![
                        column("id", "BIGINT", false, Some("创建时间")),
                        column("id", "BIGINT", false, Some("创建时间")),
                    ],
                ),
            ],
        };
        let counts = knowledge_counts(&catalog);
        let dict = render_dictionary(&catalog, &counts, &SemanticMap::new(), ExportLang::Zh);
        let row = dict
            .lines()
            .find(|line| line.starts_with("| id |"))
            .expect("dictionary row for id");
        let comments = row.split('|').nth(4).unwrap().trim();
        let first = comments.split('；').next().unwrap();
        assert!(
            first.starts_with("创建时间（3）"),
            "most used comment must come first with its field count: {row}"
        );
        assert!(comments.contains("任务创建时间（1）"), "{row}");
        assert!(
            dict.contains("注释原文"),
            "dictionary intro explains the comment column"
        );
    }

    #[test]
    fn comment_index_maps_each_wording_to_field_names_with_counts() {
        let catalog = sample_catalog();
        let index = render_comment_index(&catalog, &SemanticMap::new(), ExportLang::Zh);
        assert!(index.contains("## 按源库注释"));
        let row = index
            .lines()
            .find(|line| line.contains("| 主键 |"))
            .expect("row for comment 主键");
        assert!(row.contains("| id |"), "{row}");
        assert!(
            row.contains("| 2 |"),
            "field count of id with comment 主键: {row}"
        );
        assert!(
            index.contains("金额\\|含税"),
            "pipe in a comment must be escaped inside the cell"
        );
        let amount_row = index
            .lines()
            .find(|line| line.contains("金额\\|含税"))
            .expect("row for comment 金额|含税");
        assert!(amount_row.contains("| amount |"), "{amount_row}");
    }

    #[test]
    fn readme_states_the_boundaries_and_how_numbers_are_counted() {
        let catalog = sample_catalog();
        let counts = knowledge_counts(&catalog);
        let bundle = render_knowledge_with_options(
            &catalog,
            &gaps_markdown_with_lang(&counts, ExportLang::Zh),
            "x",
            "t",
            &SemanticMap::new(),
            KnowledgeRenderOptions {
                lang: ExportLang::Zh,
                context_files: true,
                source_inside_folder: false,
            },
        );
        let readme = bundle
            .files
            .iter()
            .find(|(name, _)| name == README_FILE)
            .map(|(_, content)| content.as_str())
            .unwrap();
        assert!(readme.contains("「字段注释」是源库里的原始注释文本，不是口径"));
        assert!(readme.contains("表名:口径"));
        assert!(readme.contains("concepts.inferred.json"));
        assert!(readme.contains("「K 种含义」"));
        assert!(readme.contains("`id` 与 `ID` 是两行"));
        assert!(readme.contains("comment-index.md"));
        assert!(bundle
            .files
            .iter()
            .any(|(name, _)| name == COMMENT_INDEX_FILE));

        let plain = render_knowledge_with_options(
            &catalog,
            &gaps_markdown_with_lang(&counts, ExportLang::Zh),
            "x",
            "t",
            &SemanticMap::new(),
            KnowledgeRenderOptions {
                lang: ExportLang::Zh,
                context_files: false,
                source_inside_folder: false,
            },
        );
        let plain_readme = plain
            .files
            .iter()
            .find(|(name, _)| name == README_FILE)
            .map(|(_, content)| content.as_str())
            .unwrap();
        assert!(!plain_readme.contains("`schema.json`"));
    }
    #[test]
    fn source_line_never_prints_a_machine_path_outside_the_folder() {
        for label in [
            "E:/统一AI工具/gov/scratch/verify-006\\snapshot.json",
            "/srv/updates/snapshot.json",
            "\\server\\share\\snapshot.json",
            "../snapshot.json",
            "assets/snapshot.json",
            "snapshot.json",
        ] {
            for lang in [ExportLang::En, ExportLang::Zh] {
                let shown = source_display(label, lang, false);
                assert!(
                    !shown.contains('/') && !shown.contains('\\'),
                    "{label} must not leak a machine path: {shown}"
                );
                match lang {
                    ExportLang::En => {
                        assert!(shown.contains("database snapshot"), "{label}: {shown}");
                    }
                    ExportLang::Zh => {
                        assert!(shown.contains("数据库快照"), "{label}: {shown}");
                    }
                }
            }
        }
        assert_eq!(
            source_display("snapshot.json", ExportLang::Zh, false),
            "数据库快照（文件不在本文件夹内）"
        );
        assert_eq!(
            source_display("orders.db", ExportLang::En, false),
            "local database file (file not inside this folder)"
        );
        assert_eq!(
            source_display("一鸣生产库", ExportLang::Zh, false),
            "一鸣生产库"
        );
        assert_eq!(
            source_display("tables/snapshot.json", ExportLang::Zh, true),
            "tables/snapshot.json"
        );
        assert_eq!(
            source_display("E:/data/snapshot.json", ExportLang::Zh, true),
            "数据库快照（文件不在本文件夹内）"
        );
    }

    #[test]
    fn rendered_readme_and_navigation_describe_the_source_instead_of_a_path() {
        let catalog = sample_catalog();
        let counts = knowledge_counts(&catalog);
        let bundle = render_knowledge_with_options(
            &catalog,
            &gaps_markdown_with_lang(&counts, ExportLang::Zh),
            "E:/统一AI工具/gov/scratch/verify-006\\snapshot.json",
            "t",
            &SemanticMap::new(),
            KnowledgeRenderOptions {
                lang: ExportLang::Zh,
                context_files: true,
                source_inside_folder: false,
            },
        );
        for name in [README_FILE, NAVIGATION_FILE] {
            let text = bundle
                .files
                .iter()
                .find(|(file, _)| file == name)
                .map(|(_, content)| content.as_str())
                .unwrap();
            assert!(text.contains("数据库快照（文件不在本文件夹内）"), "{name}");
            assert!(!text.contains("verify-006"), "{name}");
        }
    }

    #[test]
    fn table_documents_carry_ddl_for_tables_and_skip_views() {
        let mut id = column("id", "BIGINT", false, Some("主键"));
        id.primary_key = true;
        let table_meta = table(
            "orders",
            "table",
            Some("订单"),
            vec![id, column("amount", "DECIMAL", true, Some("金额's 含税"))],
        );
        let zh = render_table_document(
            &table_meta,
            "tables/orders.md",
            &BTreeMap::new(),
            1,
            &SemanticMap::new(),
            ExportLang::Zh,
        );
        assert!(zh.contains("## 建表语句（DDL）"), "{zh}");
        assert!(zh.contains("```sql"), "{zh}");
        assert!(zh.contains("CREATE TABLE `orders` ("), "{zh}");
        assert!(zh.contains("`id` BIGINT NOT NULL COMMENT '主键'"), "{zh}");
        assert!(
            zh.contains("`amount` DECIMAL NULL COMMENT '金额''s 含税'"),
            "{zh}"
        );
        assert!(zh.contains("PRIMARY KEY (`id`)"), "{zh}");
        assert!(zh.contains(") COMMENT '订单';"), "{zh}");
        let en = render_table_document(
            &table_meta,
            "tables/orders.md",
            &BTreeMap::new(),
            1,
            &SemanticMap::new(),
            ExportLang::En,
        );
        assert!(en.contains("## DDL"), "{en}");
        assert!(en.contains("CREATE TABLE `orders` ("), "{en}");
        let view = table(
            "v_orders",
            "view",
            Some("订单视图"),
            vec![column("id", "BIGINT", true, Some("主键"))],
        );
        let view_doc = render_table_document(
            &view,
            "tables/v_orders.md",
            &BTreeMap::new(),
            1,
            &SemanticMap::new(),
            ExportLang::Zh,
        );
        assert!(!view_doc.contains("CREATE TABLE"), "{view_doc}");
        assert!(!view_doc.contains("```sql"), "{view_doc}");
    }
}
