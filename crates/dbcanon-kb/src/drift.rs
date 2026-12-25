use std::collections::{BTreeMap, BTreeSet};

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::chunker::{ChunkKind, DocumentChunk};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DriftKind {
    UnknownTable,
    UnknownColumn,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaDriftFinding {
    pub source_path: String,
    pub chunk_id: String,
    pub line: usize,
    pub drift_kind: DriftKind,
    pub identifier: String,
    pub context: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictingDocFinding {
    pub title_key: String,
    pub source_a: String,
    pub date_a: String,
    pub source_b: String,
    pub date_b: String,
    pub reason: String,
}

fn is_sql_keyword(ident: &str) -> bool {
    matches!(
        ident.to_ascii_lowercase().as_str(),
        "select"
            | "where"
            | "group"
            | "order"
            | "limit"
            | "having"
            | "inner"
            | "left"
            | "right"
            | "full"
            | "cross"
            | "union"
            | "values"
            | "lateral"
            | "unnest"
            | "dual"
    )
}

pub fn detect_doc_schema_drift(
    chunks: &[DocumentChunk],
    catalog_tables: &[String],
    catalog_columns: &BTreeMap<String, Vec<String>>,
) -> Vec<SchemaDriftFinding> {
    let known_tables: BTreeSet<String> = catalog_tables
        .iter()
        .map(|t| t.to_ascii_lowercase())
        .collect();
    let known_cols_by_table: BTreeMap<String, BTreeSet<String>> = catalog_columns
        .iter()
        .map(|(t, cols)| {
            (
                t.to_ascii_lowercase(),
                cols.iter().map(|c| c.to_ascii_lowercase()).collect(),
            )
        })
        .collect();

    let table_re = Regex::new(r"(?i)\b(?:FROM|JOIN)\s+([a-zA-Z_][a-zA-Z0-9_.]*)").expect("regex");
    let col_re =
        Regex::new(r"\b([a-zA-Z_][a-zA-Z0-9_]*)\.([a-zA-Z_][a-zA-Z0-9_]*)\b").expect("regex");
    let mut findings = Vec::new();
    let mut seen = BTreeSet::new();

    for chunk in chunks {
        let should_scan_sql =
            chunk.kind == ChunkKind::Sql || chunk.text.to_ascii_uppercase().contains("SELECT ");
        if !should_scan_sql {
            continue;
        }
        for (line_offset, line) in chunk.text.lines().enumerate() {
            let line_no = chunk.start_line + line_offset;
            for cap in table_re.captures_iter(line) {
                let raw_tbl = cap[1].to_ascii_lowercase();
                let short_tbl = raw_tbl.rsplit('.').next().unwrap_or(&raw_tbl);
                if is_sql_keyword(short_tbl) {
                    continue;
                }
                if !known_tables.contains(&raw_tbl) && !known_tables.contains(short_tbl) {
                    let key = (
                        chunk.id.clone(),
                        DriftKind::UnknownTable as u8,
                        raw_tbl.clone(),
                    );
                    if seen.insert(key) {
                        findings.push(SchemaDriftFinding {
                            source_path: chunk.source_path.clone(),
                            chunk_id: chunk.id.clone(),
                            line: line_no,
                            drift_kind: DriftKind::UnknownTable,
                            identifier: raw_tbl,
                            context: line.trim().to_string(),
                        });
                    }
                }
            }
            for cap in col_re.captures_iter(line) {
                let tbl = cap[1].to_ascii_lowercase();
                let col = cap[2].to_ascii_lowercase();
                if let Some(cols) = known_cols_by_table.get(&tbl) {
                    if !cols.contains(&col) {
                        let ident = format!("{tbl}.{col}");
                        let key = (
                            chunk.id.clone(),
                            DriftKind::UnknownColumn as u8,
                            ident.clone(),
                        );
                        if seen.insert(key) {
                            findings.push(SchemaDriftFinding {
                                source_path: chunk.source_path.clone(),
                                chunk_id: chunk.id.clone(),
                                line: line_no,
                                drift_kind: DriftKind::UnknownColumn,
                                identifier: ident,
                                context: line.trim().to_string(),
                            });
                        }
                    }
                }
            }
        }
    }
    findings
}

fn normalize_title_key(title: &str) -> String {
    title
        .chars()
        .filter(|c| c.is_alphanumeric() || !c.is_ascii())
        .collect::<String>()
        .to_ascii_lowercase()
}

pub fn detect_conflicting_docs(chunks: &[DocumentChunk]) -> Vec<ConflictingDocFinding> {
    let mut doc_meta: BTreeMap<String, (String, String)> = BTreeMap::new();
    for chunk in chunks {
        let date = chunk
            .frontmatter
            .get("updated")
            .or_else(|| chunk.frontmatter.get("updated_at"))
            .or_else(|| chunk.frontmatter.get("date"))
            .cloned()
            .unwrap_or_default();
        if !date.is_empty() {
            doc_meta
                .entry(chunk.source_path.clone())
                .or_insert_with(|| (chunk.title.clone(), date));
        }
    }

    let mut by_title: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for (source, (title, date)) in doc_meta {
        let key = normalize_title_key(&title);
        if key.is_empty() {
            continue;
        }
        by_title.entry(key).or_default().push((source, date));
    }

    let mut conflicts = Vec::new();
    for (title_key, docs) in by_title {
        if docs.len() < 2 {
            continue;
        }
        for i in 0..docs.len() {
            for j in (i + 1)..docs.len() {
                if docs[i].1 != docs[j].1 {
                    conflicts.push(ConflictingDocFinding {
                        title_key: title_key.clone(),
                        source_a: docs[i].0.clone(),
                        date_a: docs[i].1.clone(),
                        source_b: docs[j].0.clone(),
                        date_b: docs[j].1.clone(),
                        reason: "matching document titles carry diverging update dates".to_string(),
                    });
                }
            }
        }
    }
    conflicts
}
