use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_types::assets::UnrepresentableItem;
use dbcanon_types::{Catalog, ColumnMeta, DbCanonError, TableMeta};
use dbcanon_types::annotations::AnnotationSource;
use dbcanon_types::assets::SameNameField;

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

const MAX_DOCUMENT_STEM_BYTES: usize = 200;
const MAX_REPORTED_PROBLEMS: usize = 20;
const DICTIONARY_COMMENT_LIMIT: usize = 3;
const SEMANTIC_EMPTY: &str = "∅";
const SEMANTIC_COLUMN_TITLE: &str = "已确认口径";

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
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FieldSemantic {
    pub concept: Option<String>,
    pub concept_id: Option<String>,
    pub note: Option<String>,
}

pub type SemanticMap = BTreeMap<(String, String), FieldSemantic>;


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

fn assign_documents(catalog: &Catalog) -> (Vec<Option<String>>, Vec<UnrepresentableItem>) {
    let mut assigned: Vec<Option<String>> = Vec::new();
    let mut unrepresentable: Vec<UnrepresentableItem> = Vec::new();
    let mut used: BTreeSet<String> = BTreeSet::new();
    for table in sorted_tables(catalog) {
        let Some(stem) = encode_document_stem(&table.name) else {
            unrepresentable.push(UnrepresentableItem {
                kind: dbcanon_types::assets::UNREPRESENTABLE_TABLE.to_string(),
                subject: table.name.clone(),
                reason: "表名无法映射为安全文件名".to_string(),
            });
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
    (assigned, unrepresentable)
}

fn nullable_label(nullable: bool) -> &'static str {
    if nullable {
        "是"
    } else {
        "否"
    }
}

fn parse_nullable(raw: &str) -> Option<bool> {
    match raw.trim() {
        "是" => Some(true),
        "否" => Some(false),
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

fn column_key_text(column: &ColumnMeta) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if column.primary_key {
        parts.push("主键");
    }
    if column.unique {
        parts.push("唯一");
    }
    if parts.is_empty() {
        encode_cell(None)
    } else {
        escape_cell(&parts.join(","))
    }
}

fn comment_source_label(column: &ColumnMeta) -> String {
    match column
        .comment_source
        .as_deref()
        .and_then(AnnotationSource::from_code)
    {
        Some(source) => source.label_zh().to_string(),
        None => {
            if has_comment(column.comment.as_deref()) {
                "源库".to_string()
            } else {
                "无".to_string()
            }
        }
    }
}

fn parse_comment_source_label(label: &str) -> Option<String> {
    match label.trim() {
        "源库" => Some(AnnotationSource::SourceDb.as_str().to_string()),
        "人工" => Some(AnnotationSource::Human.as_str().to_string()),
        "AI建议" => Some(AnnotationSource::Ai.as_str().to_string()),
        _ => None,
    }
}

fn render_table_document(
    table: &TableMeta,
    document: &str,
    same_name_tables: &BTreeMap<String, usize>,
    table_occurrences: usize,
    semantics: &SemanticMap,
) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {}\n\n", escape_cell(&table.name)));
    out.push_str(&render_field_line("表名", &escape_cell(&table.name)));
    out.push('\n');
    out.push_str(&render_field_line("类型", &escape_cell(&table.kind)));
    out.push('\n');
    out.push_str(&render_field_line(
        "表注释",
        &encode_cell(table.comment.as_deref()),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "字段数",
        &table.columns.len().to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "同名表数",
        &table_occurrences.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "主键",
        &encode_cell(table_key_text(table, true).as_deref()),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "唯一键",
        &encode_cell(table_key_text(table, false).as_deref()),
    ));
    out.push('\n');
    out.push_str(&render_field_line("文档", document));
    out.push_str("\n\n");
    out.push_str(&render_row(&[
        "序号".to_string(),
        "字段名".to_string(),
        "数据类型".to_string(),
        "可空".to_string(),
        "字段注释".to_string(),
        "同名表数".to_string(),
        "键".to_string(),
        "注释来源".to_string(),
        "已确认口径".to_string(),
    ]));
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
            nullable_label(column.nullable).to_string(),
            encode_cell(column.comment.as_deref()),
            same_name,
            column_key_text(column),
            escape_cell(&comment_source_label(column)),
            semantic_cell(semantics.get(&(table.name.clone(), column.name.clone()))),
        ]));
        out.push('\n');
    }
    out
}

fn render_navigation(
    catalog: &Catalog,
    documents: &[Option<String>],
    counts: &KnowledgeCounts,
    source_label: &str,
    generated_at: &str,
) -> String {
    let mut out = String::from("# 数字资产导航\n\n");
    out.push_str(&render_field_line("来源", &escape_cell(source_label)));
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
        "已注释表",
        &counts.commented_tables.to_string(),
    ));
    out.push('\n');
    out.push_str(&render_field_line(
        "缺表注释",
        &counts.missing_table_comments.to_string(),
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
    out.push_str("\n\n## 表清单\n\n");
    out.push_str(&render_row(&[
        "表名".to_string(),
        "类型".to_string(),
        "字段数".to_string(),
        "表注释".to_string(),
        "文档".to_string(),
    ]));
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

pub fn same_name_fields(catalog: &Catalog) -> Vec<SameNameField> {
    let index = field_name_index(catalog);
    let mut types: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut comments: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for table in &catalog.tables {
        for column in &table.columns {
            types
                .entry(column.name.clone())
                .or_default()
                .insert(column.data_type.clone());
            if has_comment(column.comment.as_deref()) {
                comments
                    .entry(column.name.clone())
                    .or_default()
                    .insert(column.comment.clone().unwrap_or_default());
            }
        }
    }
    let mut entries: Vec<SameNameField> = index
        .into_iter()
        .map(|(name, tables)| SameNameField {
            table_count: tables.len(),
            data_types: types
                .get(&name)
                .map(|values| values.iter().cloned().collect())
                .unwrap_or_default(),
            comments: comments
                .get(&name)
                .map(|values| values.iter().cloned().collect())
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

fn dictionary_comment_text(values: &[String]) -> String {
    if values.len() > DICTIONARY_COMMENT_LIMIT {
        format!(
            "{} …等{}种",
            values[..DICTIONARY_COMMENT_LIMIT].join("；"),
            values.len()
        )
    } else {
        values.join("；")
    }
}
fn semantic_cell(entry: Option<&FieldSemantic>) -> String {
    let Some(entry) = entry else {
        return escape_cell(SEMANTIC_EMPTY);
    };
    let mut parts: Vec<String> = Vec::new();
    if let Some(concept) = entry.concept.as_deref() {
        if !concept.trim().is_empty() {
            parts.push(concept.to_string());
        }
    }
    if let Some(note) = entry.note.as_deref() {
        if !note.trim().is_empty() {
            parts.push(format!("备注：{}", note));
        }
    }
    if parts.is_empty() {
        return escape_cell(SEMANTIC_EMPTY);
    }
    encode_cell(Some(parts.join("；").as_str()))
}

fn dictionary_semantic_text(entry: &SameNameField, semantics: &SemanticMap) -> Option<String> {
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
    if parts.len() > DICTIONARY_COMMENT_LIMIT {
        Some(format!(
            "{} …等{}处",
            parts[..DICTIONARY_COMMENT_LIMIT].join("；"),
            parts.len()
        ))
    } else {
        Some(parts.join("；"))
    }
}


pub fn render_dictionary_csv(entries: &[SameNameField]) -> String {
    let header = ["字段名", "出现表数", "数据类型", "注释", "涉及表"];
    let cells: Vec<Vec<String>> = entries
        .iter()
        .map(|entry| {
            vec![
                entry.column.clone(),
                entry.table_count.to_string(),
                entry.data_types.join(", "),
                entry.comments.join("；"),
                entry.tables.join(", "),
            ]
        })
        .collect();
    crate::csv::render_csv(&header, &cells)
}

fn render_dictionary(catalog: &Catalog, counts: &KnowledgeCounts, semantics: &SemanticMap) -> String {
    let entries = same_name_fields(catalog);
    let with_semantics = !semantics.is_empty();
    let mut out = String::from("# 字段字典\n\n");
    out.push_str(&render_field_line("字段总数", &counts.fields.to_string()));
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
    out.push_str("\n\n出现表数大于 1 的行即同名跨表字段；字段名按大小写敏感比较。\n\n");
    let mut header = vec![
        "字段名".to_string(),
        "出现表数".to_string(),
        "数据类型".to_string(),
        "注释".to_string(),
        "涉及表".to_string(),
    ];
    if with_semantics {
        header.push(SEMANTIC_COLUMN_TITLE.to_string());
    }
    out.push_str(&render_row(&header));
    out.push('\n');
    out.push_str(&render_separator(header.len()));
    out.push('\n');
    for entry in &entries {
        let comment_text = dictionary_comment_text(&entry.comments);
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
            cells.push(encode_cell(dictionary_semantic_text(entry, semantics).as_deref()));
        }
        out.push_str(&render_row(&cells));
        out.push('\n');
    }
    out
}

fn render_readme(
    counts: &KnowledgeCounts,
    source_label: &str,
    generated_at: &str,
    unrepresentable: &[UnrepresentableItem],
    with_semantics: bool,
) -> String {
    let mut out = String::from("# 数字资产知识库\n\n");
    out.push_str("本目录是 gov 一键生成的 Markdown 知识库，供人和 AI 直接阅读、检索与导入。\n\n");
    out.push_str(&render_field_line("来源", &escape_cell(source_label)));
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
    out.push_str("\n## 约定\n\n");
    out.push_str("- 只含结构元数据，不含任何业务行、不含连接凭据。\n");
    out.push_str("- 排序确定：对象按表名升序，字段按表内原始序号。\n");
    out.push_str(
        "- 单元格转义：`\\|` 表示竖线，`\\n` 表示换行，`\\s` 表示单元格首尾空格，`∅` 表示无值。\n",
    );
    out.push_str("- `tables/*.md` 是字段真相；`dictionary.md` 与 `NAVIGATION.md` 的计数由同一份数据生成，导入时会校验。\n");
    out.push_str("- 视图 SQL、存储过程与列画像不在本知识库内，导入后需要重新扫描。\n");
    if with_semantics {
        out.push_str(
            "- `dictionary.md` 与 `tables/*.md` 的「已确认口径」列来自语义治理结果，未确认的字段显示 ∅。\n",
        );
    }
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
    render_knowledge_with_semantics(
        catalog,
        gaps_markdown,
        source_label,
        generated_at,
        &SemanticMap::new(),
    )
}

pub fn render_knowledge_with_semantics(
    catalog: &Catalog,
    gaps_markdown: &str,
    source_label: &str,
    generated_at: &str,
    semantics: &SemanticMap,
) -> KnowledgeBundle {
    let counts = knowledge_counts(catalog);
    let (documents, unrepresentable) = assign_documents(catalog);
    let same_name_tables: BTreeMap<String, usize> = field_name_index(catalog)
        .into_iter()
        .map(|(name, tables)| (name, tables.len()))
        .collect();
    let table_occurrences = table_name_counts(catalog);
    let mut files: Vec<(String, String)> = Vec::new();
    files.push((
        README_FILE.to_string(),
        render_readme(
            &counts,
            source_label,
            generated_at,
            &unrepresentable,
            !semantics.is_empty(),
        ),
    ));
    files.push((
        NAVIGATION_FILE.to_string(),
        render_navigation(catalog, &documents, &counts, source_label, generated_at),
    ));
    files.push((
        DICTIONARY_FILE.to_string(),
        render_dictionary(catalog, &counts, semantics),
    ));
    files.push((GAPS_FILE.to_string(), gaps_markdown.to_string()));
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
            ),
        ));
    }
    let mut notes = Vec::new();
    if !unrepresentable.is_empty() {
        notes.push(format!(
            "{} 个对象未能写入知识库，已记入 manifest.unrepresentable",
            unrepresentable.len()
        ));
    }
    if !semantics.is_empty() {
        notes.push(format!(
            "{} 个字段带上已确认口径",
            semantics.len()
        ));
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
        problems.push(format!("缺少文件：{name}"));
        return None;
    }
    match fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(error) => {
            problems.push(format!("读取失败：{name}：{error}"));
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

fn declared_count(
    values: &BTreeMap<String, String>,
    key: &str,
    problems: &mut Vec<String>,
) -> Option<usize> {
    match values.get(key) {
        None => {
            problems.push(format!("缺少计数字段：{key}"));
            None
        }
        Some(raw) => match raw.trim().parse::<usize>() {
            Ok(value) => Some(value),
            Err(_) => {
                problems.push(format!("计数字段不是非负整数：{key}={raw}"));
                None
            }
        },
    }
}

fn data_rows(text: &str, header_first_cell: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut seen_header = false;
    for line in text.lines() {
        let cells = split_row(line);
        if cells.is_empty() || is_separator_row(line) {
            continue;
        }
        if !seen_header {
            if cells.first().map(String::as_str) == Some(header_first_cell) {
                seen_header = true;
            }
            continue;
        }
        rows.push(cells);
    }
    rows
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
    let name = match values.get("表名").map(|raw| decode_cell(raw)) {
        Some(Some(name)) => name,
        _ => {
            problems.push(format!("{document}：缺少可解析的表名"));
            return None;
        }
    };
    if name != expected_name {
        problems.push(format!(
            "{document}：表名 {name} 与导航中的 {expected_name} 不一致"
        ));
    }
    let kind = match values.get("类型").map(|raw| decode_cell(raw)) {
        Some(Some(kind)) => kind,
        _ => {
            problems.push(format!("{document}：缺少可解析的类型"));
            return None;
        }
    };
    if kind != expected_kind {
        problems.push(format!(
            "{document}：类型 {kind} 与导航中的 {expected_kind} 不一致"
        ));
    }
    let comment = values.get("表注释").and_then(|raw| decode_cell(raw));
    if comment.as_deref() != expected_comment {
        problems.push(format!("{document}：表注释与导航不一致"));
    }
    let declared = values
        .get("字段数")
        .and_then(|raw| raw.trim().parse::<usize>().ok());
    if declared != Some(expected_columns) {
        problems.push(format!(
            "{document}：字段数 {:?} 与导航中的 {expected_columns} 不一致",
            declared
        ));
    }
    let rows = data_rows(text, "序号");
    if rows.len() != expected_columns {
        problems.push(format!(
            "{document}：解析到 {} 个字段，导航声明 {expected_columns} 个",
            rows.len()
        ));
    }
    let mut columns = Vec::with_capacity(rows.len());
    for (index, cells) in rows.iter().enumerate() {
        if cells.len() < 6 {
            problems.push(format!("{document}：第 {} 行字段列数不足", index + 1));
            continue;
        }
        let ordinal = cells[0].trim().parse::<usize>().ok();
        if ordinal != Some(index + 1) {
            problems.push(format!(
                "{document}：第 {} 行序号 {:?} 不连续",
                index + 1,
                cells[0]
            ));
        }
        let Some(column_name) = decode_cell(&cells[1]) else {
            problems.push(format!("{document}：第 {} 行字段名为空标记", index + 1));
            continue;
        };
        let Some(nullable) = parse_nullable(&cells[3]) else {
            problems.push(format!(
                "{document}：第 {} 行可空值 {:?} 不是 是/否",
                index + 1,
                cells[3]
            ));
            continue;
        };
        if cells[5].trim().parse::<usize>().is_err() {
            problems.push(format!(
                "{document}：第 {} 行同名表数 {:?} 不是整数",
                index + 1,
                cells[5]
            ));
        }
        let key_text = cells
            .get(6)
            .map(|cell| decode_cell(cell).unwrap_or_default())
            .unwrap_or_default();
        let primary_key = key_text.contains("主键");
        let unique = key_text.contains("唯一");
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
    let mut message = format!("知识库校验失败，共 {total} 个问题：");
    for problem in problems.iter().take(MAX_REPORTED_PROBLEMS) {
        message.push_str("\n  - ");
        message.push_str(problem);
    }
    if total > MAX_REPORTED_PROBLEMS {
        message.push_str(&format!(
            "\n  - …另有 {} 个问题",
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
    let declared_objects = declared_count(&navigation_values, "对象", &mut problems);
    let declared_tables = declared_count(&navigation_values, "表", &mut problems);
    let declared_views = declared_count(&navigation_values, "视图", &mut problems);
    let declared_fields = declared_count(&navigation_values, "字段", &mut problems);
    let declared_commented_fields = declared_count(&navigation_values, "已注释字段", &mut problems);
    let declared_missing_fields = declared_count(&navigation_values, "缺注释字段", &mut problems);
    let declared_commented_tables = declared_count(&navigation_values, "已注释表", &mut problems);
    let declared_missing_tables = declared_count(&navigation_values, "缺表注释", &mut problems);
    let declared_distinct = declared_count(&navigation_values, "字段名去重", &mut problems);
    let declared_cross = declared_count(&navigation_values, "同名跨表字段名", &mut problems);

    let rows = data_rows(&navigation, "表名");
    if Some(rows.len()) != declared_objects {
        problems.push(format!(
            "导航表清单有 {} 行，与声明的对象数 {:?} 不一致",
            rows.len(),
            declared_objects
        ));
    }

    let mut tables: Vec<TableMeta> = Vec::with_capacity(rows.len());
    let mut referenced: BTreeSet<String> = BTreeSet::new();
    for (index, cells) in rows.iter().enumerate() {
        if cells.len() < 5 {
            problems.push(format!("导航第 {} 行列数不足", index + 1));
            continue;
        }
        let Some(name) = decode_cell(&cells[0]) else {
            problems.push(format!("导航第 {} 行表名为空标记", index + 1));
            continue;
        };
        let kind = decode_cell(&cells[1]).unwrap_or_default();
        let columns = match cells[2].trim().parse::<usize>() {
            Ok(value) => value,
            Err(_) => {
                problems.push(format!("导航第 {} 行字段数不是整数", index + 1));
                continue;
            }
        };
        let comment = decode_cell(&cells[3]);
        let document = cells[4].trim().to_string();
        if !document.starts_with(&format!("{TABLES_DIR}/")) || document.contains("..") {
            problems.push(format!("导航第 {} 行文档路径非法：{document}", index + 1));
            continue;
        }
        if !referenced.insert(document.clone()) {
            problems.push(format!("导航重复引用文档：{document}"));
            continue;
        }
        let path: PathBuf = directory.join(&document);
        if !path.is_file() {
            problems.push(format!("缺少表文档：{document}"));
            continue;
        }
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                problems.push(format!("读取失败：{document}：{error}"));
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
                problems.push(format!("表文档未被导航引用：{relative}"));
            }
        }
    } else {
        problems.push(format!("缺少目录：{TABLES_DIR}"));
    }

    let catalog = Catalog { tables };
    let counts = knowledge_counts(&catalog);
    let checks: [(&str, Option<usize>, usize); 10] = [
        ("对象", declared_objects, counts.objects),
        ("表", declared_tables, counts.tables),
        ("视图", declared_views, counts.views),
        ("字段", declared_fields, counts.fields),
        (
            "已注释字段",
            declared_commented_fields,
            counts.commented_fields,
        ),
        (
            "缺注释字段",
            declared_missing_fields,
            counts.missing_field_comments,
        ),
        (
            "已注释表",
            declared_commented_tables,
            counts.commented_tables,
        ),
        (
            "缺表注释",
            declared_missing_tables,
            counts.missing_table_comments,
        ),
        ("字段名去重", declared_distinct, counts.distinct_field_names),
        (
            "同名跨表字段名",
            declared_cross,
            counts.cross_table_field_names,
        ),
    ];
    for (key, declared, actual) in checks {
        if let Some(declared) = declared {
            if declared != actual {
                problems.push(format!("导航声明 {key}={declared}，实际 {actual}"));
            }
        }
    }

    let dictionary_values = field_lines(&dictionary);
    let dictionary_fields = declared_count(&dictionary_values, "字段总数", &mut problems);
    let dictionary_distinct = declared_count(&dictionary_values, "字段名去重", &mut problems);
    let dictionary_cross = declared_count(&dictionary_values, "同名跨表字段名", &mut problems);
    for (key, declared, actual) in [
        ("字段总数", dictionary_fields, counts.fields),
        (
            "字段名去重",
            dictionary_distinct,
            counts.distinct_field_names,
        ),
        (
            "同名跨表字段名",
            dictionary_cross,
            counts.cross_table_field_names,
        ),
    ] {
        if let Some(declared) = declared {
            if declared != actual {
                problems.push(format!("字典声明 {key}={declared}，实际 {actual}"));
            }
        }
    }
    let dictionary_rows = data_rows(&dictionary, "字段名");
    if dictionary_rows.len() != counts.distinct_field_names {
        problems.push(format!(
            "字典有 {} 行，与字段名去重数 {} 不一致",
            dictionary_rows.len(),
            counts.distinct_field_names
        ));
    }

    let gaps_values = field_lines(&gaps);
    for key in [
        "可行动缺口总数",
        "待复核候选总数",
        "缺表注释",
        "缺字段注释",
        "同名跨表字段名",
    ] {
        if declared_count(&gaps_values, key, &mut problems).is_none() {
            continue;
        }
    }
    if let Some(declared) = declared_count(&gaps_values, "缺表注释", &mut problems) {
        if declared != counts.missing_table_comments {
            problems.push(format!(
                "缺口声明 缺表注释={declared}，实际 {}",
                counts.missing_table_comments
            ));
        }
    }
    if let Some(declared) = declared_count(&gaps_values, "缺字段注释", &mut problems) {
        if declared != counts.missing_field_comments {
            problems.push(format!(
                "缺口声明 缺字段注释={declared}，实际 {}",
                counts.missing_field_comments
            ));
        }
    }
    if let Some(declared) = declared_count(&gaps_values, "同名跨表字段名", &mut problems) {
        if declared != counts.cross_table_field_names {
            problems.push(format!(
                "缺口声明 同名跨表字段名={declared}，实际 {}",
                counts.cross_table_field_names
            ));
        }
    }

    if !problems.is_empty() {
        return Err(fail(problems));
    }

    Ok(ParsedKnowledge {
        catalog,
        counts,
        unrepresentable: Vec::new(),
        notes: vec![
            "知识库不携带视图 SQL、存储过程与列画像，导入后指标与画像需要重新扫描".to_string(),
        ],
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
            comment_source: if comment.map(|value| !value.trim().is_empty()).unwrap_or(false) {
                Some(dbcanon_types::annotations::COMMENT_SOURCE_DB.to_string())
            } else {
                None
            },
        }
    }

    fn sample_catalog() -> Catalog {
        Catalog {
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
            "gov-knowledge-{label}-{}-{nanos}",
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

    fn gaps_markdown(counts: &KnowledgeCounts) -> String {
        let mut out = String::from("# 数据缺口\n\n");
        out.push_str(&render_field_line("可行动缺口总数", "0"));
        out.push('\n');
        out.push_str(&render_field_line("待复核候选总数", "0"));
        out.push('\n');
        out.push_str(&render_field_line(
            "缺表注释",
            &counts.missing_table_comments.to_string(),
        ));
        out.push('\n');
        out.push_str(&render_field_line(
            "缺字段注释",
            &counts.missing_field_comments.to_string(),
        ));
        out.push('\n');
        out.push_str(&render_field_line(
            "同名跨表字段名",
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
        assert_eq!(encode_document_stem("CUSTOMERS").as_deref(), Some("CUSTOMERS"));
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
    fn rendering_then_parsing_restores_the_catalog() {
        let catalog = sample_catalog();
        let counts = knowledge_counts(&catalog);
        let bundle = render_knowledge(
            &catalog,
            &gaps_markdown(&counts),
            "snapshot.json",
            "2026-12-09T00:00:00Z",
        );
        let directory = temp_dir("roundtrip");
        write_bundle(&directory, &bundle);
        let parsed = parse_knowledge(&directory).unwrap();
        let mut expected = catalog.clone();
        expected
            .tables
            .sort_by(|left, right| left.name.cmp(&right.name));
        assert_eq!(parsed.catalog, expected);
        assert_eq!(parsed.counts, counts);
        assert!(parsed.unrepresentable.is_empty());
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn every_object_gets_its_own_document_even_with_colliding_names() {
        let catalog = Catalog {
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
        let bundle = render_knowledge(&catalog, &gaps_markdown(&counts), "x", "t");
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
        let bundle = render_knowledge(&catalog, &gaps_markdown(&counts), "x", "t");
        let directory = temp_dir("missing");
        write_bundle(&directory, &bundle);
        fs::remove_file(directory.join("tables/orders.md")).unwrap();
        let error = parse_knowledge(&directory).unwrap_err().to_string();
        assert!(error.contains("缺少表文档"), "{error}");
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_missing_top_level_file_is_reported() {
        let catalog = sample_catalog();
        let counts = knowledge_counts(&catalog);
        let bundle = render_knowledge(&catalog, &gaps_markdown(&counts), "x", "t");
        let directory = temp_dir("missing-top");
        write_bundle(&directory, &bundle);
        fs::remove_file(directory.join(DICTIONARY_FILE)).unwrap();
        let error = parse_knowledge(&directory).unwrap_err().to_string();
        assert!(error.contains("缺少文件"), "{error}");
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_count_drift_between_navigation_and_tables_is_reported() {
        let catalog = sample_catalog();
        let counts = knowledge_counts(&catalog);
        let bundle = render_knowledge(&catalog, &gaps_markdown(&counts), "x", "t");
        let directory = temp_dir("drift");
        write_bundle(&directory, &bundle);
        let navigation = fs::read_to_string(directory.join(NAVIGATION_FILE)).unwrap();
        let drifted = navigation.replace("- 字段: 6", "- 字段: 7");
        fs::write(directory.join(NAVIGATION_FILE), drifted).unwrap();
        let error = parse_knowledge(&directory).unwrap_err().to_string();
        assert!(error.contains("导航声明 字段=7"), "{error}");
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn an_unreferenced_table_document_is_reported() {
        let catalog = sample_catalog();
        let counts = knowledge_counts(&catalog);
        let bundle = render_knowledge(&catalog, &gaps_markdown(&counts), "x", "t");
        let directory = temp_dir("extra");
        write_bundle(&directory, &bundle);
        fs::write(directory.join("tables/stray.md"), "# stray\n").unwrap();
        let error = parse_knowledge(&directory).unwrap_err().to_string();
        assert!(error.contains("未被导航引用"), "{error}");
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_field_count_drift_inside_a_table_document_is_reported() {
        let catalog = sample_catalog();
        let counts = knowledge_counts(&catalog);
        let bundle = render_knowledge(&catalog, &gaps_markdown(&counts), "x", "t");
        let directory = temp_dir("field-drift");
        write_bundle(&directory, &bundle);
        let path = directory.join("tables/orders.md");
        let text = fs::read_to_string(&path).unwrap();
        let broken = text.replace("- 字段数: 3", "- 字段数: 2");
        fs::write(&path, broken).unwrap();
        let error = parse_knowledge(&directory).unwrap_err().to_string();
        assert!(error.contains("字段数"), "{error}");
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn unrepresentable_objects_are_listed_instead_of_silently_dropped() {
        let catalog = Catalog {
            tables: vec![
                table("", "table", None, vec![column("id", "INT", false, None)]),
                table("ok", "table", None, vec![column("id", "INT", false, None)]),
            ],
        };
        let counts = knowledge_counts(&catalog);
        let bundle = render_knowledge(&catalog, &gaps_markdown(&counts), "x", "t");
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
    fn table_document_round_trips_primary_key_and_unique_metadata() {
        use dbcanon_types::annotations::COMMENT_SOURCE_DB;
        let catalog = Catalog {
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
                        comment_source: Some(COMMENT_SOURCE_DB.to_string()),
                    },
                ],
            )],
        };
        let counts = knowledge_counts(&catalog);
        let bundle = render_knowledge(&catalog, &gaps_markdown(&counts), "x", "t");
        let directory = temp_dir("pk-roundtrip");
        write_bundle(&directory, &bundle);
        let parsed = parse_knowledge(&directory).unwrap();
        let orders = parsed
            .catalog
            .tables
            .iter()
            .find(|table| table.name == "orders")
            .unwrap();
        let id = orders.columns.iter().find(|column| column.name == "id").unwrap();
        let code = orders
            .columns
            .iter()
            .find(|column| column.name == "code")
            .unwrap();
        assert!(id.primary_key);
        assert!(!id.unique);
        assert!(code.unique);
        assert!(!code.primary_key);
        assert_eq!(id.comment_source.as_deref(), Some(COMMENT_SOURCE_DB));
        fs::remove_dir_all(&directory).unwrap();
    }
}
