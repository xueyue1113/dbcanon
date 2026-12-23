use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_core::governance::{load_governance, GOVERNANCE_FILE};
use dbcanon_export::ai_kb::{
    build_ai_kb_bundle_with_context, AiKbChunk, AiKbContext, AiKbOptions, CHUNKS_JSONL_FILE,
};
use dbcanon_export::knowledge::parse_knowledge;
use dbcanon_export::markdown::{
    decode_cell, is_separator_row, parse_field_line, split_row, unescape_cell,
};
use dbcanon_export::registry::{parse_registry_json, parse_registry_yaml, RegistryDocument};
use dbcanon_types::assets::GapReport;
use dbcanon_types::governance::GovernanceDocument;
use dbcanon_types::schema::SchemaDocument;
use dbcanon_types::{Catalog, ColumnMeta, DbCanonError, ScanSnapshot, TableMeta};

use super::catalog::{build_tables_from_snapshot_and_registry, build_traps};
use super::*;

impl McpContext {
    pub(super) fn load(dir: &Path) -> Result<Self, DbCanonError> {
        if !dir.is_dir() {
            return Err(DbCanonError::InvalidInput(format!(
                "mcp context directory not found: {}",
                dir.display()
            )));
        }

        let registry = load_registry_with_fallback(dir)?;
        let schema_doc = load_schema_if_present(dir)?;
        let snapshot = load_snapshot_with_fallback(dir)?;
        let governance = load_governance_with_fallback(dir);
        let foreign_keys = snapshot
            .as_ref()
            .map(|snap| snap.catalog.foreign_keys.constraints.clone())
            .unwrap_or_default();
        let table_markdowns = load_table_markdowns(dir)?;
        let gaps = load_gaps_if_present(dir)?;
        let traps_md = read_optional_text(&[
            dir.join("traps.md"),
            dir.join("knowledge/traps.md"),
            dir.join("知识库/traps.md"),
        ]);
        let llms_txt = read_optional_text(&[
            dir.join("llms.txt"),
            dir.join("knowledge/llms.txt"),
            dir.join("知识库/llms.txt"),
        ]);

        if schema_doc.is_none()
            && registry.is_none()
            && snapshot.is_none()
            && table_markdowns.is_empty()
        {
            return Err(DbCanonError::InvalidInput(format!(
                "no dbcanon context files found in {}; expected schema.json, registry.yaml/json, snapshot.json, or tables/",
                dir.display()
            )));
        }

        let disk_ai_kb_chunks = load_ai_kb_chunks_if_present(dir);

        if let Some(schema) = schema_doc {
            let ai_kb_chunks = if !disk_ai_kb_chunks.is_empty() {
                disk_ai_kb_chunks
            } else if let Some(ref snap) = snapshot {
                synthesize_ai_kb_chunks(snap, &governance, registry.as_ref())
            } else {
                Vec::new()
            };
            let downstream_dialect = schema.source.dialect.as_str();
            let downstream_dialect = if downstream_dialect.trim().is_empty() {
                "generic"
            } else {
                downstream_dialect
            };
            let downstream = snapshot.as_ref().and_then(|snap| {
                dbcanon_export::impact::analyze_downstream(
                    &snap.catalog,
                    &snap.routines,
                    downstream_dialect,
                    &[],
                )
                .ok()
            });
            return Ok(Self {
                root_dir: dir.to_path_buf(),
                tables: schema.tables,
                concepts: schema.concepts,
                metrics: schema.metrics,
                traps: schema.traps,
                table_markdowns,
                traps_md,
                llms_txt,
                governance,
                foreign_keys,
                snapshot,
                ai_kb_chunks,
                downstream,
            });
        }

        let reg = registry.unwrap_or_default();
        let effective_snapshot = match snapshot {
            Some(snap) => snap,
            None => {
                let catalog = load_catalog_from_tables(dir)?;
                ScanSnapshot {
                    catalog,
                    routines: Vec::new(),
                    profiles: Vec::new(),
                }
            }
        };

        let tables = build_tables_from_snapshot_and_registry(&effective_snapshot, &reg);
        let traps = build_traps(&effective_snapshot, &reg, gaps.as_ref());
        let ai_kb_chunks = if !disk_ai_kb_chunks.is_empty() {
            disk_ai_kb_chunks
        } else {
            synthesize_ai_kb_chunks(&effective_snapshot, &governance, Some(&reg))
        };

        let downstream_dialect = schema_doc
            .as_ref()
            .map(|doc| doc.source.dialect.as_str())
            .filter(|d| !d.trim().is_empty())
            .unwrap_or("generic");
        let downstream = dbcanon_export::impact::analyze_downstream(
            &effective_snapshot.catalog,
            &effective_snapshot.routines,
            downstream_dialect,
            &[],
        )
        .ok();
        Ok(Self {
            root_dir: dir.to_path_buf(),
            tables,
            concepts: reg.concepts,
            metrics: reg.metrics,
            traps,
            table_markdowns,
            traps_md,
            llms_txt,
            governance,
            foreign_keys,
            snapshot: Some(effective_snapshot),
            ai_kb_chunks,
            downstream,
        })
    }
}

fn load_governance_with_fallback(dir: &Path) -> GovernanceDocument {
    let mut candidates = vec![dir.join(GOVERNANCE_FILE)];
    if matches!(
        dir.file_name().and_then(|name| name.to_str()),
        Some("knowledge") | Some("知识库")
    ) {
        if let Some(parent) = dir.parent() {
            candidates.push(parent.join(GOVERNANCE_FILE));
        }
    }
    for path in candidates {
        if path.is_file() {
            if let Ok(doc) = load_governance(&path) {
                return doc;
            }
        }
    }
    GovernanceDocument::default()
}

fn load_registry_with_fallback(dir: &Path) -> Result<Option<RegistryDocument>, DbCanonError> {
    let mut candidates = vec![dir.join("registry.yaml"), dir.join("registry.json")];
    if matches!(
        dir.file_name().and_then(|name| name.to_str()),
        Some("knowledge") | Some("知识库")
    ) {
        if let Some(parent) = dir.parent() {
            candidates.push(parent.join("registry.yaml"));
            candidates.push(parent.join("registry.json"));
        }
    }
    for path in candidates {
        if path.is_file() {
            let text = fs::read_to_string(&path).map_err(|e| DbCanonError::Io(e.to_string()))?;
            let is_yaml = path
                .extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| ext.eq_ignore_ascii_case("yaml") || ext.eq_ignore_ascii_case("yml"))
                .unwrap_or(false);
            let doc = if is_yaml {
                parse_registry_yaml(&text)?
            } else {
                parse_registry_json(&text)?
            };
            return Ok(Some(doc));
        }
    }
    Ok(None)
}

fn load_schema_if_present(dir: &Path) -> Result<Option<SchemaDocument>, DbCanonError> {
    let path = dir.join("schema.json");
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path).map_err(|e| DbCanonError::Io(e.to_string()))?;
    let doc: SchemaDocument = serde_json::from_str(&text)
        .map_err(|e| DbCanonError::Parse(format!("invalid schema.json: {e}")))?;
    doc.validate()?;
    Ok(Some(doc))
}

fn load_snapshot_with_fallback(dir: &Path) -> Result<Option<ScanSnapshot>, DbCanonError> {
    let mut candidates = vec![dir.join("snapshot.json")];
    if matches!(
        dir.file_name().and_then(|name| name.to_str()),
        Some("knowledge") | Some("知识库")
    ) {
        if let Some(parent) = dir.parent() {
            candidates.push(parent.join("snapshot.json"));
        }
    }
    for path in candidates {
        if path.is_file() {
            let text = fs::read_to_string(&path).map_err(|e| DbCanonError::Io(e.to_string()))?;
            let snap: ScanSnapshot = serde_json::from_str(&text)
                .map_err(|e| DbCanonError::Parse(format!("invalid snapshot.json: {e}")))?;
            return Ok(Some(snap));
        }
    }
    Ok(None)
}

fn load_gaps_if_present(dir: &Path) -> Result<Option<GapReport>, DbCanonError> {
    let path = dir.join("gaps.json");
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path).map_err(|e| DbCanonError::Io(e.to_string()))?;
    let gaps: GapReport = serde_json::from_str(&text)
        .map_err(|e| DbCanonError::Parse(format!("invalid gaps.json: {e}")))?;
    Ok(Some(gaps))
}

fn read_optional_text(candidates: &[PathBuf]) -> Option<String> {
    for path in candidates {
        if path.is_file() {
            if let Ok(text) = fs::read_to_string(path) {
                return Some(text);
            }
        }
    }
    None
}

fn load_table_markdowns(dir: &Path) -> Result<BTreeMap<String, String>, DbCanonError> {
    let mut map = BTreeMap::new();
    for tables_dir in [
        dir.join("tables"),
        dir.join("knowledge/tables"),
        dir.join("知识库/tables"),
    ] {
        if !tables_dir.is_dir() {
            continue;
        }
        let entries = fs::read_dir(&tables_dir).map_err(|e| DbCanonError::Io(e.to_string()))?;
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|item| item.path()))
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .map(|ext| ext.eq_ignore_ascii_case("md"))
                        .unwrap_or(false)
            })
            .collect();
        paths.sort();
        for path in paths {
            let content = fs::read_to_string(&path).map_err(|e| DbCanonError::Io(e.to_string()))?;
            let table_name = extract_table_name_from_markdown(&content).unwrap_or_else(|| {
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            });
            map.entry(table_name).or_insert(content);
        }
    }
    Ok(map)
}

pub(super) fn extract_table_name_from_markdown(markdown: &str) -> Option<String> {
    for line in markdown.lines() {
        if let Some((key, value)) = parse_field_line(line) {
            if matches!(key.as_str(), "Table" | "表名") {
                let decoded = unescape_cell(&value);
                if !decoded.trim().is_empty() {
                    return Some(decoded);
                }
            }
        }
        if let Some(heading) = line.trim().strip_prefix("# ") {
            let decoded = unescape_cell(heading.trim());
            if !decoded.is_empty() {
                return Some(decoded);
            }
        }
    }
    None
}

pub(super) fn load_catalog_from_tables(dir: &Path) -> Result<Catalog, DbCanonError> {
    if dir.join("tables").is_dir() && dir.join("NAVIGATION.md").is_file() {
        if let Ok(parsed) = parse_knowledge(dir) {
            return Ok(parsed.catalog);
        }
    }
    let knowledge_sub = if dir.join("知识库").is_dir() {
        dir.join("知识库")
    } else {
        dir.join("knowledge")
    };
    if knowledge_sub.join("tables").is_dir() && knowledge_sub.join("NAVIGATION.md").is_file() {
        if let Ok(parsed) = parse_knowledge(&knowledge_sub) {
            return Ok(parsed.catalog);
        }
    }
    let mut tables = Vec::new();
    for tables_dir in [dir.join("tables"), knowledge_sub.join("tables")] {
        if !tables_dir.is_dir() {
            continue;
        }
        let entries = fs::read_dir(&tables_dir).map_err(|e| DbCanonError::Io(e.to_string()))?;
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|item| item.path()))
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .map(|ext| ext.eq_ignore_ascii_case("md"))
                        .unwrap_or(false)
            })
            .collect();
        paths.sort();
        for path in paths {
            let content = fs::read_to_string(&path).map_err(|e| DbCanonError::Io(e.to_string()))?;
            let fallback_name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            tables.push(parse_single_table_markdown(&content, &fallback_name));
        }
        if !tables.is_empty() {
            break;
        }
    }
    Ok(Catalog {
        tables,
        foreign_keys: Default::default(),
    })
}

pub(super) fn parse_single_table_markdown(content: &str, fallback_name: &str) -> TableMeta {
    let mut name = fallback_name.to_string();
    let mut kind = "table".to_string();
    let mut comment: Option<String> = None;
    let mut columns = Vec::new();
    let mut in_table_rows = false;

    for line in content.lines() {
        let trimmed = line.trim();
        if let Some((key, value)) = parse_field_line(trimmed) {
            match key.as_str() {
                "Table" | "表名" => {
                    let v = unescape_cell(&value);
                    if !v.trim().is_empty() {
                        name = v;
                    }
                }
                "Kind" | "类型" => {
                    let v = unescape_cell(&value);
                    if !v.trim().is_empty() {
                        kind = v;
                    }
                }
                "Table Comment" | "表注释" => {
                    comment = decode_cell(&value);
                }
                _ => {}
            }
            continue;
        }
        if trimmed.starts_with('|') {
            if is_separator_row(trimmed) {
                in_table_rows = true;
                continue;
            }
            let cells = split_row(trimmed);
            if cells.is_empty() {
                continue;
            }
            if !in_table_rows {
                continue;
            }
            if cells.len() >= 5 {
                let col_name = unescape_cell(&cells[1]);
                let data_type = unescape_cell(&cells[2]);
                let nullable = matches!(cells[3].trim(), "Yes" | "是" | "true");
                let col_comment = decode_cell(&cells[4]);
                let keys_cell = cells.get(6).map(|s| s.as_str()).unwrap_or("");
                let primary_key = keys_cell.contains("PK") || keys_cell.contains("主键");
                let unique = keys_cell.contains("Unique") || keys_cell.contains("唯一");
                columns.push(ColumnMeta {
                    name: col_name,
                    data_type,
                    nullable,
                    comment: col_comment,
                    primary_key,
                    unique,
                    comment_source: None,
                });
            }
        }
    }

    TableMeta {
        name,
        kind,
        comment,
        columns,
    }
}

fn load_ai_kb_chunks_if_present(dir: &Path) -> Vec<AiKbChunk> {
    let mut candidates = vec![
        dir.join("ai-kb").join(CHUNKS_JSONL_FILE),
        dir.join(CHUNKS_JSONL_FILE),
    ];
    if matches!(
        dir.file_name().and_then(|name| name.to_str()),
        Some("knowledge") | Some("知识库")
    ) {
        if let Some(parent) = dir.parent() {
            candidates.push(parent.join("ai-kb").join(CHUNKS_JSONL_FILE));
        }
    }
    for path in candidates {
        if path.is_file() {
            if let Ok(text) = fs::read_to_string(&path) {
                let chunks: Vec<AiKbChunk> = text
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .filter_map(|line| serde_json::from_str::<AiKbChunk>(line).ok())
                    .collect();
                if !chunks.is_empty() {
                    return chunks;
                }
            }
        }
    }
    Vec::new()
}

fn synthesize_ai_kb_chunks(
    snapshot: &ScanSnapshot,
    governance: &GovernanceDocument,
    registry: Option<&RegistryDocument>,
) -> Vec<AiKbChunk> {
    build_ai_kb_bundle_with_context(
        snapshot,
        AiKbContext {
            governance: Some(governance),
            registry,
            downstream: None,
            lineage_edges: None,
        },
        AiKbOptions::default(),
    )
    .map(|bundle| {
        bundle
            .chunks_jsonl
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .filter_map(|line| serde_json::from_str::<AiKbChunk>(line).ok())
            .collect()
    })
    .unwrap_or_default()
}
