use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use dbcanon_types::annotations::{
    AnnotationEntry, AnnotationReportRow, AnnotationSource, ResolvedComment,
};
use dbcanon_types::{Catalog, DbCanonError};
use serde::Deserialize;
use serde_yaml::{Mapping, Value};

#[derive(Debug, Clone, Default, Deserialize)]
struct RawAnnotationFile {
    #[serde(default)]
    tables: BTreeMap<String, RawTableAnnotation>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawTableAnnotation {
    #[serde(default)]
    comment: Option<String>,
    #[serde(default = "default_source")]
    source: AnnotationSource,
    #[serde(default)]
    confidence: Option<f32>,
    #[serde(default)]
    confirmed: Option<bool>,
    #[serde(default)]
    updated_at: Option<String>,
    #[serde(default)]
    updated_by: Option<String>,
    #[serde(default)]
    columns: BTreeMap<String, RawColumnAnnotation>,
}

impl Default for RawTableAnnotation {
    fn default() -> Self {
        Self {
            comment: None,
            source: default_source(),
            confidence: None,
            confirmed: None,
            updated_at: None,
            updated_by: None,
            columns: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct RawColumnAnnotation {
    #[serde(default)]
    comment: Option<String>,
    #[serde(default = "default_source")]
    source: AnnotationSource,
    #[serde(default)]
    confidence: Option<f32>,
    #[serde(default)]
    confirmed: Option<bool>,
    #[serde(default)]
    updated_at: Option<String>,
    #[serde(default)]
    updated_by: Option<String>,
}

impl Default for RawColumnAnnotation {
    fn default() -> Self {
        Self {
            comment: None,
            source: default_source(),
            confidence: None,
            confirmed: None,
            updated_at: None,
            updated_by: None,
        }
    }
}

fn default_source() -> AnnotationSource {
    AnnotationSource::Human
}

fn default_confirmed(source: AnnotationSource, declared: Option<bool>) -> bool {
    match declared {
        Some(value) => value,
        None => source == AnnotationSource::Human,
    }
}

fn has_text(comment: Option<&str>) -> bool {
    comment
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false)
}

pub fn parse_annotations(text: &str) -> Result<Vec<AnnotationEntry>, DbCanonError> {
    let raw: RawAnnotationFile = serde_yaml::from_str(text)
        .map_err(|error| DbCanonError::Parse(format!("annotations parse failed: {error}")))?;
    let mut entries = Vec::new();
    for (table, annotation) in raw.tables {
        if has_text(annotation.comment.as_deref()) {
            entries.push(AnnotationEntry {
                table: table.clone(),
                column: None,
                comment: annotation.comment.clone(),
                source: annotation.source,
                confidence: annotation.confidence,
                confirmed: default_confirmed(annotation.source, annotation.confirmed),
                updated_at: annotation.updated_at.clone(),
                updated_by: annotation.updated_by.clone(),
            });
        }
        for (column, column_annotation) in annotation.columns {
            if !has_text(column_annotation.comment.as_deref()) {
                continue;
            }
            entries.push(AnnotationEntry {
                table: table.clone(),
                column: Some(column),
                comment: column_annotation.comment,
                source: column_annotation.source,
                confidence: column_annotation.confidence,
                confirmed: default_confirmed(column_annotation.source, column_annotation.confirmed),
                updated_at: column_annotation.updated_at,
                updated_by: column_annotation.updated_by,
            });
        }
    }
    Ok(entries)
}

pub fn resolve_field(
    source_comment: Option<&str>,
    human: Option<&AnnotationEntry>,
    ai: Option<&AnnotationEntry>,
) -> ResolvedComment {
    if has_text(source_comment) {
        return ResolvedComment {
            comment: source_comment.map(str::to_string),
            source: Some(AnnotationSource::SourceDb),
            confidence: None,
            confirmed: true,
        };
    }
    if let Some(entry) = human {
        if has_text(entry.comment.as_deref()) {
            return ResolvedComment {
                comment: entry.comment.clone(),
                source: Some(AnnotationSource::Human),
                confidence: None,
                confirmed: entry.confirmed,
            };
        }
    }
    if let Some(entry) = ai {
        if has_text(entry.comment.as_deref()) {
            return ResolvedComment {
                comment: entry.comment.clone(),
                source: Some(AnnotationSource::Ai),
                confidence: entry.confidence,
                confirmed: false,
            };
        }
    }
    ResolvedComment::empty()
}

type Key = (String, String);

struct AnnotationBuckets {
    human_fields: BTreeMap<Key, AnnotationEntry>,
    ai_fields: BTreeMap<Key, AnnotationEntry>,
    human_tables: BTreeMap<String, AnnotationEntry>,
    ai_tables: BTreeMap<String, AnnotationEntry>,
}

fn collect_entries(entries: &[AnnotationEntry]) -> AnnotationBuckets {
    let mut human_fields: BTreeMap<Key, AnnotationEntry> = BTreeMap::new();
    let mut ai_fields: BTreeMap<Key, AnnotationEntry> = BTreeMap::new();
    let mut human_tables: BTreeMap<String, AnnotationEntry> = BTreeMap::new();
    let mut ai_tables: BTreeMap<String, AnnotationEntry> = BTreeMap::new();
    for entry in entries {
        match (&entry.column, entry.source) {
            (Some(column), AnnotationSource::Human) => {
                human_fields.insert((entry.table.clone(), column.clone()), entry.clone());
            }
            (Some(column), AnnotationSource::Ai) => {
                ai_fields.insert((entry.table.clone(), column.clone()), entry.clone());
            }
            (None, AnnotationSource::Human) => {
                human_tables.insert(entry.table.clone(), entry.clone());
            }
            (None, AnnotationSource::Ai) => {
                ai_tables.insert(entry.table.clone(), entry.clone());
            }
            (_, AnnotationSource::SourceDb) => {}
        }
    }
    AnnotationBuckets {
        human_fields,
        ai_fields,
        human_tables,
        ai_tables,
    }
}

pub fn apply_annotations(catalog: &Catalog, entries: &[AnnotationEntry]) -> Catalog {
    let buckets = collect_entries(entries);
    let mut enriched = catalog.clone();
    for table in &mut enriched.tables {
        let human_table = buckets.human_tables.get(&table.name);
        let ai_table = buckets.ai_tables.get(&table.name);
        let resolved_table = resolve_field(table.comment.as_deref(), human_table, ai_table);
        if resolved_table.has_comment() {
            table.comment = resolved_table.comment.clone();
        }
        for column in &mut table.columns {
            let key = (table.name.clone(), column.name.clone());
            let resolved = resolve_field(
                column.comment.as_deref(),
                buckets.human_fields.get(&key),
                buckets.ai_fields.get(&key),
            );
            if resolved.has_comment() {
                column.comment = resolved.comment.clone();
            }
            column.comment_source = resolved.source.map(|source| source.as_str().to_string());
        }
    }
    enriched
}

pub fn annotation_report(
    catalog: &Catalog,
    entries: &[AnnotationEntry],
) -> Vec<AnnotationReportRow> {
    let buckets = collect_entries(entries);
    let mut rows = Vec::new();
    for table in &catalog.tables {
        let human_table = buckets.human_tables.get(&table.name);
        let ai_table = buckets.ai_tables.get(&table.name);
        let resolved_table = resolve_field(table.comment.as_deref(), human_table, ai_table);
        if resolved_table.has_comment() {
            rows.push(report_row(&table.name, None, resolved_table));
        }
        for column in &table.columns {
            let key = (table.name.clone(), column.name.clone());
            let resolved = resolve_field(
                column.comment.as_deref(),
                buckets.human_fields.get(&key),
                buckets.ai_fields.get(&key),
            );
            if resolved.has_comment() {
                rows.push(report_row(&table.name, Some(column.name.clone()), resolved));
            }
        }
    }
    rows
}

fn report_row(
    table: &str,
    column: Option<String>,
    resolved: ResolvedComment,
) -> AnnotationReportRow {
    AnnotationReportRow {
        table: table.to_string(),
        column,
        comment: resolved.comment,
        source: resolved.source.map(|source| source.as_str().to_string()),
        source_label: resolved.source.map(|source| source.label_zh().to_string()),
        confidence: resolved.confidence,
        confirmed: resolved.confirmed,
    }
}

pub fn render_annotation_report_markdown(rows: &[AnnotationReportRow]) -> String {
    let mut out = String::from("# 注释解析报告\n\n");
    out.push_str(&format!(
        "共解析 {} 条有效注释（源库保留 + 人工确认 + AI 建议）。\n\n",
        rows.len()
    ));
    out.push_str("| 表 | 字段 | 注释 | 来源 | 置信度 | 已确认 |\n");
    out.push_str("| --- | --- | --- | --- | --- | --- |\n");
    for row in rows {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} |\n",
            row.table,
            row.column.clone().unwrap_or_else(|| "(表)".to_string()),
            row.comment.clone().unwrap_or_default(),
            row.source_label.clone().unwrap_or_else(|| "无".to_string()),
            row.confidence
                .map(|value| format!("{value:.2}"))
                .unwrap_or_default(),
            if row.confirmed { "是" } else { "待确认" },
        ));
    }
    out
}

pub fn load_annotations(path: &std::path::Path) -> Result<Vec<AnnotationEntry>, DbCanonError> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        DbCanonError::Io(format!(
            "annotations file not found: {}: {error}",
            path.display()
        ))
    })?;
    parse_annotations(&text)
}

pub fn load_annotations_if_present(
    path: &std::path::Path,
) -> Result<Vec<AnnotationEntry>, DbCanonError> {
    if path.is_file() {
        load_annotations(path)
    } else {
        Ok(Vec::new())
    }
}

fn read_annotation_root(path: &Path) -> Result<Mapping, DbCanonError> {
    if !path.is_file() {
        return Ok(Mapping::new());
    }
    let text = fs::read_to_string(path).map_err(|error| {
        DbCanonError::Io(format!(
            "annotations read failed: {}: {error}",
            path.display()
        ))
    })?;
    if text.trim().is_empty() {
        return Ok(Mapping::new());
    }
    let value: Value = serde_yaml::from_str(&text)
        .map_err(|error| DbCanonError::Parse(format!("annotations parse failed: {error}")))?;
    match value {
        Value::Null => Ok(Mapping::new()),
        Value::Mapping(map) => Ok(map),
        _ => Err(DbCanonError::Parse(
            "annotations root must be a mapping".to_string(),
        )),
    }
}

fn take_mapping(parent: &mut Mapping, key: &str) -> Result<Mapping, DbCanonError> {
    match parent.remove(Value::String(key.to_string())) {
        Some(Value::Mapping(map)) => Ok(map),
        Some(Value::Null) | None => Ok(Mapping::new()),
        Some(_) => Err(DbCanonError::Parse(format!(
            "annotations entry {key} must be a mapping"
        ))),
    }
}

fn put_mapping(parent: &mut Mapping, key: &str, value: Mapping) {
    if value.is_empty() {
        parent.remove(Value::String(key.to_string()));
    } else {
        parent.insert(Value::String(key.to_string()), Value::Mapping(value));
    }
}

fn write_annotation_root(path: &Path, root: Mapping) -> Result<(), DbCanonError> {
    let text = if root.is_empty() {
        "tables: {}\n".to_string()
    } else {
        let value = Value::Mapping(root);
        let mut rendered = serde_yaml::to_string(&value).map_err(|error| {
            DbCanonError::Parse(format!("annotations serialize failed: {error}"))
        })?;
        if !rendered.ends_with('\n') {
            rendered.push('\n');
        }
        rendered
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| DbCanonError::Io(format!("annotations mkdir failed: {error}")))?;
    }
    let temp = path.with_extension("yaml.tmp");
    fs::write(&temp, text)
        .map_err(|error| DbCanonError::Io(format!("annotations write failed: {error}")))?;
    fs::rename(&temp, path).map_err(|error| {
        let _ = fs::remove_file(&temp);
        DbCanonError::Io(format!("annotations replace failed: {error}"))
    })
}

pub fn set_human_annotation(
    path: &Path,
    table: &str,
    column: &str,
    comment: Option<&str>,
) -> Result<Option<String>, DbCanonError> {
    set_human_annotation_with_meta(path, table, column, comment, None, None)
}

pub fn set_human_annotation_with_meta(
    path: &Path,
    table: &str,
    column: &str,
    comment: Option<&str>,
    updated_at: Option<&str>,
    updated_by: Option<&str>,
) -> Result<Option<String>, DbCanonError> {
    let table_key = table.trim();
    let column_key = column.trim();
    if table_key.is_empty() || column_key.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "table and column are required".to_string(),
        ));
    }
    let text = comment.map(str::trim).unwrap_or_default();
    let mut root = read_annotation_root(path)?;
    let mut tables = take_mapping(&mut root, "tables")?;
    let mut table_entry = take_mapping(&mut tables, table_key)?;
    let mut columns = take_mapping(&mut table_entry, "columns")?;
    if text.is_empty() {
        columns.remove(Value::String(column_key.to_string()));
    } else {
        let mut entry = Mapping::new();
        entry.insert(
            Value::String("comment".to_string()),
            Value::String(text.to_string()),
        );
        entry.insert(
            Value::String("source".to_string()),
            Value::String(AnnotationSource::Human.as_str().to_string()),
        );
        entry.insert(Value::String("confirmed".to_string()), Value::Bool(true));
        if let Some(at) = updated_at.map(str::trim).filter(|s| !s.is_empty()) {
            entry.insert(
                Value::String("updated_at".to_string()),
                Value::String(at.to_string()),
            );
        }
        if let Some(by) = updated_by.map(str::trim).filter(|s| !s.is_empty()) {
            entry.insert(
                Value::String("updated_by".to_string()),
                Value::String(by.to_string()),
            );
        }
        columns.insert(Value::String(column_key.to_string()), Value::Mapping(entry));
    }
    put_mapping(&mut table_entry, "columns", columns);
    put_mapping(&mut tables, table_key, table_entry);
    put_mapping(&mut root, "tables", tables);
    write_annotation_root(path, root)?;
    Ok(if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::annotations::{COMMENT_SOURCE_AI, COMMENT_SOURCE_DB, COMMENT_SOURCE_HUMAN};
    use dbcanon_types::{ColumnMeta, TableMeta};

    fn catalog() -> Catalog {
        Catalog {
            foreign_keys: Default::default(),
            tables: vec![TableMeta {
                name: "orders".to_string(),
                kind: "table".to_string(),
                comment: None,
                columns: vec![
                    ColumnMeta {
                        name: "id".to_string(),
                        data_type: "BIGINT".to_string(),
                        nullable: false,
                        comment: Some("源库主键".to_string()),
                        primary_key: true,
                        unique: false,
                        comment_source: None,
                    },
                    ColumnMeta {
                        name: "amount".to_string(),
                        data_type: "DECIMAL".to_string(),
                        nullable: true,
                        comment: None,
                        primary_key: false,
                        unique: false,
                        comment_source: None,
                    },
                    ColumnMeta {
                        name: "note".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        comment: None,
                        primary_key: false,
                        unique: false,
                        comment_source: None,
                    },
                ],
            }],
        }
    }

    fn entry(
        table: &str,
        column: Option<&str>,
        comment: &str,
        source: AnnotationSource,
    ) -> AnnotationEntry {
        AnnotationEntry {
            table: table.to_string(),
            column: column.map(str::to_string),
            comment: Some(comment.to_string()),
            source,
            confidence: if source == AnnotationSource::Ai {
                Some(0.6)
            } else {
                None
            },
            confirmed: source == AnnotationSource::Human,
            updated_at: None,
            updated_by: None,
        }
    }

    fn comment_of(catalog: &Catalog, column: &str) -> dbcanon_types::ColumnMeta {
        catalog.tables[0]
            .columns
            .iter()
            .find(|c| c.name == column)
            .cloned()
            .unwrap()
    }

    #[test]
    fn source_comment_beats_human_and_ai() {
        let entries = vec![
            entry("orders", Some("id"), "人工注释", AnnotationSource::Human),
            entry("orders", Some("id"), "AI注释", AnnotationSource::Ai),
        ];
        let enriched = apply_annotations(&catalog(), &entries);
        let id = comment_of(&enriched, "id");
        assert_eq!(id.comment.as_deref(), Some("源库主键"));
        assert_eq!(id.comment_source.as_deref(), Some(COMMENT_SOURCE_DB));
    }

    #[test]
    fn human_beats_ai_when_no_source_comment() {
        let entries = vec![
            entry(
                "orders",
                Some("amount"),
                "人工金额",
                AnnotationSource::Human,
            ),
            entry("orders", Some("amount"), "AI金额", AnnotationSource::Ai),
        ];
        let enriched = apply_annotations(&catalog(), &entries);
        let amount = comment_of(&enriched, "amount");
        assert_eq!(amount.comment.as_deref(), Some("人工金额"));
        assert_eq!(amount.comment_source.as_deref(), Some(COMMENT_SOURCE_HUMAN));
    }

    #[test]
    fn ai_only_suggestion_stays_pending() {
        let entries = vec![entry(
            "orders",
            Some("note"),
            "AI备注",
            AnnotationSource::Ai,
        )];
        let enriched = apply_annotations(&catalog(), &entries);
        let note = comment_of(&enriched, "note");
        assert_eq!(note.comment.as_deref(), Some("AI备注"));
        assert_eq!(note.comment_source.as_deref(), Some(COMMENT_SOURCE_AI));
        let report = annotation_report(&catalog(), &entries);
        let row = report
            .iter()
            .find(|r| r.column.as_deref() == Some("note"))
            .unwrap();
        assert!(!row.confirmed);
        assert_eq!(row.confidence, Some(0.6));
        assert_eq!(row.source_label.as_deref(), Some("AI建议"));
    }

    #[test]
    fn annotation_yaml_defaults_to_human_confirmed_and_ai_pending() {
        let text = "tables:\n  orders:\n    columns:\n      amount: { comment: \"人工金额\" }\n      note: { comment: \"AI备注\", source: ai, confidence: 0.4 }\n";
        let entries = parse_annotations(text).unwrap();
        let amount = entries
            .iter()
            .find(|entry| entry.column.as_deref() == Some("amount"))
            .unwrap();
        assert_eq!(amount.source, AnnotationSource::Human);
        assert!(amount.confirmed);
        let note = entries
            .iter()
            .find(|entry| entry.column.as_deref() == Some("note"))
            .unwrap();
        assert_eq!(note.source, AnnotationSource::Ai);
        assert!(!note.confirmed);
    }

    #[test]
    fn human_annotation_write_keeps_existing_entries_and_prunes_on_clear() {
        let dir = std::env::temp_dir().join(format!("dbcanon-notes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("annotations.yaml");
        std::fs::write(
            &path,
            "tables:\n  orders:\n    comment: \"订单\"\n    columns:\n      amount: { comment: \"金额\" }\n",
        )
        .unwrap();

        let saved = set_human_annotation(&path, "orders", "status", Some(" 单据状态 ")).unwrap();
        assert_eq!(saved.as_deref(), Some("单据状态"));
        let entries = load_annotations(&path).unwrap();
        let status = entries
            .iter()
            .find(|entry| entry.column.as_deref() == Some("status"))
            .unwrap();
        assert_eq!(status.source, AnnotationSource::Human);
        assert!(status.confirmed);
        assert_eq!(status.comment.as_deref(), Some("单据状态"));
        let amount = entries
            .iter()
            .find(|entry| entry.column.as_deref() == Some("amount"))
            .unwrap();
        assert_eq!(amount.comment.as_deref(), Some("金额"));
        let table_level = entries.iter().find(|entry| entry.column.is_none()).unwrap();
        assert_eq!(table_level.comment.as_deref(), Some("订单"));

        let cleared = set_human_annotation(&path, "orders", "status", Some("   ")).unwrap();
        assert!(cleared.is_none());
        let entries = load_annotations(&path).unwrap();
        assert!(entries
            .iter()
            .all(|entry| entry.column.as_deref() != Some("status")));
        assert!(entries
            .iter()
            .any(|entry| entry.column.as_deref() == Some("amount")));

        set_human_annotation(&path, "orders", "amount", None).unwrap();
        set_human_annotation(&path, "orders", "status", Some("再次写入")).unwrap();
        let entries = load_annotations(&path).unwrap();
        assert_eq!(
            entries
                .iter()
                .filter(|entry| entry.column.is_some())
                .count(),
            1
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn human_annotation_rejects_blank_column() {
        let path = std::env::temp_dir().join("dbcanon-notes-blank/annotations.yaml");
        assert!(set_human_annotation(&path, "orders", "  ", Some("备注")).is_err());
        assert!(set_human_annotation(&path, "", "amount", Some("备注")).is_err());
    }
}
