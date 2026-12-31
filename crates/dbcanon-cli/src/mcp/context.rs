use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use dbcanon_core::annotations::{apply_annotations, load_annotations_if_present};
use dbcanon_core::governance::{load_governance, GOVERNANCE_FILE};
use dbcanon_core::governance_split::load_split_governance_dir;
use dbcanon_export::ai_kb::{
    build_ai_kb_bundle_with_context, AiKbChunk, AiKbContext, AiKbOptions, CHUNKS_JSONL_FILE,
};
use dbcanon_export::knowledge::parse_knowledge;
use dbcanon_export::markdown::{
    decode_cell, is_separator_row, parse_field_line, split_row, unescape_cell,
};
use dbcanon_export::registry::{parse_registry_json, parse_registry_yaml, RegistryDocument};
use dbcanon_types::annotations::{AnnotationEntry, AnnotationSource};
use dbcanon_types::assets::GapReport;
use dbcanon_types::governance::GovernanceDocument;
use dbcanon_types::schema::{SchemaDocument, SchemaTable};
use dbcanon_types::{Catalog, ColumnMeta, DbCanonError, ScanSnapshot, TableMeta};

use super::catalog::{build_tables_from_snapshot_and_registry, build_traps};
use super::*;

pub(super) const TABLE_NOTE_COLUMN: &str = "__table__";
pub(super) const ANNOTATIONS_FILE: &str = "annotations.yaml";

pub(super) fn resolve_project_root(dir: &Path) -> PathBuf {
    if matches!(
        dir.file_name().and_then(|name| name.to_str()),
        Some("knowledge") | Some("知识库")
    ) {
        if let Some(parent) = dir.parent() {
            if !parent.as_os_str().is_empty() {
                return parent.to_path_buf();
            }
        }
    }
    dir.to_path_buf()
}

impl McpContext {
    pub(super) fn project_root(&self) -> PathBuf {
        resolve_project_root(&self.root_dir)
    }

    pub(super) fn lookup_table_note(&self, table: &str) -> Option<&str> {
        let lower = table.to_ascii_lowercase();
        if let Some(note) = self.table_notes.get(&lower) {
            return Some(note.as_str());
        }
        let bare = lower.rsplit_once('.').map(|(_, right)| right)?;
        self.table_notes.get(bare).map(String::as_str)
    }

    pub(super) fn refresh_if_changed(&mut self) {
        let current = compute_workspace_fingerprint(&self.root_dir);
        if current != self.fingerprint {
            if let Ok(fresh) = McpContext::load(&self.root_dir) {
                *self = fresh;
            }
        }
    }

    pub(super) fn load(dir: &Path) -> Result<Self, DbCanonError> {
        if !dir.is_dir() {
            return Err(DbCanonError::InvalidInput(format!(
                "mcp context directory not found: {}",
                dir.display()
            )));
        }

        let project_root = resolve_project_root(dir);
        let fingerprint = compute_workspace_fingerprint(dir);
        let registry = load_registry_with_fallback(dir)?;
        let schema_doc = load_schema_if_present(dir)?;
        let mut snapshot = load_snapshot_with_fallback(dir)?;
        let (governance, governance_split_mode) = load_governance_with_fallback(dir);
        let annotations = load_annotations_with_fallback(dir);
        let (table_notes, column_annotations) = split_annotations(&annotations);
        let lineage_graphs =
            crate::lineage_cmd::load_project_lineage_graphs(&project_root).unwrap_or_default();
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

        if let Some(ref mut snap) = snapshot {
            if !column_annotations.is_empty() {
                snap.catalog = apply_annotations(&snap.catalog, &column_annotations);
                apply_human_overrides_to_catalog(&mut snap.catalog, &column_annotations);
            }
        }

        let disk_ai_kb_chunks = load_ai_kb_chunks_if_present(dir);

        if let Some(mut schema) = schema_doc {
            apply_annotations_to_schema_tables(&mut schema.tables, &column_annotations);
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
                table_notes,
                traps_md,
                llms_txt,
                governance,
                governance_split_mode,
                foreign_keys,
                snapshot,
                ai_kb_chunks,
                downstream,
                lineage_graphs,
                fingerprint,
            });
        }

        let reg = registry.unwrap_or_default();
        let mut effective_snapshot = match snapshot {
            Some(snap) => snap,
            None => {
                let mut catalog = load_catalog_from_tables(dir)?;
                if !column_annotations.is_empty() {
                    catalog = apply_annotations(&catalog, &column_annotations);
                    apply_human_overrides_to_catalog(&mut catalog, &column_annotations);
                }
                ScanSnapshot {
                    catalog,
                    routines: Vec::new(),
                    profiles: Vec::new(),
                }
            }
        };
        if !column_annotations.is_empty() {
            effective_snapshot.catalog =
                apply_annotations(&effective_snapshot.catalog, &column_annotations);
            apply_human_overrides_to_catalog(&mut effective_snapshot.catalog, &column_annotations);
        }

        let mut tables = build_tables_from_snapshot_and_registry(&effective_snapshot, &reg);
        apply_annotations_to_schema_tables(&mut tables, &column_annotations);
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
            table_notes,
            traps_md,
            llms_txt,
            governance,
            governance_split_mode,
            foreign_keys,
            snapshot: Some(effective_snapshot),
            ai_kb_chunks,
            downstream,
            lineage_graphs,
            fingerprint,
        })
    }
}

fn load_annotations_with_fallback(dir: &Path) -> Vec<AnnotationEntry> {
    let project_root = resolve_project_root(dir);
    let mut candidates = vec![dir.join(ANNOTATIONS_FILE)];
    if project_root != dir {
        candidates.push(project_root.join(ANNOTATIONS_FILE));
    }
    for path in candidates {
        if path.is_file() {
            if let Ok(entries) = load_annotations_if_present(&path) {
                return entries;
            }
        }
    }
    Vec::new()
}

fn split_annotations(
    entries: &[AnnotationEntry],
) -> (HashMap<String, String>, Vec<AnnotationEntry>) {
    let mut table_notes: HashMap<String, String> = HashMap::new();
    let mut note_rank: HashMap<String, u8> = HashMap::new();
    let mut column_entries = Vec::new();
    for entry in entries {
        let is_table_note = match entry.column.as_deref() {
            None => true,
            Some(col) => col.trim().eq_ignore_ascii_case(TABLE_NOTE_COLUMN),
        };
        if is_table_note {
            if let Some(comment) = entry
                .comment
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let rank = match (entry.source == AnnotationSource::Human, entry.confirmed) {
                    (true, true) => 4,
                    (true, false) => 3,
                    (false, true) => 2,
                    (false, false) => 1,
                };
                let key = entry.table.to_ascii_lowercase();
                let should_replace = note_rank
                    .get(&key)
                    .map(|prev| rank >= *prev)
                    .unwrap_or(true);
                if should_replace {
                    note_rank.insert(key.clone(), rank);
                    table_notes.insert(key, comment.to_string());
                }
            }
            continue;
        }
        column_entries.push(entry.clone());
    }
    (table_notes, column_entries)
}

fn apply_human_overrides_to_catalog(catalog: &mut Catalog, entries: &[AnnotationEntry]) {
    let mut best_human: HashMap<(String, String), &AnnotationEntry> = HashMap::new();
    for entry in entries {
        if entry.source != AnnotationSource::Human {
            continue;
        }
        let Some(ref col) = entry.column else {
            continue;
        };
        if entry
            .comment
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty()
        {
            continue;
        }
        best_human.insert(
            (entry.table.to_ascii_lowercase(), col.to_ascii_lowercase()),
            entry,
        );
    }
    if best_human.is_empty() {
        return;
    }
    for table in &mut catalog.tables {
        let t_key = table.name.to_ascii_lowercase();
        let t_bare = t_key.rsplit_once('.').map(|(_, r)| r.to_string());
        for col in &mut table.columns {
            if col.comment_source.as_deref() == Some("source_db")
                && col.comment.as_deref().is_some_and(|c| !c.trim().is_empty())
            {
                continue;
            }
            let c_key = col.name.to_ascii_lowercase();
            let hit = best_human.get(&(t_key.clone(), c_key.clone())).or_else(|| {
                t_bare
                    .as_ref()
                    .and_then(|b| best_human.get(&(b.clone(), c_key.clone())))
            });
            if let Some(entry) = hit {
                col.comment = entry.comment.clone();
                col.comment_source = Some("human".to_string());
            }
        }
    }
}

fn apply_annotations_to_schema_tables(tables: &mut [SchemaTable], entries: &[AnnotationEntry]) {
    if entries.is_empty() {
        return;
    }
    let mut by_col: HashMap<(String, String), (String, String, u8)> = HashMap::new();
    for entry in entries {
        let Some(ref col) = entry.column else {
            continue;
        };
        let Some(comment) = entry
            .comment
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let rank = match (entry.source == AnnotationSource::Human, entry.confirmed) {
            (true, true) => 4,
            (true, false) => 3,
            (false, true) => 2,
            (false, false) => 1,
        };
        let key = (entry.table.to_ascii_lowercase(), col.to_ascii_lowercase());
        let replace = by_col
            .get(&key)
            .map(|(_, _, prev)| rank >= *prev)
            .unwrap_or(true);
        if replace {
            by_col.insert(
                key,
                (comment.to_string(), entry.source.as_str().to_string(), rank),
            );
        }
    }
    for table in tables.iter_mut() {
        let t_key = table.name.to_ascii_lowercase();
        let t_bare = t_key.rsplit_once('.').map(|(_, r)| r.to_string());
        for col in &mut table.columns {
            let c_key = col.name.to_ascii_lowercase();
            let hit = by_col.get(&(t_key.clone(), c_key.clone())).or_else(|| {
                t_bare
                    .as_ref()
                    .and_then(|b| by_col.get(&(b.clone(), c_key.clone())))
            });
            let Some((comment, source, rank)) = hit else {
                continue;
            };
            let existing_is_source_db = col.comment_source.as_deref() == Some("source_db")
                && col.comment.as_deref().is_some_and(|c| !c.trim().is_empty());
            if existing_is_source_db {
                continue;
            }
            let existing_empty = col
                .comment
                .as_deref()
                .map(str::trim)
                .unwrap_or("")
                .is_empty();
            if existing_empty || *rank >= 3 {
                col.comment = Some(comment.clone());
                col.comment_source = Some(source.clone());
            }
        }
    }
}

fn load_governance_with_fallback(dir: &Path) -> (GovernanceDocument, bool) {
    let project_root = resolve_project_root(dir);
    let mut candidates = vec![dir.join(GOVERNANCE_FILE)];
    if project_root != dir {
        candidates.push(project_root.join(GOVERNANCE_FILE));
    }
    let mut doc = GovernanceDocument::default();
    for path in candidates {
        if path.is_file() {
            if let Ok(loaded) = load_governance(&path) {
                doc = loaded;
                break;
            }
        }
    }
    let mut split_candidates = vec![dir.join("governance.d")];
    if project_root != dir {
        split_candidates.push(project_root.join("governance.d"));
    }
    let mut split_mode = false;
    for split_dir in split_candidates {
        if split_dir.join("index.yaml").is_file() {
            split_mode = true;
            if let Ok(split_doc) = load_split_governance_dir(&split_dir) {
                for (table_name, table_gov) in split_doc.tables {
                    doc.tables.insert(table_name, table_gov);
                }
                let mut seen_pii: BTreeSet<String> = doc.pii_ignore.iter().cloned().collect();
                for item in split_doc.pii_ignore {
                    if seen_pii.insert(item.clone()) {
                        doc.pii_ignore.push(item);
                    }
                }
                if doc.audit_log.is_empty() && !split_doc.audit_log.is_empty() {
                    doc.audit_log = split_doc.audit_log;
                }
            }
            break;
        }
    }
    (doc, split_mode)
}

fn fnv1a_update(hash: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *hash ^= u64::from(b);
        *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

fn hash_path_meta(hash: &mut u64, path: &Path) {
    fnv1a_update(hash, path.to_string_lossy().as_bytes());
    match fs::metadata(path) {
        Ok(meta) => {
            fnv1a_update(hash, &[1]);
            fnv1a_update(hash, &meta.len().to_le_bytes());
            if let Ok(mtime) = meta.modified() {
                if let Ok(dur) = mtime.duration_since(UNIX_EPOCH) {
                    fnv1a_update(hash, &dur.as_secs().to_le_bytes());
                    fnv1a_update(hash, &dur.subsec_nanos().to_le_bytes());
                }
            }
        }
        Err(_) => {
            fnv1a_update(hash, &[0]);
        }
    }
}

fn hash_dir_shallow(hash: &mut u64, dir: &Path) {
    hash_path_meta(hash, dir);
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = read_dir.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    for entry in entries {
        hash_path_meta(hash, &entry);
    }
}

pub(super) fn compute_workspace_fingerprint(dir: &Path) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let project_root = resolve_project_root(dir);
    let mut roots = vec![dir.to_path_buf()];
    if project_root != dir {
        roots.push(project_root);
    }
    let watched_files = [
        "snapshot.json",
        "snapshot.previous.json",
        "annotations.yaml",
        "registry.yaml",
        "registry.json",
        "schema.json",
        "governance.yaml",
        "governance.d/index.yaml",
        "lineage/index.json",
        ".dbcanon/lineage/index.json",
        "patrol.json",
        "archives/index.json",
        "semantic-check/semantic-audit.json",
        ".dbcanon/waivers.yaml",
        ".dbcanon/masking.yaml",
        ".dbcanon/ai-requests/index.json",
        ".dbcanon/lineage-cleaning-rules.json",
        ".dbcanon/glossary.yaml",
        ".dbcanon/metrics.yaml",
        dbcanon_core::query_heat::QUERY_HEAT_FILE,
    ];
    let watched_dirs = [
        "governance.d/tables",
        "lineage",
        ".dbcanon/lineage",
        "queries",
        "queries/.saved",
    ];
    for root in &roots {
        for rel in watched_files {
            hash_path_meta(&mut hash, &root.join(rel));
        }
        for rel in watched_dirs {
            hash_dir_shallow(&mut hash, &root.join(rel));
        }
    }
    hash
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
