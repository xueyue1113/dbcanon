use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use dbcanon_core::project::ProjectPaths;
use dbcanon_export::registry::RegistryDocument;
use dbcanon_types::annotations::AnnotationSource;
use dbcanon_types::governance::{
    effective_table_security_level, lookup_table_governance, resolve_column_governance,
    GovernanceDocument,
};
use dbcanon_types::{ColumnMeta, DbCanonError, ScanSnapshot, TableMeta};

use crate::cache::FileFingerprint;

use super::types::*;

pub(super) struct ProjectData {
    pub(super) paths: ProjectPaths,
    pub(super) snapshot_tables: Vec<TableMeta>,
    pub(super) foreign_keys: dbcanon_types::ForeignKeys,
    pub(super) registry: Option<Arc<RegistryDocument>>,
    pub(super) human_notes: HashMap<(String, String), HumanNote>,
    pub(super) governance: GovernanceDocument,
    pub(super) issue_mentions: Vec<IssueMention>,
    index: OnceLock<CatalogIndex>,
}

impl ProjectData {
    pub(super) fn catalog(&self) -> &CatalogIndex {
        self.index.get_or_init(|| build_index(self))
    }
}

pub(super) fn table_parts(name: &str) -> (String, String) {
    match name.rsplit_once('.') {
        Some((schema, table)) => (schema.to_string(), table.to_string()),
        None => ("main".to_string(), name.to_string()),
    }
}

pub(super) fn table_prefix(name: &str) -> String {
    match name.split_once('_') {
        Some((head, _)) if !head.is_empty() => format!("{head}_"),
        _ => String::new(),
    }
}

#[derive(Default)]
struct ProjectCache {
    projects: HashMap<PathBuf, (FileFingerprint, Arc<ProjectData>)>,
    snapshots: HashMap<PathBuf, (FileFingerprint, Arc<ScanSnapshot>)>,
}

fn project_cache() -> &'static Mutex<ProjectCache> {
    static CACHE: OnceLock<Mutex<ProjectCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(ProjectCache::default()))
}

fn project_fingerprint(paths: &ProjectPaths) -> Option<FileFingerprint> {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let base = FileFingerprint::from_path(&paths.snapshot_path())?;
    let mut hasher = DefaultHasher::new();
    base.hash(&mut hasher);
    for path in [
        paths.registry_yaml_path(),
        paths.registry_json_path(),
        paths.annotations_path(),
        paths.governance_path(),
    ] {
        if let Some(fp) = FileFingerprint::from_path(&path) {
            fp.hash(&mut hasher);
        } else {
            path.hash(&mut hasher);
            0u8.hash(&mut hasher);
        }
    }
    Some(FileFingerprint {
        path: base.path,
        modified_ns: u128::from(hasher.finish()),
        len: base.len,
    })
}

pub(super) fn evict_project(root: &Path) {
    let key = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    if let Ok(mut cache) = project_cache().lock() {
        cache.projects.remove(&key);
    }
}

fn load_or_parse_snapshot(
    key: &Path,
    paths: &ProjectPaths,
) -> Result<Arc<ScanSnapshot>, DbCanonError> {
    let snapshot_fp = FileFingerprint::from_path(&paths.snapshot_path());
    if let Some(ref current) = snapshot_fp {
        if let Ok(cache) = project_cache().lock() {
            if let Some((cached_fp, snapshot)) = cache.snapshots.get(key) {
                if cached_fp == current {
                    return Ok(Arc::clone(snapshot));
                }
            }
        }
    }
    let loaded = Arc::new(paths.load_snapshot()?);
    if let Some(current) = snapshot_fp {
        if let Ok(mut cache) = project_cache().lock() {
            cache
                .snapshots
                .insert(key.to_path_buf(), (current, Arc::clone(&loaded)));
        }
    }
    Ok(loaded)
}

pub(super) fn load_project(root: &Path) -> Result<Arc<ProjectData>, DbCanonError> {
    let paths = ProjectPaths::new(root);
    if !paths.has_snapshot() {
        return Err(DbCanonError::Io(
            "no scan snapshot in project; run a scan first".to_string(),
        ));
    }
    let key = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let fp = project_fingerprint(&paths);
    if let Some(ref current) = fp {
        if let Ok(cache) = project_cache().lock() {
            if let Some((cached_fp, data)) = cache.projects.get(&key) {
                if cached_fp == current {
                    return Ok(Arc::clone(data));
                }
            }
        }
    }
    let snapshot = load_or_parse_snapshot(&key, &paths)?;
    let data = Arc::new(read_project(paths, snapshot)?);
    if let Some(current) = fp {
        if let Ok(mut cache) = project_cache().lock() {
            cache.projects.insert(key, (current, Arc::clone(&data)));
        }
    }
    Ok(data)
}

fn read_project(
    paths: ProjectPaths,
    snapshot: Arc<ScanSnapshot>,
) -> Result<ProjectData, DbCanonError> {
    let registry = crate::registry_store::get_or_load(&paths, || paths.load_registry().ok());
    let human_notes = paths
        .load_project_annotations()
        .map(|entries| human_note_index(&entries))
        .unwrap_or_default();
    let governance = paths.load_governance().unwrap_or_default();
    let mut issue_mentions = Vec::new();
    if let Some(registry) = registry.as_ref() {
        for issue in &registry.issues {
            let mut text = issue.kind.clone();
            for entry in &issue.evidence {
                text.push(' ');
                text.push_str(&entry.summary);
                if let Some(source) = entry.source.as_ref() {
                    text.push(' ');
                    text.push_str(source);
                }
            }
            issue_mentions.push(IssueMention {
                id: issue.id.clone(),
                kind: issue.kind.clone(),
                severity: issue.severity.clone(),
                summary: issue_summary(&issue.kind, &issue.evidence),
                lower: text.to_lowercase(),
                tokens: issue_tokens(&text),
            });
        }
    }
    Ok(ProjectData {
        paths,
        snapshot_tables: snapshot.catalog.tables.clone(),
        foreign_keys: snapshot.catalog.foreign_keys.clone(),
        registry,
        human_notes,
        governance,
        issue_mentions,
        index: OnceLock::new(),
    })
}

type MappingIndex<'a> = (
    HashMap<(String, String), &'a dbcanon_types::FieldMapping>,
    HashMap<String, String>,
);

fn mapping_index(registry: Option<&RegistryDocument>) -> MappingIndex<'_> {
    let mut mappings = HashMap::new();
    let mut concepts = HashMap::new();
    if let Some(registry) = registry {
        for concept in &registry.concepts {
            concepts.insert(concept.id.clone(), concept.name.clone());
        }
        for mapping in &registry.field_mappings {
            mappings.insert(
                (mapping.field.table.clone(), mapping.field.column.clone()),
                mapping,
            );
        }
    }
    (mappings, concepts)
}

fn confirmed_note(mapping: &dbcanon_types::FieldMapping) -> Option<String> {
    mapping
        .evidence
        .iter()
        .rev()
        .find(|entry| {
            entry.kind == "manual_confirmation" && entry.source.as_deref() == Some("manual")
        })
        .map(|entry| entry.summary.clone())
}

pub(super) struct HumanNote {
    pub(super) text: String,
    pub(super) updated_at: Option<String>,
    pub(super) updated_by: Option<String>,
}

fn human_note_index(
    entries: &[dbcanon_types::annotations::AnnotationEntry],
) -> HashMap<(String, String), HumanNote> {
    let mut notes: HashMap<(String, String), HumanNote> = HashMap::new();
    for entry in entries {
        if entry.source != AnnotationSource::Human {
            continue;
        }
        let (Some(column), Some(comment)) = (entry.column.as_ref(), entry.comment.as_ref()) else {
            continue;
        };
        let text = comment.trim();
        if text.is_empty() {
            continue;
        }
        notes.insert(
            (entry.table.clone(), column.clone()),
            HumanNote {
                text: text.to_string(),
                updated_at: entry.updated_at.clone(),
                updated_by: entry.updated_by.clone(),
            },
        );
    }
    notes
}

fn column_view(
    table: &TableMeta,
    column: &ColumnMeta,
    mappings: &HashMap<(String, String), &dbcanon_types::FieldMapping>,
    concepts: &HashMap<String, String>,
    human_notes: &HashMap<(String, String), HumanNote>,
    governance: &GovernanceDocument,
) -> CatalogColumn {
    let (schema, bare) = table_parts(&table.name);
    let mapping = mappings
        .get(&(table.name.clone(), column.name.clone()))
        .or_else(|| mappings.get(&(bare.clone(), column.name.clone())));
    let annotation_entry = human_notes
        .get(&(table.name.clone(), column.name.clone()))
        .or_else(|| human_notes.get(&(bare.clone(), column.name.clone())));
    let annotation_note = annotation_entry.map(|entry| entry.text.clone());
    let note_updated_at = annotation_entry
        .and_then(|entry| entry.updated_at.clone())
        .or_else(|| mapping.and_then(|item| item.updated_at.clone()));
    let note_updated_by = annotation_entry
        .and_then(|entry| entry.updated_by.clone())
        .or_else(|| mapping.and_then(|item| item.updated_by.clone()));
    let draft_state = mapping
        .and_then(|item| item.draft.as_ref())
        .map(|draft| draft.state.clone())
        .unwrap_or_else(|| "none".to_string());
    let draft_comment = mapping
        .and_then(|item| item.draft.as_ref())
        .and_then(|draft| draft.comment.clone());
    let note = mapping
        .and_then(|item| confirmed_note(item))
        .or_else(|| annotation_note.clone());
    let mut status = mapping
        .map(|item| match item.status {
            dbcanon_types::AssetStatus::Confirmed => "confirmed",
            dbcanon_types::AssetStatus::Conflict => "conflict",
            dbcanon_types::AssetStatus::Inferred => "inferred",
            dbcanon_types::AssetStatus::Pending => "pending",
        })
        .unwrap_or("pending")
        .to_string();
    if status == "pending" && annotation_note.is_some() {
        status = "confirmed".to_string();
    }
    let concept_name = mapping
        .and_then(|item| item.concept_id.as_ref())
        .and_then(|id| concepts.get(id).cloned());
    let meaning = note
        .clone()
        .or_else(|| draft_comment.clone())
        .or_else(|| column.comment.clone())
        .unwrap_or_default();
    let missing =
        meaning.trim().is_empty() && draft_state != "prefill" && draft_state != "suggestion";
    let resolved_gov = resolve_column_governance(&table.name, &column.name, Some(governance));
    CatalogColumn {
        table: table.name.clone(),
        schema,
        table_kind: table.kind.clone(),
        name: column.name.clone(),
        data_type: column.data_type.clone(),
        nullable: column.nullable,
        primary_key: column.primary_key,
        unique: column.unique,
        source_comment: column.comment.clone(),
        comment_source: column.comment_source.clone(),
        concept_id: mapping.and_then(|item| item.concept_id.clone()),
        concept_name,
        status,
        draft_state,
        draft_comment,
        confirmed_note: note,
        meaning,
        missing,
        security_level: resolved_gov
            .security_level
            .map(|level| level.as_str().to_string()),
        pii_state: resolved_gov
            .pii_state
            .map(|state| state.as_str().to_string()),
        pii_category: resolved_gov
            .pii_category
            .map(|cat| cat.as_str().to_string()),
        mask_policy: resolved_gov.mask_policy.as_str().to_string(),
        note_updated_at,
        note_updated_by,
    }
}

pub(super) struct IssueMention {
    pub(super) id: String,
    pub(super) kind: String,
    pub(super) severity: String,
    pub(super) summary: String,
    pub(super) lower: String,
    pub(super) tokens: HashSet<String>,
}

fn generic_issue_summary(evidence: &[dbcanon_types::Evidence]) -> String {
    let parts: Vec<String> = evidence
        .iter()
        .filter(|entry| entry.kind != "semantic_signature")
        .map(|entry| entry.summary.trim().to_string())
        .filter(|entry| !entry.is_empty())
        .collect();
    let joined = parts.join("；");
    if joined.chars().count() > 400 {
        let mut short: String = joined.chars().take(397).collect();
        short.push('…');
        short
    } else {
        joined
    }
}

fn same_name_summary(evidence: &[dbcanon_types::Evidence]) -> Option<String> {
    let header = evidence
        .iter()
        .find(|entry| entry.kind == "summary")?
        .summary
        .trim();
    let (field, stats) = header.strip_prefix("字段名 ")?.split_once('：')?;
    let tables = stats
        .split('、')
        .find_map(|part| part.trim().strip_suffix(" 个表"))
        .unwrap_or("");
    let meanings: Vec<String> = evidence
        .iter()
        .filter(|entry| entry.kind == "comment")
        .filter_map(|entry| {
            let text = entry.summary.trim().strip_prefix("含义")?;
            let (label, rest) = text.split_once('：')?;
            Some(format!("{} {}", label.trim(), rest.trim()))
        })
        .collect();
    if meanings.is_empty() {
        return None;
    }
    let scope = if tables.is_empty() {
        String::new()
    } else {
        format!("在 {tables} 个表里")
    };
    Some(format!(
        "字段名 {} {}存在 {} 种不同含义：{}。",
        field.trim(),
        scope,
        meanings.len(),
        meanings.join("；")
    ))
}

pub(super) fn issue_summary(kind: &str, evidence: &[dbcanon_types::Evidence]) -> String {
    if kind == "same_name_different_meaning" {
        if let Some(summary) = same_name_summary(evidence) {
            return summary;
        }
    }
    generic_issue_summary(evidence)
}

fn issue_tokens(text: &str) -> HashSet<String> {
    text.split(|value: char| !(value.is_alphanumeric() || value == '_'))
        .filter(|value| !value.is_empty())
        .map(|value| value.to_lowercase())
        .collect()
}

pub(super) fn line_mentions(line: &str, name: &str, bare: &str) -> bool {
    if name.contains('.') {
        let lower = line.to_lowercase();
        return lower.contains(&name.to_lowercase()) || lower.contains(&bare.to_lowercase());
    }
    line.split(|value: char| !(value.is_alphanumeric() || value == '_'))
        .any(|token| token.eq_ignore_ascii_case(name) || token.eq_ignore_ascii_case(bare))
}

pub(super) struct CatalogIndex {
    pub(super) tables: Vec<CatalogTable>,
    pub(super) counts: CatalogCounts,
    pub(super) columns: HashMap<String, Vec<CatalogColumn>>,
    pub(super) issues: HashMap<String, Vec<TableIssue>>,
    pub(super) column_sets: HashMap<String, HashSet<String>>,
    pub(super) sql_lines: Vec<(String, Vec<String>)>,
    pub(super) db_type: Option<String>,
}

fn build_index(data: &ProjectData) -> CatalogIndex {
    let (mappings, concepts) = mapping_index(data.registry.as_deref());
    let table_len = data.snapshot_tables.len();
    let mut columns: HashMap<String, Vec<CatalogColumn>> = HashMap::with_capacity(table_len);
    let mut column_sets: HashMap<String, HashSet<String>> = HashMap::with_capacity(table_len);
    let mut issue_ids: HashMap<String, Vec<usize>> = HashMap::with_capacity(table_len);
    let mut bare_token_tables: HashMap<String, Vec<String>> = HashMap::new();
    let mut dotted_tables: Vec<(String, String, String)> = Vec::new();

    for table in &data.snapshot_tables {
        let (_, bare) = table_parts(&table.name);
        let views: Vec<CatalogColumn> = table
            .columns
            .iter()
            .map(|column| {
                column_view(
                    table,
                    column,
                    &mappings,
                    &concepts,
                    &data.human_notes,
                    &data.governance,
                )
            })
            .collect();
        columns.insert(table.name.clone(), views);
        column_sets.insert(
            table.name.clone(),
            table
                .columns
                .iter()
                .map(|column| column.name.to_lowercase())
                .collect(),
        );
        issue_ids.insert(table.name.clone(), Vec::new());
        if table.name.contains('.') {
            dotted_tables.push((
                table.name.clone(),
                table.name.to_lowercase(),
                bare.to_lowercase(),
            ));
        } else {
            bare_token_tables
                .entry(table.name.to_lowercase())
                .or_default()
                .push(table.name.clone());
        }
    }

    for (index, issue) in data.issue_mentions.iter().enumerate() {
        for token in &issue.tokens {
            if let Some(matched_names) = bare_token_tables.get(token) {
                for name in matched_names {
                    if let Some(hits) = issue_ids.get_mut(name) {
                        hits.push(index);
                    }
                }
            }
        }
        for (name, lower_name, lower_bare) in &dotted_tables {
            if issue.lower.contains(lower_name.as_str())
                || issue.lower.contains(lower_bare.as_str())
            {
                if let Some(hits) = issue_ids.get_mut(name) {
                    hits.push(index);
                }
            }
        }
    }

    let mut tables: Vec<CatalogTable> = Vec::with_capacity(table_len);
    let mut fields = 0usize;
    let mut confirmed = 0usize;
    let mut covered = 0usize;
    let mut raw_comment_fields = 0usize;
    let mut drafts = 0usize;
    for table in &data.snapshot_tables {
        let (schema, _) = table_parts(&table.name);
        let views = columns.get(&table.name).map(Vec::as_slice).unwrap_or(&[]);
        let mut table_confirmed = 0usize;
        let mut table_missing = 0usize;
        let mut pii_confirmed_count = 0usize;
        let mut pii_suspected_count = 0usize;
        for view in views {
            fields += 1;
            if view.status == "confirmed" {
                confirmed += 1;
                table_confirmed += 1;
            }
            if view.missing {
                table_missing += 1;
            }
            if view.pii_state.as_deref() == Some("confirmed") {
                pii_confirmed_count += 1;
            } else if view.pii_state.as_deref() == Some("suspected") {
                pii_suspected_count += 1;
            }
            if !view.meaning.trim().is_empty() {
                covered += 1;
            }
            if view
                .source_comment
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
            {
                raw_comment_fields += 1;
            }
            if view.draft_state == "prefill" || view.draft_state == "translation_pending" {
                drafts += 1;
            }
        }
        let col_names: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
        let table_level =
            effective_table_security_level(&table.name, &col_names, Some(&data.governance))
                .map(|level| level.as_str().to_string());
        let table_gov = lookup_table_governance(&data.governance, &table.name);
        tables.push(CatalogTable {
            name: table.name.clone(),
            schema,
            kind: table.kind.clone(),
            comment: table.comment.clone(),
            prefix: table_prefix(&table.name),
            column_count: table.columns.len(),
            confirmed_count: table_confirmed,
            missing_count: table_missing,
            issue_count: issue_ids
                .get(&table.name)
                .map(|hits| hits.len())
                .unwrap_or(0),
            security_level: table_level,
            owner: table_gov.and_then(|g| g.owner.clone()),
            domain: table_gov.and_then(|g| g.domain.clone()),
            tags: table_gov.map(|g| g.tags.clone()).unwrap_or_default(),
            pii_confirmed_count,
            pii_suspected_count,
        });
    }
    let issues: HashMap<String, Vec<TableIssue>> = issue_ids
        .into_iter()
        .map(|(name, hits)| {
            let rows = hits
                .into_iter()
                .filter_map(|index| data.issue_mentions.get(index))
                .map(|issue| TableIssue {
                    id: issue.id.clone(),
                    kind: issue.kind.clone(),
                    severity: issue.severity.clone(),
                    summary: issue.summary.clone(),
                })
                .collect();
            (name, rows)
        })
        .collect();
    let coverage_pct = dbcanon_core::gate::round_pct_1dec(covered, fields, 0.0);
    let raw_comment_coverage_pct =
        dbcanon_core::gate::round_pct_1dec(raw_comment_fields, fields, 0.0);
    let counts = CatalogCounts {
        tables: tables.iter().filter(|item| item.kind == "table").count(),
        views: tables.iter().filter(|item| item.kind == "view").count(),
        fields,
        confirmed_fields: confirmed,
        covered_fields: covered,
        coverage_pct,
        raw_comment_fields,
        raw_comment_coverage_pct,
        issues: data.issue_mentions.len(),
        drafts_pending: drafts,
    };
    let mut sql_lines: Vec<(String, Vec<String>)> = Vec::new();
    if let Ok(stored) = data.paths.load_sql_documents() {
        for document in &stored.documents {
            let path = document
                .relative_path
                .clone()
                .unwrap_or_else(|| document.source_name.clone());
            let lines: Vec<String> = document.text.lines().map(|line| line.to_string()).collect();
            sql_lines.push((path, lines));
        }
    }
    CatalogIndex {
        tables,
        counts,
        columns,
        issues,
        column_sets,
        sql_lines,
        db_type: data
            .paths
            .load_meta()
            .ok()
            .map(|meta| meta.db_type.as_str().to_string()),
    }
}
