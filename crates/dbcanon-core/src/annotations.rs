use std::collections::BTreeMap;

use dbcanon_types::annotations::{
    AnnotationEntry, AnnotationReportRow, AnnotationSource, ResolvedComment,
};
use dbcanon_types::{Catalog, DbCanonError};
use serde::Deserialize;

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
    columns: BTreeMap<String, RawColumnAnnotation>,
}

impl Default for RawTableAnnotation {
    fn default() -> Self {
        Self {
            comment: None,
            source: default_source(),
            confidence: None,
            confirmed: None,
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
}

impl Default for RawColumnAnnotation {
    fn default() -> Self {
        Self {
            comment: None,
            source: default_source(),
            confidence: None,
            confirmed: None,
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
            .find(|e| e.column.as_deref() == Some("amount"))
            .unwrap();
        assert_eq!(amount.source, AnnotationSource::Human);
        assert!(amount.confirmed);
        let note = entries
            .iter()
            .find(|e| e.column.as_deref() == Some("note"))
            .unwrap();
        assert_eq!(note.source, AnnotationSource::Ai);
        assert!(!note.confirmed);
    }
}
