use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use dbcanon_core::project::ProjectPaths;
use dbcanon_export::registry::RegistryDocument;
use dbcanon_types::annotations::AnnotationSource;
use dbcanon_types::governance::{
    effective_table_security_level, lookup_table_governance, resolve_column_governance,
    EffectiveColumnGovernance, GovernanceDocument, MaskPolicy, PiiCategory, PiiState,
    SecurityLevel, TableGovernance,
};
use dbcanon_types::{ColumnMeta, DbCanonError, ExportLang, TableMeta};
use serde::{Deserialize, Serialize};

use crate::command_result;

#[derive(Debug, Clone, Deserialize)]
pub struct ProjectRootInput {
    pub project_root: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CatalogFieldsInput {
    pub project_root: String,
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub table: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub offset: usize,
    #[serde(default)]
    pub limit: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TableDetailInput {
    pub project_root: String,
    pub table: String,
    #[serde(default)]
    pub include_ignored: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogColumn {
    pub table: String,
    pub schema: String,
    pub table_kind: String,
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub primary_key: bool,
    pub unique: bool,
    pub source_comment: Option<String>,
    pub comment_source: Option<String>,
    pub concept_id: Option<String>,
    pub concept_name: Option<String>,
    pub status: String,
    pub draft_state: String,
    pub draft_comment: Option<String>,
    pub confirmed_note: Option<String>,
    pub meaning: String,
    pub missing: bool,
    pub security_level: Option<String>,
    pub pii_state: Option<String>,
    pub pii_category: Option<String>,
    pub mask_policy: String,
    pub note_updated_at: Option<String>,
    pub note_updated_by: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogTable {
    pub name: String,
    pub schema: String,
    pub kind: String,
    pub comment: Option<String>,
    pub prefix: String,
    pub column_count: usize,
    pub confirmed_count: usize,
    pub missing_count: usize,
    pub issue_count: usize,
    pub security_level: Option<String>,
    pub owner: Option<String>,
    pub domain: Option<String>,
    pub tags: Vec<String>,
    pub pii_confirmed_count: usize,
    pub pii_suspected_count: usize,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct CatalogCounts {
    pub tables: usize,
    pub views: usize,
    pub fields: usize,
    pub confirmed_fields: usize,
    pub covered_fields: usize,
    pub coverage_pct: f64,
    pub raw_comment_fields: usize,
    pub raw_comment_coverage_pct: f64,
    pub issues: usize,
    pub drafts_pending: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogOverview {
    pub ready: bool,
    pub message: String,
    pub db_type: Option<String>,
    pub tables: Vec<CatalogTable>,
    pub counts: CatalogCounts,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogFieldPage {
    pub total: usize,
    pub matched: usize,
    pub offset: usize,
    pub limit: usize,
    pub rows: Vec<CatalogColumn>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RelatedColumn {
    pub name: String,
    pub role: String,
    pub declared: bool,
    pub meaning: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RelatedTable {
    pub name: String,
    pub kind: String,
    pub shared: Vec<String>,
    pub source: String,
    pub direction: String,
    pub columns: Vec<RelatedColumn>,
    pub decision: String,
    pub strength: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct TableIssue {
    pub id: String,
    pub kind: String,
    pub severity: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SqlReference {
    pub path: String,
    pub line: usize,
    pub snippet: String,
}

const TABLE_NOTE_COLUMN: &str = "__table__";

#[derive(Debug, Clone, Serialize)]
pub struct TableDetail {
    pub table: CatalogTable,
    pub columns: Vec<CatalogColumn>,
    pub related: Vec<RelatedTable>,
    pub downstream_views: Vec<String>,
    pub downstream_sql: Vec<SqlReference>,
    pub issues: Vec<TableIssue>,
    pub relation_ignored: usize,
    pub table_note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InventoryFile {
    pub path: String,
    pub group: String,
    pub bytes: u64,
    pub preview: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportInventory {
    pub ready: bool,
    pub message: String,
    pub files: Vec<InventoryFile>,
}

struct ProjectData {
    paths: ProjectPaths,
    snapshot_tables: Vec<TableMeta>,
    foreign_keys: dbcanon_types::ForeignKeys,
    registry: Option<Arc<RegistryDocument>>,
    human_notes: HashMap<(String, String), HumanNote>,
    governance: GovernanceDocument,
    issue_mentions: Vec<IssueMention>,
    index: OnceLock<CatalogIndex>,
}

impl ProjectData {
    fn catalog(&self) -> &CatalogIndex {
        self.index.get_or_init(|| build_index(self))
    }
}

fn table_parts(name: &str) -> (String, String) {
    match name.rsplit_once('.') {
        Some((schema, table)) => (schema.to_string(), table.to_string()),
        None => ("main".to_string(), name.to_string()),
    }
}

fn table_prefix(name: &str) -> String {
    match name.split_once('_') {
        Some((head, _)) if !head.is_empty() => format!("{head}_"),
        _ => String::new(),
    }
}

type ProjectCache = HashMap<PathBuf, (SystemTime, u64, Arc<ProjectData>)>;

fn project_cache() -> &'static Mutex<ProjectCache> {
    static CACHE: OnceLock<Mutex<ProjectCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn project_stamp(paths: &ProjectPaths) -> (SystemTime, u64) {
    let mut stamp = SystemTime::UNIX_EPOCH;
    let mut size = 0u64;
    for path in [
        paths.snapshot_path(),
        paths.registry_yaml_path(),
        paths.registry_json_path(),
        paths.annotations_path(),
        paths.governance_path(),
    ] {
        if let Ok(meta) = fs::metadata(&path) {
            if let Ok(modified) = meta.modified() {
                if modified > stamp {
                    stamp = modified;
                }
            }
            size += meta.len();
        }
    }
    (stamp, size)
}

fn load_project(root: &Path) -> Result<Arc<ProjectData>, DbCanonError> {
    let paths = ProjectPaths::new(root);
    if !paths.has_snapshot() {
        return Err(DbCanonError::Io(
            "no scan snapshot in project; run a scan first".to_string(),
        ));
    }
    let key = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let (stamp, size) = project_stamp(&paths);
    if let Ok(cache) = project_cache().lock() {
        if let Some((cached_stamp, cached_size, data)) = cache.get(&key) {
            if *cached_stamp == stamp && *cached_size == size {
                return Ok(Arc::clone(data));
            }
        }
    }
    let data = Arc::new(read_project(paths)?);
    if let Ok(mut cache) = project_cache().lock() {
        cache.insert(key, (stamp, size, Arc::clone(&data)));
    }
    Ok(data)
}

fn read_project(paths: ProjectPaths) -> Result<ProjectData, DbCanonError> {
    let snapshot = paths.load_snapshot()?;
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
        snapshot_tables: snapshot.catalog.tables,
        foreign_keys: snapshot.catalog.foreign_keys,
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

struct HumanNote {
    text: String,
    updated_at: Option<String>,
    updated_by: Option<String>,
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

struct IssueMention {
    id: String,
    kind: String,
    severity: String,
    summary: String,
    lower: String,
    tokens: HashSet<String>,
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

fn issue_summary(kind: &str, evidence: &[dbcanon_types::Evidence]) -> String {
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

fn line_mentions(line: &str, name: &str, bare: &str) -> bool {
    if name.contains('.') {
        let lower = line.to_lowercase();
        return lower.contains(&name.to_lowercase()) || lower.contains(&bare.to_lowercase());
    }
    line.split(|value: char| !(value.is_alphanumeric() || value == '_'))
        .any(|token| token.eq_ignore_ascii_case(name) || token.eq_ignore_ascii_case(bare))
}

struct CatalogIndex {
    tables: Vec<CatalogTable>,
    counts: CatalogCounts,
    columns: HashMap<String, Vec<CatalogColumn>>,
    issues: HashMap<String, Vec<TableIssue>>,
    column_sets: HashMap<String, HashSet<String>>,
    sql_lines: Vec<(String, Vec<String>)>,
    db_type: Option<String>,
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

#[derive(Debug, Clone, Serialize)]
pub struct ProjectStatus {
    pub project_root: String,
    pub has_snapshot: bool,
    pub scanned_at: Option<String>,
    pub snapshot_bytes: u64,
    pub registry_bytes: u64,
    pub annotations_bytes: u64,
}

#[tauri::command]
pub fn gate_status(input: ProjectRootInput) -> Result<dbcanon_core::gate::GateReport, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(PathBuf::from(root_text));
        if !paths.has_snapshot() {
            return Err(DbCanonError::InvalidInput(
                "no scan snapshot in project; run a scan first".to_string(),
            ));
        }
        let thresholds = dbcanon_core::gate::load_thresholds(&paths, None)?;
        let metrics = dbcanon_core::gate::metrics_for_project(&paths)?;
        Ok(dbcanon_core::gate::evaluate_gate(&metrics, &thresholds))
    })
}

#[tauri::command]
pub fn project_status(input: ProjectRootInput) -> Result<ProjectStatus, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(PathBuf::from(root_text));
        let has_snapshot = paths.has_snapshot();
        let mut scanned_at = paths
            .load_meta()
            .ok()
            .and_then(|meta| meta.scanned_at.clone());
        if scanned_at.is_none() && has_snapshot {
            scanned_at = fs::metadata(paths.snapshot_path())
                .and_then(|meta| meta.modified())
                .ok()
                .map(dbcanon_types::time::iso8601_utc);
        }
        let size = |path: PathBuf| fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
        Ok(ProjectStatus {
            project_root: root_text.to_string(),
            has_snapshot,
            scanned_at,
            snapshot_bytes: size(paths.snapshot_path()),
            registry_bytes: size(paths.registry_json_path()),
            annotations_bytes: size(paths.annotations_path()),
        })
    })
}

pub fn catalog_overview(input: ProjectRootInput) -> Result<CatalogOverview, String> {
    command_result(|| {
        let root = PathBuf::from(input.project_root.trim());
        match load_project(&root) {
            Ok(data) => {
                let index = data.catalog();
                Ok(CatalogOverview {
                    ready: true,
                    message: String::new(),
                    db_type: index.db_type.clone(),
                    tables: index.tables.clone(),
                    counts: index.counts.clone(),
                })
            }
            Err(error) => Ok(CatalogOverview {
                ready: false,
                message: error.to_string(),
                db_type: None,
                tables: Vec::new(),
                counts: CatalogCounts::default(),
            }),
        }
    })
}

fn matches_query(view: &CatalogColumn, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let hay = format!(
        "{} {} {} {} {} {}",
        view.table,
        view.name,
        view.data_type,
        view.source_comment.clone().unwrap_or_default(),
        view.meaning,
        view.concept_name.clone().unwrap_or_default()
    )
    .to_lowercase();
    hay.contains(needle)
}

#[tauri::command]
pub fn catalog_fields(input: CatalogFieldsInput) -> Result<CatalogFieldPage, String> {
    command_result(|| {
        let root = PathBuf::from(input.project_root.trim());
        let data = load_project(&root)?;
        let index = data.catalog();
        let needle = input.q.trim().to_lowercase();
        let table_filter = input
            .table
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let status_filter = input
            .status
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty() && *value != "all");
        let limit = if input.limit == 0 {
            60
        } else {
            input.limit.min(500)
        };
        let mut total = 0usize;
        let mut matched = 0usize;
        let mut rows: Vec<CatalogColumn> = Vec::new();
        for table in &data.snapshot_tables {
            if let Some(filter) = table_filter {
                let (_, bare) = table_parts(&table.name);
                if table.name != filter && bare != filter {
                    continue;
                }
            }
            let views = match index.columns.get(&table.name) {
                Some(views) => views,
                None => continue,
            };
            for view in views {
                total += 1;
                if !matches_query(view, &needle) {
                    continue;
                }
                let keep = match status_filter {
                    Some("missing") => view.missing,
                    Some("issues") => {
                        view.status == "conflict"
                            || view.draft_state == "none" && view.source_comment.is_none()
                    }
                    Some("confirmed") => view.status == "confirmed",
                    _ => true,
                };
                if !keep {
                    continue;
                }
                if matched >= input.offset && rows.len() < limit {
                    rows.push(view.clone());
                }
                matched += 1;
            }
        }
        Ok(CatalogFieldPage {
            total,
            matched,
            offset: input.offset,
            limit,
            rows,
        })
    })
}

fn table_matches(left: &str, right: &str) -> bool {
    let (_, left_bare) = table_parts(left);
    let (_, right_bare) = table_parts(right);
    left.eq_ignore_ascii_case(right) || left_bare.eq_ignore_ascii_case(&right_bare)
}

fn column_meaning(index: &CatalogIndex, table: &str, column: &str) -> String {
    index
        .columns
        .get(table)
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.name.eq_ignore_ascii_case(column))
        })
        .map(|row| row.meaning.trim().to_string())
        .unwrap_or_default()
}

fn find_table<'a>(tables: &'a [TableMeta], name: &str) -> Option<&'a TableMeta> {
    let (_, bare) = table_parts(name);
    tables
        .iter()
        .find(|table| table.name == name)
        .or_else(|| tables.iter().find(|table| table.name == bare))
}

#[derive(Debug, Clone, Deserialize)]
pub struct RelationMarkInput {
    pub project_root: String,
    pub table: String,
    pub other: String,
    pub status: String,
    #[serde(default)]
    pub include_ignored: bool,
}

#[tauri::command]
pub fn relation_mark(input: RelationMarkInput) -> Result<TableDetail, String> {
    command_result(|| {
        let root = PathBuf::from(input.project_root.trim());
        if input.project_root.trim().is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        crate::relations::set(&root, &input.table, &input.other, &input.status)?;
        table_detail(TableDetailInput {
            project_root: input.project_root,
            table: input.table,
            include_ignored: input.include_ignored,
        })
        .map_err(DbCanonError::InvalidInput)
    })
}

pub fn table_detail(input: TableDetailInput) -> Result<TableDetail, String> {
    command_result(|| {
        let root = PathBuf::from(input.project_root.trim());
        let data = load_project(&root)?;
        let index = data.catalog();
        let table = find_table(&data.snapshot_tables, input.table.trim()).ok_or_else(|| {
            DbCanonError::InvalidInput(format!("table not found in snapshot: {}", input.table))
        })?;
        let columns = index.columns.get(&table.name).cloned().unwrap_or_default();
        let summary = index
            .tables
            .iter()
            .find(|item| item.name == table.name)
            .cloned()
            .ok_or_else(|| DbCanonError::InvalidInput("table summary missing".to_string()))?;
        let own = index
            .column_sets
            .get(&table.name)
            .cloned()
            .unwrap_or_default();
        let decisions = crate::relations::load(&root);
        let mut related: Vec<RelatedTable> = Vec::new();
        for fk in &data.foreign_keys.constraints {
            let from_current = table_matches(&fk.from_table, &table.name);
            let to_current = table_matches(&fk.to_table, &table.name);
            if !from_current && !to_current {
                continue;
            }
            let (other_name, own_columns, other_columns, direction) = if from_current {
                (
                    fk.to_table.clone(),
                    &fk.from_columns,
                    &fk.to_columns,
                    "outbound",
                )
            } else {
                (
                    fk.from_table.clone(),
                    &fk.to_columns,
                    &fk.from_columns,
                    "inbound",
                )
            };
            let Some(other) = find_table(&data.snapshot_tables, &other_name) else {
                continue;
            };
            if table_matches(&other.name, &table.name) {
                continue;
            }
            let mut names: Vec<String> = own_columns.clone();
            for name in other_columns {
                if !names.iter().any(|item| item.eq_ignore_ascii_case(name)) {
                    names.push(name.clone());
                }
            }
            let mut columns: Vec<RelatedColumn> = Vec::new();
            for (own_name, other_name) in own_columns.iter().zip(other_columns.iter()) {
                columns.push(RelatedColumn {
                    name: own_name.clone(),
                    role: "own".to_string(),
                    declared: true,
                    meaning: column_meaning(index, &table.name, own_name),
                });
                columns.push(RelatedColumn {
                    name: other_name.clone(),
                    role: "other".to_string(),
                    declared: true,
                    meaning: column_meaning(index, &other.name, other_name),
                });
            }
            related.push(RelatedTable {
                name: other.name.clone(),
                kind: other.kind.clone(),
                strength: names.len(),
                shared: names,
                source: "declared".to_string(),
                direction: direction.to_string(),
                columns,
                decision: String::new(),
            });
        }
        for other in &data.snapshot_tables {
            if other.name == table.name {
                continue;
            }
            let Some(other_set) = index.column_sets.get(&other.name) else {
                continue;
            };
            let (small, large) = if own.len() <= other_set.len() {
                (&own, other_set)
            } else {
                (other_set, &own)
            };
            let shared: Vec<String> = small
                .iter()
                .filter(|name| large.contains(*name))
                .cloned()
                .collect();
            if shared.is_empty() {
                continue;
            }
            if let Some(existing) = related
                .iter_mut()
                .find(|item| table_matches(&item.name, &other.name))
            {
                for name in &shared {
                    if !existing
                        .shared
                        .iter()
                        .any(|item| item.eq_ignore_ascii_case(name))
                    {
                        existing.shared.push(name.clone());
                        existing.columns.push(RelatedColumn {
                            name: name.clone(),
                            role: "shared".to_string(),
                            declared: false,
                            meaning: column_meaning(index, &other.name, name),
                        });
                    }
                }
                existing.strength = existing.shared.len();
                continue;
            }
            let columns = shared
                .iter()
                .map(|name| RelatedColumn {
                    name: name.clone(),
                    role: "shared".to_string(),
                    declared: false,
                    meaning: column_meaning(index, &other.name, name),
                })
                .collect();
            related.push(RelatedTable {
                name: other.name.clone(),
                kind: other.kind.clone(),
                strength: shared.len(),
                shared,
                source: "inferred".to_string(),
                direction: "shared".to_string(),
                columns,
                decision: String::new(),
            });
        }
        related.sort_by(|left, right| {
            let rank = |item: &RelatedTable| {
                if item.source == "declared" {
                    0
                } else {
                    1
                }
            };
            rank(left)
                .cmp(&rank(right))
                .then(right.strength.cmp(&left.strength))
                .then(left.name.cmp(&right.name))
        });
        let mut relation_ignored = 0usize;
        related.retain_mut(|item| {
            let relation_key = crate::relations::key(&table.name, &item.name);
            item.decision = decisions.get(&relation_key).cloned().unwrap_or_default();
            if item.decision == "ignored" && !input.include_ignored {
                relation_ignored += 1;
                return false;
            }
            true
        });
        related.truncate(20);
        let (_, bare) = table_parts(&table.name);
        let mut downstream_sql = Vec::new();
        for (path, lines) in &index.sql_lines {
            for (position, line) in lines.iter().enumerate() {
                if !line_mentions(line, &table.name, &bare) {
                    continue;
                }
                downstream_sql.push(SqlReference {
                    path: path.clone(),
                    line: position + 1,
                    snippet: line.trim().chars().take(160).collect(),
                });
                break;
            }
            if downstream_sql.len() >= 20 {
                break;
            }
        }
        let table_issues = index.issues.get(&table.name).cloned().unwrap_or_default();
        let table_note = data
            .human_notes
            .get(&(table.name.clone(), TABLE_NOTE_COLUMN.to_string()))
            .map(|note| note.text.clone());
        Ok(TableDetail {
            table: summary,
            columns,
            related,
            downstream_views: Vec::new(),
            downstream_sql,
            issues: table_issues,
            relation_ignored,
            table_note,
        })
    })
}

fn walk_files(root: &Path, group: &str, base: &Path, out: &mut Vec<InventoryFile>) {
    if out.len() >= 240 {
        return;
    }
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|item| item.path()))
        .collect();
    paths.sort();
    for path in paths {
        if out.len() >= 240 {
            return;
        }
        if path.is_dir() {
            walk_files(&path, group, base, out);
            continue;
        }
        let bytes = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        let relative = path
            .strip_prefix(base)
            .map(|value| value.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| path.to_string_lossy().into_owned());
        let preview = if bytes <= 512 * 1024 {
            fs::read_to_string(&path)
                .ok()
                .map(|text| text.chars().take(4000).collect::<String>())
        } else {
            None
        };
        out.push(InventoryFile {
            path: relative,
            group: group.to_string(),
            bytes,
            preview,
        });
    }
}

#[tauri::command]
pub fn export_inventory(input: ProjectRootInput) -> Result<ExportInventory, String> {
    command_result(|| {
        let root = PathBuf::from(input.project_root.trim());
        let mut files = Vec::new();
        for lang in [ExportLang::Zh, ExportLang::En] {
            let report_dir = root.join(dbcanon_core::publish::report_dir_name(lang));
            if report_dir.is_dir() {
                walk_files(&report_dir, "report", &root, &mut files);
            }
            let knowledge_dir = dbcanon_core::publish::knowledge_dir_for(&root, lang);
            if knowledge_dir.is_dir() {
                walk_files(&knowledge_dir, "knowledge", &root, &mut files);
            }
        }
        let ready = !files.is_empty();
        let message = if ready {
            String::new()
        } else {
            "no exported files yet; publish or export first".to_string()
        };
        Ok(ExportInventory {
            ready,
            message,
            files,
        })
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct AnnotationSaveInput {
    pub project_root: String,
    pub table: String,
    pub column: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub actor: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AnnotationSaveResult {
    pub note: Option<String>,
    pub updated_at: Option<String>,
    pub updated_by: Option<String>,
    pub counts: CatalogCounts,
}

fn read_project_actor(root: &Path) -> Option<String> {
    let meta_path = ProjectPaths::new(root).meta_path();
    let text = std::fs::read_to_string(meta_path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value
        .get("actor")
        .and_then(|item| item.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn resolve_note_actor(root: &Path, input_actor: Option<&str>) -> Option<String> {
    if let Some(actor) = input_actor.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(actor.to_string());
    }
    if let Some(actor) = read_project_actor(root) {
        return Some(actor);
    }
    for key in ["USER", "USERNAME"] {
        if let Ok(value) = std::env::var(key) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

pub fn annotation_save(input: AnnotationSaveInput) -> Result<AnnotationSaveResult, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let root = PathBuf::from(root_text);
        let data = load_project(&root)?;
        let table = find_table(&data.snapshot_tables, &input.table)
            .ok_or_else(|| DbCanonError::InvalidInput(format!("no table named {}", input.table)))?;
        let column = input.column.trim();
        if column.is_empty() || !table.columns.iter().any(|item| item.name == column) {
            return Err(DbCanonError::InvalidInput(format!(
                "no column named {} in {}",
                input.column, table.name
            )));
        }
        let now = dbcanon_types::time::iso8601_utc(std::time::SystemTime::now());
        let actor = resolve_note_actor(&root, input.actor.as_deref());
        let paths = ProjectPaths::new(&root);
        let note = dbcanon_core::annotations::set_human_annotation_with_meta(
            &paths.annotations_path(),
            &table.name,
            column,
            input.note.as_deref(),
            Some(&now),
            actor.as_deref(),
        )?;
        sync_registry_note(
            &paths,
            &table.name,
            column,
            note.as_deref(),
            Some(&now),
            actor.as_deref(),
        )?;
        let refreshed = load_project(&root)?;
        let counts = refreshed.catalog().counts.clone();
        Ok(AnnotationSaveResult {
            note,
            updated_at: Some(now),
            updated_by: actor,
            counts,
        })
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct TableNoteSaveInput {
    pub project_root: String,
    pub table: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub actor: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TableNoteSaveResult {
    pub note: Option<String>,
    pub updated_at: Option<String>,
    pub updated_by: Option<String>,
}

#[tauri::command]
pub fn table_note_save(input: TableNoteSaveInput) -> Result<TableNoteSaveResult, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let root = PathBuf::from(root_text);
        let data = load_project(&root)?;
        let table = find_table(&data.snapshot_tables, &input.table)
            .ok_or_else(|| DbCanonError::InvalidInput(format!("no table named {}", input.table)))?;
        let now = dbcanon_types::time::iso8601_utc(std::time::SystemTime::now());
        let actor = resolve_note_actor(&root, input.actor.as_deref());
        let paths = ProjectPaths::new(&root);
        let note = dbcanon_core::annotations::set_human_annotation_with_meta(
            &paths.annotations_path(),
            &table.name,
            TABLE_NOTE_COLUMN,
            input.note.as_deref(),
            Some(&now),
            actor.as_deref(),
        )?;
        if let Ok(mut cache) = project_cache().lock() {
            let key = fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
            cache.remove(&key);
        }
        Ok(TableNoteSaveResult {
            note,
            updated_at: Some(now),
            updated_by: actor,
        })
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct GovernanceTableInput {
    pub project_root: String,
    pub table: String,
    #[serde(default)]
    pub security_level: Option<String>,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GovernanceColumnInput {
    pub project_root: String,
    pub table: String,
    pub column: String,
    #[serde(default)]
    pub security_level: Option<String>,
    #[serde(default)]
    pub pii_state: Option<String>,
    #[serde(default)]
    pub pii_category: Option<String>,
    #[serde(default)]
    pub mask_policy: Option<String>,
    #[serde(default)]
    pub reviewed_by: Option<String>,
}

pub fn governance_save_table(input: GovernanceTableInput) -> Result<TableGovernance, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let root = PathBuf::from(root_text);
        let data = load_project(&root)?;
        let table = find_table(&data.snapshot_tables, &input.table)
            .ok_or_else(|| DbCanonError::InvalidInput(format!("no table named {}", input.table)))?;
        let level = input
            .security_level
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(|v| {
                SecurityLevel::parse(v).ok_or_else(|| {
                    DbCanonError::InvalidInput(format!("invalid security level: {v}"))
                })
            })
            .transpose()?;
        let paths = ProjectPaths::new(&root);
        let saved = dbcanon_core::governance::upsert_table_governance(
            &paths.governance_path(),
            &table.name,
            level,
            input.owner.as_deref(),
            input.domain.as_deref(),
            input.tags,
        )?;
        let _ = load_project(&root)?;
        Ok(saved)
    })
}

pub fn governance_save_column(
    input: GovernanceColumnInput,
) -> Result<EffectiveColumnGovernance, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let root = PathBuf::from(root_text);
        let data = load_project(&root)?;
        let table = find_table(&data.snapshot_tables, &input.table)
            .ok_or_else(|| DbCanonError::InvalidInput(format!("no table named {}", input.table)))?;
        let column = input.column.trim();
        if column.is_empty() || !table.columns.iter().any(|item| item.name == column) {
            return Err(DbCanonError::InvalidInput(format!(
                "no column named {} in {}",
                input.column, table.name
            )));
        }
        let level = input
            .security_level
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(|v| {
                SecurityLevel::parse(v).ok_or_else(|| {
                    DbCanonError::InvalidInput(format!("invalid security level: {v}"))
                })
            })
            .transpose()?;
        let pii_state = input
            .pii_state
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(|v| {
                PiiState::parse(v)
                    .ok_or_else(|| DbCanonError::InvalidInput(format!("invalid pii state: {v}")))
            })
            .transpose()?;
        let pii_category = input
            .pii_category
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(|v| {
                PiiCategory::parse(v)
                    .ok_or_else(|| DbCanonError::InvalidInput(format!("invalid pii category: {v}")))
            })
            .transpose()?;
        let mask_policy = input
            .mask_policy
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(|v| {
                MaskPolicy::parse(v)
                    .ok_or_else(|| DbCanonError::InvalidInput(format!("invalid mask policy: {v}")))
            })
            .transpose()?;
        let paths = ProjectPaths::new(&root);
        let saved = dbcanon_core::governance::upsert_column_governance(
            &paths.governance_path(),
            &table.name,
            column,
            level,
            pii_state,
            pii_category,
            mask_policy,
            input.reviewed_by.as_deref(),
        )?;
        let _ = load_project(&root)?;
        Ok(saved)
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct GovernanceProjectInput {
    pub project_root: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExportStandardContractInput {
    pub project_root: String,
    pub format: String,
    pub source_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportStandardContractResult {
    pub format: String,
    pub output_path: String,
    pub count: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExportAiKbInput {
    pub project_root: String,
    #[serde(default)]
    pub max_security_level: Option<String>,
    #[serde(default)]
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportAiKbResult {
    pub output_dir: String,
    pub max_security_level: String,
    pub included_tables: usize,
    pub excluded_tables_by_security: usize,
    pub total_chunks: usize,
    pub total_tokens: usize,
    pub eval_pair_count: usize,
    pub profiled_enum_columns: usize,
    pub metric_chunks: usize,
    pub lineage_linked_tables: usize,
}

pub fn governance_audit(
    input: GovernanceProjectInput,
) -> Result<dbcanon_core::governance::GovernanceAuditReport, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(root_text);
        let snapshot = paths.annotated_snapshot()?;
        let doc = dbcanon_core::governance::load_governance(&paths.governance_path())?;
        Ok(dbcanon_core::governance::audit_governance(&snapshot, &doc))
    })
}

pub fn governance_prune_stale(
    input: GovernanceProjectInput,
) -> Result<dbcanon_core::governance::PruneStaleResult, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(root_text);
        let snapshot = paths.annotated_snapshot()?;
        dbcanon_core::governance::prune_stale_governance(&paths.governance_path(), &snapshot, false)
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct BatchPiiColumnTarget {
    pub table: String,
    pub column: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GovernanceBatchTriageInput {
    pub project_root: String,
    pub action: String,
    #[serde(default)]
    pub columns: Vec<BatchPiiColumnTarget>,
    #[serde(default)]
    pub tables: Vec<String>,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub security_level: Option<String>,
    #[serde(default)]
    pub mask_policy: Option<String>,
    #[serde(default)]
    pub reviewed_by: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GovernanceBatchTriageResult {
    pub action: String,
    pub updated_columns: usize,
    pub updated_tables: usize,
    pub pruned_tables: usize,
    pub pruned_columns: usize,
    pub report: dbcanon_core::governance::GovernanceAuditReport,
}

pub fn governance_batch_triage(
    input: GovernanceBatchTriageInput,
) -> Result<GovernanceBatchTriageResult, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let action = input.action.trim().to_ascii_lowercase();
        let root = PathBuf::from(root_text);
        let paths = ProjectPaths::new(&root);
        let snapshot = paths.annotated_snapshot()?;
        let gov_path = paths.governance_path();

        let parsed_level = input
            .security_level
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(|v| {
                SecurityLevel::parse(v).ok_or_else(|| {
                    DbCanonError::InvalidInput(format!("invalid security level: {v}"))
                })
            })
            .transpose()?;
        let parsed_mask = input
            .mask_policy
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(|v| {
                MaskPolicy::parse(v)
                    .ok_or_else(|| DbCanonError::InvalidInput(format!("invalid mask policy: {v}")))
            })
            .transpose()?;

        let mut updated_columns = 0usize;
        let mut updated_tables = 0usize;
        let mut pruned_tables = 0usize;
        let mut pruned_columns = 0usize;

        match action.as_str() {
            "confirm_pii" => {
                let mut ops = Vec::with_capacity(input.columns.len());
                for item in &input.columns {
                    let Some(table) = find_table(&snapshot.catalog.tables, &item.table) else {
                        continue;
                    };
                    let col_name = item.column.trim();
                    if col_name.is_empty() || !table.columns.iter().any(|c| c.name == col_name) {
                        continue;
                    }
                    ops.push(dbcanon_core::governance::BatchGovernanceOp::ConfirmPii {
                        table: table.name.clone(),
                        column: col_name.to_string(),
                        security_level: parsed_level,
                        mask_policy: parsed_mask,
                        reviewed_by: input.reviewed_by.clone(),
                    });
                }
                let res = dbcanon_core::governance::batch_upsert_governance(&gov_path, &ops)?;
                updated_columns = res.updated_columns;
            }
            "dismiss_pii" => {
                let mut ops = Vec::with_capacity(input.columns.len());
                for item in &input.columns {
                    let Some(table) = find_table(&snapshot.catalog.tables, &item.table) else {
                        continue;
                    };
                    let col_name = item.column.trim();
                    if col_name.is_empty() || !table.columns.iter().any(|c| c.name == col_name) {
                        continue;
                    }
                    ops.push(dbcanon_core::governance::BatchGovernanceOp::DismissPii {
                        table: table.name.clone(),
                        column: col_name.to_string(),
                        security_level: parsed_level,
                        reviewed_by: input.reviewed_by.clone(),
                    });
                }
                let res = dbcanon_core::governance::batch_upsert_governance(&gov_path, &ops)?;
                updated_columns = res.updated_columns;
            }
            "assign_owner" => {
                let owner_val = input
                    .owner
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                let domain_val = input
                    .domain
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                if owner_val.is_none() && domain_val.is_none() && parsed_level.is_none() {
                    return Err(DbCanonError::InvalidInput(
                        "owner, domain, or security_level is required".to_string(),
                    ));
                }
                let mut ops = Vec::with_capacity(input.tables.len());
                for tbl_name in &input.tables {
                    let Some(table) = find_table(&snapshot.catalog.tables, tbl_name) else {
                        continue;
                    };
                    ops.push(dbcanon_core::governance::BatchGovernanceOp::PatchTable {
                        table: table.name.clone(),
                        security_level: parsed_level,
                        owner: owner_val.clone(),
                        domain: domain_val.clone(),
                    });
                }
                let res = dbcanon_core::governance::batch_upsert_governance(&gov_path, &ops)?;
                updated_tables = res.updated_tables;
            }
            "prune_stale" => {
                let res =
                    dbcanon_core::governance::prune_stale_governance(&gov_path, &snapshot, false)?;
                pruned_tables = res.removed_tables.len();
                pruned_columns = res.removed_columns.len();
            }
            other => {
                return Err(DbCanonError::InvalidInput(format!(
                    "unsupported batch triage action: {other}"
                )));
            }
        }

        let _ = load_project(&root)?;
        let doc = dbcanon_core::governance::load_governance(&gov_path)?;
        let report = dbcanon_core::governance::audit_governance(&snapshot, &doc);
        Ok(GovernanceBatchTriageResult {
            action,
            updated_columns,
            updated_tables,
            pruned_tables,
            pruned_columns,
            report,
        })
    })
}

pub fn export_standard_contract(
    input: ExportStandardContractInput,
) -> Result<ExportStandardContractResult, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(root_text);
        let format = input.format.trim().to_ascii_lowercase();
        let source_name = input
            .source_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("dbcanon_source");

        match format.as_str() {
            "odcs" => {
                let snapshot = paths.annotated_snapshot()?;
                let gov = dbcanon_core::governance::load_governance(&paths.governance_path())?;
                let bundle = dbcanon_export::contracts::render_odcs_bundle(
                    &snapshot,
                    Some(&gov),
                    source_name,
                )?;
                let out_dir = paths.root.join("contracts").join("odcs");
                fs::create_dir_all(&out_dir)
                    .map_err(|e| DbCanonError::Io(format!("create {}: {e}", out_dir.display())))?;
                for (name, yaml) in &bundle {
                    let target = out_dir.join(name);
                    fs::write(&target, yaml).map_err(|e| {
                        DbCanonError::Io(format!("write {}: {e}", target.display()))
                    })?;
                }
                Ok(ExportStandardContractResult {
                    format: "odcs".to_string(),
                    output_path: out_dir.to_string_lossy().into_owned(),
                    count: bundle.len(),
                })
            }
            "dbt" => {
                let snapshot = paths.annotated_snapshot()?;
                let gov = dbcanon_core::governance::load_governance(&paths.governance_path())?;
                let yaml = dbcanon_export::contracts::render_dbt_schema_yml(
                    &snapshot,
                    Some(&gov),
                    source_name,
                )?;
                let out_file = paths.root.join("contracts").join("schema.yml");
                if let Some(parent) = out_file.parent() {
                    fs::create_dir_all(parent).map_err(|e| {
                        DbCanonError::Io(format!("create {}: {e}", parent.display()))
                    })?;
                }
                fs::write(&out_file, yaml)
                    .map_err(|e| DbCanonError::Io(format!("write {}: {e}", out_file.display())))?;
                Ok(ExportStandardContractResult {
                    format: "dbt".to_string(),
                    output_path: out_file.to_string_lossy().into_owned(),
                    count: snapshot.catalog.tables.len(),
                })
            }
            "sarif" => {
                let thresholds = dbcanon_core::gate::load_thresholds(&paths, None)?;
                let metrics = dbcanon_core::gate::metrics_for_project(&paths)?;
                let report = dbcanon_core::gate::evaluate_gate(&metrics, &thresholds);
                let sarif = dbcanon_core::gate::render_gate_sarif(&report);
                let out_file = paths.root.join("governance-gate.sarif");
                let text = serde_json::to_string_pretty(&sarif)
                    .map_err(|e| DbCanonError::Parse(format!("serialize sarif: {e}")))?;
                fs::write(&out_file, text)
                    .map_err(|e| DbCanonError::Io(format!("write {}: {e}", out_file.display())))?;
                let failed_count = report.checks.iter().filter(|c| !c.passed).count();
                Ok(ExportStandardContractResult {
                    format: "sarif".to_string(),
                    output_path: out_file.to_string_lossy().into_owned(),
                    count: failed_count,
                })
            }
            other => Err(DbCanonError::InvalidInput(format!(
                "unsupported contract format: {other}"
            ))),
        }
    })
}

pub fn export_ai_kb(input: ExportAiKbInput) -> Result<ExportAiKbResult, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let max_security_level = match input.max_security_level.as_deref() {
            Some(raw) if !raw.trim().is_empty() => {
                dbcanon_types::governance::SecurityLevel::parse(raw).ok_or_else(|| {
                    DbCanonError::InvalidInput(format!(
                        "invalid max_security_level: {raw}; expected L1, L2, L3, or L4"
                    ))
                })?
            }
            _ => dbcanon_types::governance::SecurityLevel::L4,
        };
        let lang = match input.lang.as_deref() {
            Some(raw) if !raw.trim().is_empty() => dbcanon_types::ExportLang::parse(raw)?,
            _ => dbcanon_types::ExportLang::En,
        };
        let paths = ProjectPaths::new(root_text);
        let snapshot = paths.annotated_snapshot()?;
        let gov = dbcanon_core::governance::load_governance(&paths.governance_path())?;
        let registry = paths.load_registry().ok();
        let dialect = paths
            .load_meta()
            .map(|meta| meta.dialect_name().to_string())
            .unwrap_or_else(|_| "sqlite".to_string());
        let sql_docs = paths
            .load_sql_documents()
            .map(|stored| stored.documents)
            .unwrap_or_default();
        let downstream = dbcanon_export::impact::analyze_downstream(
            &snapshot.catalog,
            &snapshot.routines,
            &dialect,
            &sql_docs,
        )
        .ok();
        let mut lineage_edges = Vec::new();
        if let Ok(entries) = dbcanon_core::lineage::list_graphs(&paths.root) {
            for entry in entries.into_iter().take(50) {
                let Ok(graph) = dbcanon_core::lineage::load_graph(&paths.root, &entry.id) else {
                    continue;
                };
                let graph_name = if graph.name.trim().is_empty() {
                    graph.id.clone()
                } else {
                    graph.name.clone()
                };
                let node_names: std::collections::BTreeMap<&str, &str> = graph
                    .nodes
                    .iter()
                    .map(|node| {
                        let label = if node.name.trim().is_empty() {
                            node.id.as_str()
                        } else {
                            node.name.as_str()
                        };
                        (node.id.as_str(), label)
                    })
                    .collect();
                for edge in &graph.edges {
                    let status = match edge.verification_status {
                        dbcanon_core::lineage::VerificationStatus::Accepted => "accepted",
                        dbcanon_core::lineage::VerificationStatus::Parsed => "parsed",
                        _ => continue,
                    };
                    let confidence_bps = match edge.confidence_level {
                        dbcanon_core::lineage::ConfidenceLevel::High => 9_000,
                        dbcanon_core::lineage::ConfidenceLevel::Medium => 6_000,
                        dbcanon_core::lineage::ConfidenceLevel::Low => 3_000,
                    };
                    if status == "parsed" && confidence_bps < 8_000 {
                        continue;
                    }
                    let source = node_names
                        .get(edge.source_node_id.as_str())
                        .copied()
                        .unwrap_or(edge.source_node_id.as_str())
                        .to_string();
                    let target = node_names
                        .get(edge.target_node_id.as_str())
                        .copied()
                        .unwrap_or(edge.target_node_id.as_str())
                        .to_string();
                    let relation_type = serde_json::to_value(edge.relation_type)
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_string))
                        .unwrap_or_else(|| "table_flow".to_string());
                    lineage_edges.push(dbcanon_export::ai_kb::AiKbLineageEdge {
                        source,
                        target,
                        relation_type,
                        verification_status: status.to_string(),
                        confidence_bps,
                        graph_name: graph_name.clone(),
                    });
                }
            }
        }
        let bundle = dbcanon_export::ai_kb::build_ai_kb_bundle_with_context(
            &snapshot,
            dbcanon_export::ai_kb::AiKbContext {
                governance: Some(&gov),
                registry: registry.as_ref(),
                downstream: downstream.as_ref(),
                lineage_edges: Some(&lineage_edges),
            },
            dbcanon_export::ai_kb::AiKbOptions {
                max_security_level,
                lang,
            },
        )?;
        let out_dir = paths.root.join("ai-kb");
        fs::create_dir_all(&out_dir)
            .map_err(|e| DbCanonError::Io(format!("create {}: {e}", out_dir.display())))?;
        dbcanon_export::write_text_atomic(
            &out_dir.join(dbcanon_export::ai_kb::CHUNKS_JSONL_FILE),
            &bundle.chunks_jsonl,
        )?;
        dbcanon_export::write_text_atomic(
            &out_dir.join(dbcanon_export::ai_kb::L0_INDEX_MD_FILE),
            &bundle.l0_index_md,
        )?;
        dbcanon_export::write_text_atomic(
            &out_dir.join(dbcanon_export::ai_kb::EVAL_PAIRS_JSONL_FILE),
            &bundle.eval_pairs_jsonl,
        )?;
        dbcanon_export::write_text_atomic(
            &out_dir.join(dbcanon_export::ai_kb::LINEAGE_SUMMARY_MD_FILE),
            &bundle.lineage_summary_md,
        )?;
        dbcanon_export::write_text_atomic(
            &out_dir.join(dbcanon_export::ai_kb::KB_MANIFEST_JSON_FILE),
            &bundle.manifest_json,
        )?;
        Ok(ExportAiKbResult {
            output_dir: out_dir.to_string_lossy().into_owned(),
            max_security_level: bundle.manifest.max_security_level,
            included_tables: bundle.manifest.included_tables,
            excluded_tables_by_security: bundle.manifest.excluded_tables_by_security,
            total_chunks: bundle.manifest.total_chunks,
            total_tokens: bundle.manifest.total_tokens,
            eval_pair_count: bundle.manifest.eval_pair_count,
            profiled_enum_columns: bundle.manifest.profiled_enum_columns,
            metric_chunks: bundle.manifest.metric_chunks,
            lineage_linked_tables: bundle.manifest.lineage_linked_tables,
        })
    })
}

fn sync_registry_note(
    paths: &ProjectPaths,
    table: &str,
    column: &str,
    note: Option<&str>,
    updated_at: Option<&str>,
    updated_by: Option<&str>,
) -> Result<(), DbCanonError> {
    let Ok(mut registry) = paths.load_registry() else {
        return Ok(());
    };
    let text = note.map(str::trim).unwrap_or_default();
    let mut changed = false;
    for mapping in registry.field_mappings.iter_mut() {
        if mapping.field.table != table || mapping.field.column != column {
            continue;
        }
        let previous_status = mapping.status;
        let previous_summary = mapping
            .evidence
            .iter()
            .rev()
            .find(|entry| {
                entry.kind == crate::confirm::CONFIRM_KIND
                    && entry.source.as_deref() == Some("manual")
            })
            .map(|entry| entry.summary.clone());
        let had_actor = mapping
            .evidence
            .iter()
            .any(|entry| entry.kind == crate::confirm::ACTOR_KIND);
        mapping.evidence.retain(|entry| {
            entry.kind != crate::confirm::CONFIRM_KIND && entry.kind != crate::confirm::ACTOR_KIND
        });
        let mut next_summary: Option<String> = None;
        if text.is_empty() {
            if mapping.status == dbcanon_types::AssetStatus::Confirmed {
                mapping.status = if mapping.concept_id.is_some() {
                    dbcanon_types::AssetStatus::Inferred
                } else {
                    dbcanon_types::AssetStatus::Pending
                };
            }
        } else {
            mapping.evidence.push(dbcanon_types::Evidence {
                kind: crate::confirm::CONFIRM_KIND.to_string(),
                summary: text.to_string(),
                source: Some("manual".to_string()),
                score: None,
                data_verified: false,
            });
            mapping.status = dbcanon_types::AssetStatus::Confirmed;
            mapping.confidence = None;
            next_summary = Some(text.to_string());
        }
        let next_updated_at = updated_at
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let next_updated_by = updated_by
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let meta_changed = (next_updated_at.is_some() && mapping.updated_at != next_updated_at)
            || (next_updated_by.is_some() && mapping.updated_by != next_updated_by);
        if let Some(at) = next_updated_at {
            mapping.updated_at = Some(at);
        }
        if let Some(by) = next_updated_by {
            mapping.updated_by = Some(by);
        }
        let actor_changed = had_actor && previous_summary.as_deref() == next_summary.as_deref();
        if previous_status != mapping.status
            || previous_summary != next_summary
            || actor_changed
            || meta_changed
        {
            changed = true;
        }
    }
    if !changed {
        return Ok(());
    }
    crate::confirm::settle_conflict_issues(&mut registry, column, text);
    registry.validate()?;
    paths.save_registry_replace(&registry)?;
    crate::registry_store::offer(paths, Arc::new(registry));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_core::project::{ProjectMeta, ProjectPaths, StoredSqlDocuments};
    use dbcanon_export::registry::RegistryDocument;
    use dbcanon_types::{
        AssetStatus, Catalog, ColumnMeta, ColumnRef, Concept, Evidence, FieldMapping, ForeignKey,
        ScanSnapshot, SourceKind, SqlDocument, TableMeta,
    };

    fn column(name: &str, data_type: &str, comment: Option<&str>, primary: bool) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable: !primary,
            comment: comment.map(str::to_string),
            primary_key: primary,
            unique: primary,
            comment_source: comment.map(|_| "database".to_string()),
        }
    }

    fn table(name: &str, kind: &str, columns: Vec<ColumnMeta>) -> TableMeta {
        TableMeta {
            name: name.to_string(),
            kind: kind.to_string(),
            comment: Some(format!("{name} comment")),
            columns,
        }
    }

    fn fixture(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-catalog-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let paths = ProjectPaths::new(&dir);
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                foreign_keys: Default::default(),
                tables: vec![
                    table(
                        "orders",
                        "table",
                        vec![
                            column("id", "bigint", Some("订单主键"), true),
                            column("member_code", "varchar", None, false),
                        ],
                    ),
                    table(
                        "members",
                        "table",
                        vec![
                            column("id", "bigint", Some("会员主键"), true),
                            column("member_code", "varchar", Some("会员编码"), false),
                        ],
                    ),
                    table(
                        "orders_view",
                        "view",
                        vec![column("member_code", "varchar", None, false)],
                    ),
                ],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let documents = StoredSqlDocuments {
            documents: vec![SqlDocument {
                source_kind: SourceKind::SqlFile,
                source_name: "refund.sql".to_string(),
                relative_path: Some("queries/refund.sql".to_string()),
                dialect: "sqlite".to_string(),
                text: "select member_code from orders where id > 0".to_string(),
            }],
            failures: Vec::new(),
        };
        paths
            .save_scan_inputs(
                &ProjectMeta::new(dbcanon_types::DriverKind::Sqlite),
                &snapshot,
                &documents,
            )
            .unwrap();
        let mut registry = RegistryDocument::new();
        registry.concepts.push(Concept {
            id: "concept-member-code".to_string(),
            name: "会员编码".to_string(),
            kind: "identifier".to_string(),
            entity: None,
            definition: Some("会员的唯一编码".to_string()),
            aliases: Vec::new(),
            status: AssetStatus::Confirmed,
            confidence: None,
        });
        registry.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "members".to_string(),
                column: "member_code".to_string(),
            },
            concept_id: Some("concept-member-code".to_string()),
            status: AssetStatus::Confirmed,
            confidence: None,
            evidence: vec![Evidence {
                kind: "manual_confirmation".to_string(),
                summary: "与会员中心对齐".to_string(),
                source: Some("manual".to_string()),
                score: None,
                data_verified: false,
            }],
            draft: None,
            updated_at: None,
            updated_by: None,
        });
        paths.save_registry_replace(&registry).unwrap();
        dir
    }

    #[test]
    fn overview_reports_counts_and_missing_comments() {
        let dir = fixture("overview");
        let overview = catalog_overview(ProjectRootInput {
            project_root: dir.to_string_lossy().into_owned(),
        })
        .unwrap();
        assert!(overview.ready);
        assert_eq!(overview.counts.tables, 2);
        assert_eq!(overview.counts.views, 1);
        assert_eq!(overview.counts.fields, 5);
        assert_eq!(overview.counts.confirmed_fields, 1);
        let orders = overview
            .tables
            .iter()
            .find(|table| table.name == "orders")
            .unwrap();
        assert_eq!(orders.column_count, 2);
        assert_eq!(orders.missing_count, 1);
        let members = overview
            .tables
            .iter()
            .find(|table| table.name == "members")
            .unwrap();
        assert_eq!(members.confirmed_count, 1);
        assert_eq!(members.missing_count, 0);
    }

    #[test]
    fn missing_snapshot_reports_honest_state() {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-catalog-empty-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let overview = catalog_overview(ProjectRootInput {
            project_root: dir.to_string_lossy().into_owned(),
        })
        .unwrap();
        assert!(!overview.ready);
        assert!(overview.message.contains("snapshot"));
        assert!(overview.tables.is_empty());
    }

    #[test]
    fn field_page_filters_and_paginates() {
        let dir = fixture("fields");
        let root = dir.to_string_lossy().into_owned();
        let page = catalog_fields(CatalogFieldsInput {
            project_root: root.clone(),
            q: "member".to_string(),
            table: None,
            status: None,
            offset: 0,
            limit: 10,
        })
        .unwrap();
        assert_eq!(page.total, 5);
        assert_eq!(page.matched, 4);
        assert!(page.rows.iter().any(|row| row.name == "member_code"));
        let missing = catalog_fields(CatalogFieldsInput {
            project_root: root.clone(),
            q: String::new(),
            table: None,
            status: Some("missing".to_string()),
            offset: 0,
            limit: 10,
        })
        .unwrap();
        assert_eq!(missing.matched, 2);
        let second = catalog_fields(CatalogFieldsInput {
            project_root: root,
            q: String::new(),
            table: Some("members".to_string()),
            status: None,
            offset: 1,
            limit: 1,
        })
        .unwrap();
        assert_eq!(second.matched, 2);
        assert_eq!(second.rows.len(), 1);
        assert_eq!(second.rows[0].name, "member_code");
    }

    #[test]
    fn table_detail_links_shared_columns_and_sql_references() {
        let dir = fixture("detail");
        let detail = table_detail(TableDetailInput {
            project_root: dir.to_string_lossy().into_owned(),
            table: "orders".to_string(),
            include_ignored: false,
        })
        .unwrap();
        assert_eq!(detail.table.name, "orders");
        assert_eq!(detail.columns.len(), 2);
        assert!(detail.related.iter().any(|item| item.name == "members"));
        assert!(detail
            .related
            .iter()
            .any(|item| item.shared.contains(&"member_code".to_string())));
        assert_eq!(detail.downstream_sql.len(), 1);
        assert_eq!(detail.downstream_sql[0].path, "queries/refund.sql");
        assert_eq!(detail.downstream_sql[0].line, 1);
        assert!(detail.downstream_views.is_empty());
    }

    #[test]
    fn table_detail_prioritizes_declared_relations_and_honors_decisions() {
        let dir = fixture("relations");
        let paths = ProjectPaths::new(&dir);
        let meta = paths.load_meta().unwrap();
        let mut snapshot = paths.load_snapshot().unwrap();
        snapshot.catalog.foreign_keys.constraints.push(ForeignKey {
            name: Some("fk_orders_member".to_string()),
            from_table: "orders".to_string(),
            from_columns: vec!["member_code".to_string()],
            to_table: "members".to_string(),
            to_columns: vec!["id".to_string()],
        });
        paths
            .save_scan_inputs(&meta, &snapshot, &StoredSqlDocuments::default())
            .unwrap();
        let root = dir.to_string_lossy().into_owned();
        let detail = table_detail(TableDetailInput {
            project_root: root.clone(),
            table: "orders".to_string(),
            include_ignored: false,
        })
        .unwrap();
        let members = detail
            .related
            .iter()
            .find(|item| item.name == "members")
            .unwrap();
        assert_eq!(members.source, "declared");
        assert_eq!(members.direction, "outbound");
        assert!(members.columns.iter().any(|item| item.declared));

        relation_mark(RelationMarkInput {
            project_root: root.clone(),
            table: "orders".to_string(),
            other: "members".to_string(),
            status: "ignored".to_string(),
            include_ignored: false,
        })
        .unwrap();
        let hidden = table_detail(TableDetailInput {
            project_root: root.clone(),
            table: "orders".to_string(),
            include_ignored: false,
        })
        .unwrap();
        assert!(!hidden.related.iter().any(|item| item.name == "members"));
        assert_eq!(hidden.relation_ignored, 1);
        let shown = table_detail(TableDetailInput {
            project_root: root,
            table: "orders".to_string(),
            include_ignored: true,
        })
        .unwrap();
        let ignored = shown
            .related
            .iter()
            .find(|item| item.name == "members")
            .unwrap();
        assert_eq!(ignored.decision, "ignored");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn inventory_lists_published_files_with_preview() {
        let dir = fixture("inventory");
        let paths = ProjectPaths::new(&dir);
        fs::create_dir_all(paths.report_dir()).unwrap();
        fs::write(paths.report_dir().join("01-overview.md"), "# 概览").unwrap();
        let inventory = export_inventory(ProjectRootInput {
            project_root: dir.to_string_lossy().into_owned(),
        })
        .unwrap();
        assert!(inventory.ready);
        let report = inventory
            .files
            .iter()
            .find(|file| file.path.ends_with("01-overview.md"))
            .unwrap();
        assert_eq!(report.group, "report");
        assert!(report.preview.as_deref().unwrap().contains("概览"));
    }

    #[test]
    fn load_project_reuses_the_cache_until_project_files_change() {
        let dir = fixture("cache");
        let first = load_project(&dir).unwrap();
        let second = load_project(&dir).unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(first.snapshot_tables.len(), 3);
        assert!(first.registry.is_some());

        let paths = ProjectPaths::new(&dir);
        paths
            .save_registry_replace(&RegistryDocument::new())
            .unwrap();
        let third = load_project(&dir).unwrap();
        assert!(!Arc::ptr_eq(&first, &third));
        assert_eq!(
            third
                .registry
                .as_ref()
                .map(|registry| registry.concepts.len()),
            Some(0)
        );
    }

    #[test]
    fn annotation_save_notes_fields_without_concept_and_updates_coverage() {
        let dir = fixture("notesave");
        let root = dir.to_string_lossy().into_owned();
        let before = catalog_overview(ProjectRootInput {
            project_root: root.clone(),
        })
        .unwrap();

        let saved = annotation_save(AnnotationSaveInput {
            project_root: root.clone(),
            table: "orders".to_string(),
            column: "member_code".to_string(),
            note: Some("下单会员编号".to_string()),
            actor: None,
        })
        .unwrap();
        assert_eq!(saved.note.as_deref(), Some("下单会员编号"));
        assert!(saved.counts.covered_fields > before.counts.covered_fields);

        let detail = table_detail(TableDetailInput {
            project_root: root.clone(),
            table: "orders".to_string(),
            include_ignored: false,
        })
        .unwrap();
        let column = detail
            .columns
            .iter()
            .find(|item| item.name == "member_code")
            .unwrap();
        assert!(column.concept_id.is_none());
        assert_eq!(column.confirmed_note.as_deref(), Some("下单会员编号"));
        assert_eq!(column.meaning, "下单会员编号");
        assert_eq!(column.status, "confirmed");
        assert!(!column.missing);

        let cleared = annotation_save(AnnotationSaveInput {
            project_root: root.clone(),
            table: "orders".to_string(),
            column: "member_code".to_string(),
            note: None,
            actor: None,
        })
        .unwrap();
        assert!(cleared.note.is_none());
        let detail = table_detail(TableDetailInput {
            project_root: root,
            table: "orders".to_string(),
            include_ignored: false,
        })
        .unwrap();
        let column = detail
            .columns
            .iter()
            .find(|item| item.name == "member_code")
            .unwrap();
        assert!(column.confirmed_note.is_none());
        assert!(column.missing);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn project_status_reports_the_stored_scan_time() {
        let dir = fixture("status");
        let status = project_status(ProjectRootInput {
            project_root: dir.to_string_lossy().into_owned(),
        })
        .unwrap();
        assert!(status.has_snapshot);
        assert!(status.scanned_at.is_some());
        assert!(status.snapshot_bytes > 0);
        assert!(status.registry_bytes > 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn project_status_falls_back_to_the_snapshot_mtime() {
        let dir = fixture("status-mtime");
        let paths = ProjectPaths::new(&dir);
        let mut meta = paths.load_meta().unwrap();
        meta.scanned_at = None;
        fs::write(
            paths.meta_path(),
            serde_json::to_string_pretty(&meta).unwrap(),
        )
        .unwrap();
        let status = project_status(ProjectRootInput {
            project_root: dir.to_string_lossy().into_owned(),
        })
        .unwrap();
        assert!(status.scanned_at.is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn annotation_save_rejects_unknown_column() {
        let dir = fixture("notemiss");
        let error = annotation_save(AnnotationSaveInput {
            project_root: dir.to_string_lossy().into_owned(),
            table: "orders".to_string(),
            column: "nope".to_string(),
            note: Some("x".to_string()),
            actor: None,
        })
        .unwrap_err();
        assert!(error.contains("nope"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn annotation_save_persists_updated_at_and_backward_compat_yaml() {
        let legacy_yaml = "tables:\n  orders:\n    columns:\n      member_code:\n        comment: legacy note\n        source: human\n        confirmed: true\n";
        let legacy_entries = dbcanon_core::annotations::parse_annotations(legacy_yaml).unwrap();
        assert_eq!(legacy_entries.len(), 1);
        assert_eq!(legacy_entries[0].comment.as_deref(), Some("legacy note"));
        assert!(legacy_entries[0].updated_at.is_none());
        assert!(legacy_entries[0].updated_by.is_none());

        let legacy_mapping_json = r#"{"field":{"table":"orders","column":"member_code"},"concept_id":null,"status":"Pending","confidence":null,"evidence":[]}"#;
        let legacy_mapping: FieldMapping = serde_json::from_str(legacy_mapping_json).unwrap();
        assert!(legacy_mapping.updated_at.is_none());
        assert!(legacy_mapping.updated_by.is_none());

        let dir = fixture("notemeta");
        let root = dir.to_string_lossy().into_owned();
        let paths = ProjectPaths::new(&dir);
        fs::write(&paths.annotations_path(), legacy_yaml).unwrap();

        let saved = annotation_save(AnnotationSaveInput {
            project_root: root.clone(),
            table: "members".to_string(),
            column: "member_code".to_string(),
            note: Some("会员业务说明".to_string()),
            actor: Some("alice".to_string()),
        })
        .unwrap();
        assert!(saved.updated_at.is_some());
        assert_eq!(saved.updated_by.as_deref(), Some("alice"));

        let detail = table_detail(TableDetailInput {
            project_root: root.clone(),
            table: "members".to_string(),
            include_ignored: false,
        })
        .unwrap();
        let col = detail
            .columns
            .iter()
            .find(|item| item.name == "member_code")
            .unwrap();
        assert_eq!(col.note_updated_at.as_deref(), saved.updated_at.as_deref());
        assert_eq!(col.note_updated_by.as_deref(), Some("alice"));

        let registry = paths.load_registry().unwrap();
        let mapping = registry
            .field_mappings
            .iter()
            .find(|item| item.field.table == "members" && item.field.column == "member_code")
            .unwrap();
        assert_eq!(mapping.updated_at.as_deref(), saved.updated_at.as_deref());
        assert_eq!(mapping.updated_by.as_deref(), Some("alice"));

        let fields = catalog_fields(CatalogFieldsInput {
            project_root: root,
            q: "member_code".to_string(),
            table: Some("members".to_string()),
            status: Some("all".to_string()),
            offset: 0,
            limit: 20,
        })
        .unwrap();
        let row = fields
            .rows
            .iter()
            .find(|item| item.name == "member_code")
            .unwrap();
        assert_eq!(row.note_updated_at.as_deref(), saved.updated_at.as_deref());
        assert_eq!(row.note_updated_by.as_deref(), Some("alice"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn annotation_note_and_registry_confirmation_stay_in_sync_everywhere() {
        let dir = fixture("notesync");
        let root = dir.to_string_lossy().into_owned();
        let saved = annotation_save(AnnotationSaveInput {
            project_root: root.clone(),
            table: "members".to_string(),
            column: "member_code".to_string(),
            note: Some("会员编号（人工）".to_string()),
            actor: None,
        })
        .unwrap();
        assert_eq!(saved.note.as_deref(), Some("会员编号（人工）"));

        let registry = ProjectPaths::new(&dir).load_registry().unwrap();
        let mapping = registry
            .field_mappings
            .iter()
            .find(|item| item.field.table == "members" && item.field.column == "member_code")
            .unwrap();
        assert_eq!(mapping.status, AssetStatus::Confirmed);
        let summary = mapping
            .evidence
            .iter()
            .rev()
            .find(|entry| entry.kind == "manual_confirmation")
            .map(|entry| entry.summary.as_str());
        assert_eq!(summary, Some("会员编号（人工）"));

        let detail = table_detail(TableDetailInput {
            project_root: root.clone(),
            table: "members".to_string(),
            include_ignored: false,
        })
        .unwrap();
        let column = detail
            .columns
            .iter()
            .find(|item| item.name == "member_code")
            .unwrap();
        assert_eq!(column.meaning, "会员编号（人工）");
        assert_eq!(column.confirmed_note.as_deref(), Some("会员编号（人工）"));
        assert_eq!(column.status, "confirmed");

        let dictionary = catalog_fields(CatalogFieldsInput {
            project_root: root.clone(),
            q: "member_code".to_string(),
            table: Some("members".to_string()),
            status: None,
            offset: 0,
            limit: 10,
        })
        .unwrap();
        let row = dictionary
            .rows
            .iter()
            .find(|item| item.name == "member_code")
            .unwrap();
        assert_eq!(row.meaning, column.meaning);
        assert_eq!(row.status, column.status);

        let cleared = annotation_save(AnnotationSaveInput {
            project_root: root.clone(),
            table: "members".to_string(),
            column: "member_code".to_string(),
            note: None,
            actor: None,
        })
        .unwrap();
        assert!(cleared.note.is_none());
        let registry = ProjectPaths::new(&dir).load_registry().unwrap();
        let mapping = registry
            .field_mappings
            .iter()
            .find(|item| item.field.table == "members" && item.field.column == "member_code")
            .unwrap();
        assert!(mapping
            .evidence
            .iter()
            .all(|entry| entry.kind != "manual_confirmation"));
        let detail = table_detail(TableDetailInput {
            project_root: root,
            table: "members".to_string(),
            include_ignored: false,
        })
        .unwrap();
        let column = detail
            .columns
            .iter()
            .find(|item| item.name == "member_code")
            .unwrap();
        assert!(column.confirmed_note.is_none());
        assert_eq!(column.meaning, "会员编码");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn issue_summary_reads_naturally_for_same_name_conflicts() {
        let evidence = vec![
            Evidence {
                kind: "summary".to_string(),
                summary: "字段名 ANBWA：4 个字段、4 个表、2 种含义、3 个字段对".to_string(),
                source: None,
                score: Some(0.6),
                data_verified: false,
            },
            Evidence {
                kind: "comment".to_string(),
                summary: "含义「Trans.type」：3 个字段（如 BSEG.ANBWA）".to_string(),
                source: Some("BSEG.ANBWA".to_string()),
                score: Some(0.6),
                data_verified: false,
            },
            Evidence {
                kind: "comment".to_string(),
                summary: "含义「资产业务类型」：1 个字段（如 ODS_RT_FI_BSEG.ANBWA）".to_string(),
                source: Some("ODS_RT_FI_BSEG.ANBWA".to_string()),
                score: Some(0.6),
                data_verified: false,
            },
        ];
        let summary = issue_summary("same_name_different_meaning", &evidence);
        assert_eq!(
            summary,
            "字段名 ANBWA 在 4 个表里存在 2 种不同含义：「Trans.type」 3 个字段（如 BSEG.ANBWA）；「资产业务类型」 1 个字段（如 ODS_RT_FI_BSEG.ANBWA）。"
        );
        let generic = issue_summary(
            "semantic_mismatch",
            &[
                Evidence {
                    kind: "semantic_mismatch".to_string(),
                    summary: "orders.order_id 注释「订单号」；样本出现重复值".to_string(),
                    source: Some("orders.order_id".to_string()),
                    score: None,
                    data_verified: false,
                },
                Evidence {
                    kind: "semantic_signature".to_string(),
                    summary: "abc123".to_string(),
                    source: None,
                    score: None,
                    data_verified: false,
                },
            ],
        );
        assert_eq!(generic, "orders.order_id 注释「订单号」；样本出现重复值");
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct GovernanceAuditLogView {
    pub pii_ignore: Vec<String>,
    pub audit_log: Vec<dbcanon_types::governance::GovernanceAuditEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GovernancePiiIgnoreInput {
    pub project_root: String,
    pub pattern: String,
}

pub fn governance_conflicts(
    input: GovernanceProjectInput,
) -> Result<Vec<dbcanon_core::governance::GovernanceConflict>, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(root_text);
        let snapshot = paths.annotated_snapshot()?;
        let doc = dbcanon_core::governance::load_governance(&paths.governance_path())?;
        Ok(dbcanon_core::governance::diagnose_governance_conflicts(
            &snapshot, &doc,
        ))
    })
}

fn audit_log_view(
    mut doc: dbcanon_types::governance::GovernanceDocument,
) -> GovernanceAuditLogView {
    doc.audit_log.reverse();
    GovernanceAuditLogView {
        pii_ignore: doc.pii_ignore,
        audit_log: doc.audit_log,
    }
}

pub fn governance_audit_log(
    input: GovernanceProjectInput,
) -> Result<GovernanceAuditLogView, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(root_text);
        let doc = dbcanon_core::governance::load_governance(&paths.governance_path())?;
        Ok(audit_log_view(doc))
    })
}

pub fn governance_add_pii_ignore(
    input: GovernancePiiIgnoreInput,
) -> Result<GovernanceAuditLogView, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        let pattern = input.pattern.trim().to_string();
        if root_text.is_empty() || pattern.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root and pattern are required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(root_text);
        let gov_path = paths.governance_path();
        let mut doc = dbcanon_core::governance::load_governance(&gov_path)?;
        if !doc
            .pii_ignore
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&pattern))
        {
            doc.pii_ignore.push(pattern.clone());
            doc.record_audit(
                "add_pii_ignore",
                1,
                format!("added pii_ignore pattern '{pattern}'"),
                None,
                Some(dbcanon_types::time::now_iso8601()),
            );
            dbcanon_core::governance::save_governance(&gov_path, &doc)?;
        }
        Ok(audit_log_view(doc))
    })
}

pub fn governance_remove_pii_ignore(
    input: GovernancePiiIgnoreInput,
) -> Result<GovernanceAuditLogView, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        let pattern = input.pattern.trim();
        if root_text.is_empty() || pattern.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root and pattern are required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(root_text);
        let gov_path = paths.governance_path();
        let mut doc = dbcanon_core::governance::load_governance(&gov_path)?;
        let before = doc.pii_ignore.len();
        doc.pii_ignore
            .retain(|existing| !existing.eq_ignore_ascii_case(pattern));
        if doc.pii_ignore.len() != before {
            doc.record_audit(
                "remove_pii_ignore",
                1,
                format!("removed pii_ignore pattern '{pattern}'"),
                None,
                Some(dbcanon_types::time::now_iso8601()),
            );
            dbcanon_core::governance::save_governance(&gov_path, &doc)?;
        }
        Ok(audit_log_view(doc))
    })
}

#[cfg(test)]
mod table_note_tests {
    use super::*;
    use dbcanon_types::{Catalog, ColumnMeta, ScanSnapshot, TableMeta};

    #[test]
    fn table_note_save_round_trips_into_table_detail() {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-table-note-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let paths = ProjectPaths::new(&dir);
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                foreign_keys: Default::default(),
                tables: vec![TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![ColumnMeta {
                        name: "id".to_string(),
                        data_type: "bigint".to_string(),
                        nullable: false,
                        comment: None,
                        primary_key: true,
                        unique: true,
                        comment_source: None,
                    }],
                }],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        fs::create_dir_all(paths.snapshot_path().parent().unwrap()).unwrap();
        fs::write(
            paths.snapshot_path(),
            serde_json::to_string_pretty(&snapshot).unwrap(),
        )
        .unwrap();

        let saved = table_note_save(TableNoteSaveInput {
            project_root: dir.to_string_lossy().to_string(),
            table: "orders".to_string(),
            note: Some("core order header".to_string()),
            actor: Some("alice".to_string()),
        })
        .unwrap();
        assert_eq!(saved.note.as_deref(), Some("core order header"));
        assert_eq!(saved.updated_by.as_deref(), Some("alice"));

        let detail = table_detail(TableDetailInput {
            project_root: dir.to_string_lossy().to_string(),
            table: "orders".to_string(),
            include_ignored: false,
        })
        .unwrap();
        assert_eq!(detail.table_note.as_deref(), Some("core order header"));
        assert!(detail
            .columns
            .iter()
            .all(|col| col.name != TABLE_NOTE_COLUMN));

        let updated = table_note_save(TableNoteSaveInput {
            project_root: dir.to_string_lossy().to_string(),
            table: "orders".to_string(),
            note: Some("core order record".to_string()),
            actor: Some("bob".to_string()),
        })
        .unwrap();
        assert_eq!(updated.note.as_deref(), Some("core order record"));
        let detail_after_update = table_detail(TableDetailInput {
            project_root: dir.to_string_lossy().to_string(),
            table: "orders".to_string(),
            include_ignored: false,
        })
        .unwrap();
        assert_eq!(
            detail_after_update.table_note.as_deref(),
            Some("core order record")
        );

        let cleared = table_note_save(TableNoteSaveInput {
            project_root: dir.to_string_lossy().to_string(),
            table: "orders".to_string(),
            note: Some("   ".to_string()),
            actor: Some("bob".to_string()),
        })
        .unwrap();
        assert!(cleared.note.is_none());
        let detail_after_clear = table_detail(TableDetailInput {
            project_root: dir.to_string_lossy().to_string(),
            table: "orders".to_string(),
            include_ignored: false,
        })
        .unwrap();
        assert!(detail_after_clear.table_note.is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
