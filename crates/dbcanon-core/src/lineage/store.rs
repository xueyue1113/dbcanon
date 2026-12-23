//! Local storage of lineage graphs below a project root: `lineage/<id>.json` plus an index.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_types::digest::sha256_hex;
use dbcanon_types::time::now_iso8601;
use dbcanon_types::DbCanonError;

use crate::lineage::model::{
    GraphStatus, LineageFileChange, LineageGraph, LineageIndex, LineageIndexEntry,
    LineageIndexFile, LineageReview, LineageReviewAction, LineageStaleInfo, StaleChange,
    VerificationStatus, LINEAGE_DIR, LINEAGE_INDEX_FILE, LINEAGE_INDEX_VERSION, SCHEMA_VERSION,
};
use crate::lineage::quality::build_quality;

const ID_MAX: usize = 96;
const SEARCH_DEPTH: usize = 4;
const SKIPPED_DIRS: [&str; 6] = ["lineage", ".git", "target", "node_modules", ".hg", ".svn"];

/// Paths of the lineage store below a project root.
#[derive(Debug, Clone)]
pub struct LineagePaths {
    root: PathBuf,
}

impl LineagePaths {
    pub fn new(project_root: impl AsRef<Path>) -> Self {
        Self {
            root: project_root.as_ref().to_path_buf(),
        }
    }

    pub fn dir(&self) -> PathBuf {
        self.root.join(LINEAGE_DIR)
    }

    pub fn index_path(&self) -> PathBuf {
        self.dir().join(LINEAGE_INDEX_FILE)
    }

    pub fn graph_path(&self, id: &str) -> Result<PathBuf, DbCanonError> {
        validate_id(id)?;
        Ok(self.dir().join(format!("{id}.json")))
    }

    pub fn ensure_dir(&self) -> Result<(), DbCanonError> {
        fs::create_dir_all(self.dir()).map_err(io_error)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
}

fn io_error(error: std::io::Error) -> DbCanonError {
    DbCanonError::Io(error.to_string())
}

fn validate_id(id: &str) -> Result<(), DbCanonError> {
    let valid = !id.is_empty()
        && id.len() <= ID_MAX
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
        && !id.contains("..");
    if valid {
        Ok(())
    } else {
        Err(DbCanonError::InvalidInput(format!(
            "not a lineage record id: {id}"
        )))
    }
}

/// Deterministic id for one analysis run; identical inputs saved in the same second collide on
/// purpose so that saving twice stays idempotent.
pub fn generate_id(graph: &LineageGraph) -> String {
    let mut seed = String::new();
    seed.push_str(&graph.name);
    seed.push('|');
    seed.push_str(&graph.created_at);
    for file in &graph.files {
        seed.push('|');
        seed.push_str(&file.name);
        seed.push(':');
        seed.push_str(&file.sha256);
    }
    let digest = sha256_hex(seed.as_bytes());
    format!(
        "lg-{}-{}",
        compact_timestamp(&graph.created_at),
        &digest[..8]
    )
}

fn compact_timestamp(stamp: &str) -> String {
    let digits: String = stamp.chars().filter(|ch| ch.is_ascii_digit()).collect();
    if digits.len() >= 14 {
        digits[..14].to_string()
    } else {
        "00000000000000".to_string()
    }
}

pub fn load_index(paths: &LineagePaths) -> Result<LineageIndex, DbCanonError> {
    let path = paths.index_path();
    if !path.is_file() {
        return Ok(LineageIndex::default());
    }
    let text = fs::read_to_string(&path).map_err(io_error)?;
    if text.trim().is_empty() {
        return Ok(LineageIndex::default());
    }
    let mut index: LineageIndex = serde_json::from_str(&text)
        .map_err(|error| DbCanonError::Parse(format!("lineage index: {error}")))?;
    if index.version == 0 {
        index.version = LINEAGE_INDEX_VERSION;
    }
    Ok(index)
}

fn write_atomic(path: &Path, text: &str) -> Result<(), DbCanonError> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or(0);
    let temp = path.with_extension(format!("json.tmp.{}.{}", std::process::id(), nanos));
    fs::write(&temp, text).map_err(io_error)?;
    if let Err(first_err) = fs::rename(&temp, path) {
        if path.exists() {
            let _ = fs::remove_file(path);
            if let Err(second_err) = fs::rename(&temp, path) {
                let _ = fs::remove_file(&temp);
                return Err(io_error(second_err));
            }
        } else {
            let _ = fs::remove_file(&temp);
            return Err(io_error(first_err));
        }
    }
    Ok(())
}

/// Sorts nodes, edges, and issues deterministically to prevent noisy Git diffs.
pub fn sort_graph_deterministic(graph: &mut LineageGraph) {
    graph.nodes.sort_by(|left, right| left.id.cmp(&right.id));
    graph.edges.sort_by(|left, right| {
        (
            left.source_node_id.as_str(),
            left.target_node_id.as_str(),
            left.source_field_id.as_deref().unwrap_or(""),
            left.target_field_id.as_deref().unwrap_or(""),
            left.id.as_str(),
        )
            .cmp(&(
                right.source_node_id.as_str(),
                right.target_node_id.as_str(),
                right.source_field_id.as_deref().unwrap_or(""),
                right.target_field_id.as_deref().unwrap_or(""),
                right.id.as_str(),
            ))
    });
    graph.issues.sort_by(|left, right| {
        (
            left.code.as_str(),
            left.file_id.as_deref().unwrap_or(""),
            left.line.unwrap_or(0),
            left.message.as_str(),
            left.id.as_str(),
        )
            .cmp(&(
                right.code.as_str(),
                right.file_id.as_deref().unwrap_or(""),
                right.line.unwrap_or(0),
                right.message.as_str(),
                right.id.as_str(),
            ))
    });
}

fn write_index(paths: &LineagePaths, index: &LineageIndex) -> Result<(), DbCanonError> {
    paths.ensure_dir()?;
    let mut ordered = index.clone();
    ordered.entries.sort_by(|left, right| {
        right
            .updated_at
            .cmp(&left.updated_at)
            .then_with(|| left.id.cmp(&right.id))
    });
    let text = serde_json::to_string_pretty(&ordered)
        .map_err(|error| DbCanonError::Parse(format!("lineage index: {error}")))?;
    write_atomic(&paths.index_path(), &text)
}

/// Builds the list entry that mirrors a stored graph.
pub fn index_entry(graph: &LineageGraph, previous_id: Option<String>) -> LineageIndexEntry {
    LineageIndexEntry {
        id: graph.id.clone(),
        name: graph.name.clone(),
        created_at: graph.created_at.clone(),
        updated_at: graph.updated_at.clone(),
        status: graph.status,
        files: graph
            .files
            .iter()
            .map(|file| LineageIndexFile {
                name: file.name.clone(),
                sha256: file.sha256.clone(),
                kind: file.kind,
            })
            .collect(),
        node_count: graph.nodes.len(),
        edge_count: graph.edges.len(),
        issue_count: graph.issues.len(),
        edges_parsed: graph.quality.edges_parsed,
        edges_inferred: graph.quality.edges_inferred,
        edges_review_required: graph.quality.edges_review_required,
        coverage_note: graph.quality.coverage_note.clone(),
        previous_id,
    }
}

/// Saves a graph and refreshes the index entry; the same id overwrites in place.
pub fn save_graph(
    project_root: &Path,
    name: &str,
    graph: &mut LineageGraph,
) -> Result<LineageIndexEntry, DbCanonError> {
    let paths = LineagePaths::new(project_root);
    paths.ensure_dir()?;
    let now = now_iso8601();
    if graph.schema_version.is_empty() {
        graph.schema_version = SCHEMA_VERSION.to_string();
    }
    if !name.trim().is_empty() {
        graph.name = name.trim().to_string();
    }
    if graph.name.trim().is_empty() {
        graph.name = "lineage".to_string();
    }
    if graph.created_at.is_empty() {
        graph.created_at = now.clone();
    }
    graph.updated_at = now;
    if graph.id.is_empty() {
        graph.id = generate_id(graph);
    }
    validate_id(&graph.id)?;
    graph.status = GraphStatus::Saved;
    sort_graph_deterministic(graph);

    let text = serde_json::to_string_pretty(graph)
        .map_err(|error| DbCanonError::Parse(format!("lineage graph: {error}")))?;
    write_atomic(&paths.graph_path(&graph.id)?, &text)?;

    let mut index = load_index(&paths)?;
    let previous_id = index
        .entries
        .iter()
        .filter(|entry| entry.id != graph.id && entry.name == graph.name)
        .max_by(|left, right| left.updated_at.cmp(&right.updated_at))
        .map(|entry| entry.id.clone());
    let entry = index_entry(graph, previous_id);
    match index
        .entries
        .iter_mut()
        .find(|existing| existing.id == graph.id)
    {
        Some(existing) => *existing = entry.clone(),
        None => index.entries.push(entry.clone()),
    }
    write_index(&paths, &index)?;
    Ok(entry)
}

pub fn load_graph(project_root: &Path, id: &str) -> Result<LineageGraph, DbCanonError> {
    let paths = LineagePaths::new(project_root);
    let path = paths.graph_path(id)?;
    if !path.is_file() {
        return Err(DbCanonError::InvalidInput(format!(
            "lineage record not found: {id}"
        )));
    }
    let text = fs::read_to_string(&path).map_err(io_error)?;
    serde_json::from_str(&text)
        .map_err(|error| DbCanonError::Parse(format!("lineage graph: {error}")))
}

pub fn list_graphs(project_root: &Path) -> Result<Vec<LineageIndexEntry>, DbCanonError> {
    let paths = LineagePaths::new(project_root);
    let mut index = load_index(&paths)?;
    index.entries.sort_by(|left, right| {
        right
            .updated_at
            .cmp(&left.updated_at)
            .then_with(|| left.id.cmp(&right.id))
    });
    Ok(index.entries)
}

pub fn delete_graph(project_root: &Path, id: &str) -> Result<bool, DbCanonError> {
    let paths = LineagePaths::new(project_root);
    let path = paths.graph_path(id)?;
    let existed = path.is_file();
    if existed {
        fs::remove_file(&path).map_err(io_error)?;
    }
    let mut index = load_index(&paths)?;
    let before = index.entries.len();
    index.entries.retain(|entry| entry.id != id);
    if index.entries.len() != before {
        write_index(&paths, &index)?;
        return Ok(true);
    }
    Ok(existed)
}

/// Applies one human review action to a stored edge and rewrites the record.
pub fn review_edge(
    project_root: &Path,
    id: &str,
    review: &LineageReview,
) -> Result<LineageGraph, DbCanonError> {
    let paths = LineagePaths::new(project_root);
    let mut graph = load_graph(project_root, id)?;
    let now = now_iso8601();
    let position = graph
        .edges
        .iter()
        .position(|edge| edge.id == review.edge_id)
        .ok_or_else(|| {
            DbCanonError::InvalidInput(format!("lineage edge not found: {}", review.edge_id))
        })?;
    if let Some(field) = &review.source_field {
        let node_id = graph.edges[position].source_node_id.clone();
        let node = graph.node(&node_id).ok_or_else(|| {
            DbCanonError::InvalidInput(format!("lineage node not found: {node_id}"))
        })?;
        if crate::lineage::model::find_field(node, field).is_none() {
            return Err(DbCanonError::InvalidInput(format!(
                "field {field} does not belong to {node_id}"
            )));
        }
    }
    if let Some(field) = &review.target_field {
        let node_id = graph.edges[position].target_node_id.clone();
        let node = graph.node(&node_id).ok_or_else(|| {
            DbCanonError::InvalidInput(format!("lineage node not found: {node_id}"))
        })?;
        if crate::lineage::model::find_field(node, field).is_none() {
            return Err(DbCanonError::InvalidInput(format!(
                "field {field} does not belong to {node_id}"
            )));
        }
    }
    let previous_id = graph.edges[position].id.clone();
    {
        let edge = &mut graph.edges[position];
        if let Some(field) = &review.source_field {
            edge.source_field_id = Some(field.clone());
        }
        if let Some(field) = &review.target_field {
            edge.target_field_id = Some(field.clone());
        }
        if let Some(expression) = &review.expression {
            edge.expression = Some(expression.clone());
        }
        edge.id = crate::lineage::model::edge_id(
            &edge.source_node_id,
            &edge.target_node_id,
            edge.source_field_id.as_deref(),
            edge.target_field_id.as_deref(),
            edge.relation_type,
        );
        match review.action {
            LineageReviewAction::Accept => {
                edge.verification_status = VerificationStatus::Accepted;
                edge.reviewed_by = Some(review.actor.clone());
                edge.reviewed_at = Some(now.clone());
                edge.review_note = review.note.clone();
            }
            LineageReviewAction::Reject => {
                edge.verification_status = VerificationStatus::Rejected;
                edge.reviewed_by = Some(review.actor.clone());
                edge.reviewed_at = Some(now.clone());
                edge.review_note = review.note.clone();
            }
            LineageReviewAction::Reopen => {
                edge.verification_status = reopen_status(edge);
                edge.reviewed_by = None;
                edge.reviewed_at = None;
                edge.review_note = review.note.clone();
            }
        }
    }
    if graph.edges[position].id != previous_id
        && graph
            .edges
            .iter()
            .enumerate()
            .any(|(index, edge)| index != position && edge.id == graph.edges[position].id)
    {
        return Err(DbCanonError::InvalidInput(format!(
            "another edge already has the id {}",
            graph.edges[position].id
        )));
    }
    let suffix = crate::lineage::quality::ai_coverage_suffix(&graph);
    graph.quality = build_quality(&graph, &suffix);
    graph.updated_at = now;
    graph.status = GraphStatus::Saved;
    let text = serde_json::to_string_pretty(&graph)
        .map_err(|error| DbCanonError::Parse(format!("lineage graph: {error}")))?;
    write_atomic(&paths.graph_path(&graph.id)?, &text)?;
    let mut index = load_index(&paths)?;
    if let Some(entry) = index
        .entries
        .iter_mut()
        .find(|existing| existing.id == graph.id)
    {
        let previous = entry.previous_id.clone();
        *entry = index_entry(&graph, previous);
    }
    write_index(&paths, &index)?;
    Ok(graph)
}

/// Applies one human review action to multiple stored edges in a single deterministic rewrite.
pub fn review_edges_batch(
    project_root: &Path,
    id: &str,
    edge_ids: &[String],
    action: LineageReviewAction,
    actor: &str,
    note: Option<&str>,
) -> Result<(LineageGraph, usize), DbCanonError> {
    let paths = LineagePaths::new(project_root);
    let mut graph = load_graph(project_root, id)?;
    let target_ids: BTreeSet<&str> = edge_ids.iter().map(String::as_str).collect();
    if target_ids.is_empty() {
        return Ok((graph, 0));
    }
    let now = now_iso8601();
    let actor_owned = actor.to_string();
    let note_owned = note.map(str::to_string);
    let mut updated_count = 0usize;
    for edge in &mut graph.edges {
        if !target_ids.contains(edge.id.as_str()) {
            continue;
        }
        match action {
            LineageReviewAction::Accept => {
                edge.verification_status = VerificationStatus::Accepted;
                edge.reviewed_by = Some(actor_owned.clone());
                edge.reviewed_at = Some(now.clone());
                edge.review_note = note_owned.clone();
            }
            LineageReviewAction::Reject => {
                edge.verification_status = VerificationStatus::Rejected;
                edge.reviewed_by = Some(actor_owned.clone());
                edge.reviewed_at = Some(now.clone());
                edge.review_note = note_owned.clone();
            }
            LineageReviewAction::Reopen => {
                edge.verification_status = reopen_status(edge);
                edge.reviewed_by = None;
                edge.reviewed_at = None;
                edge.review_note = note_owned.clone();
            }
        }
        updated_count += 1;
    }
    if updated_count == 0 {
        return Ok((graph, 0));
    }
    sort_graph_deterministic(&mut graph);
    let suffix = crate::lineage::quality::ai_coverage_suffix(&graph);
    graph.quality = build_quality(&graph, &suffix);
    graph.updated_at = now;
    graph.status = GraphStatus::Saved;
    let text = serde_json::to_string_pretty(&graph)
        .map_err(|error| DbCanonError::Parse(format!("lineage graph: {error}")))?;
    write_atomic(&paths.graph_path(&graph.id)?, &text)?;
    let mut index = load_index(&paths)?;
    if let Some(entry) = index
        .entries
        .iter_mut()
        .find(|existing| existing.id == graph.id)
    {
        let previous = entry.previous_id.clone();
        *entry = index_entry(&graph, previous);
    }
    write_index(&paths, &index)?;
    Ok((graph, updated_count))
}

fn reopen_status(edge: &crate::lineage::model::LineageEdge) -> VerificationStatus {
    match edge.evidence_type {
        crate::lineage::model::EvidenceType::ParserAst
        | crate::lineage::model::EvidenceType::FormulaReference
        | crate::lineage::model::EvidenceType::ExplicitMapping
        | crate::lineage::model::EvidenceType::RuntimeObservation => VerificationStatus::Parsed,
        crate::lineage::model::EvidenceType::AiInference => VerificationStatus::Inferred,
        _ => VerificationStatus::ReviewRequired,
    }
}

/// Compares the recorded file versions with what is on disk today.
pub fn staleness(project_root: &Path) -> Result<Vec<LineageStaleInfo>, DbCanonError> {
    let paths = LineagePaths::new(project_root);
    let index = load_index(&paths)?;
    let checked_at = now_iso8601();
    let mut infos = Vec::new();
    for entry in index.entries {
        let mut changed = Vec::new();
        for file in &entry.files {
            let current = find_project_file(project_root, &file.name).map(|path| {
                fs::read(&path)
                    .map(|bytes| sha256_hex(&bytes))
                    .unwrap_or_default()
            });
            match current {
                Some(sha256) if sha256 == file.sha256 => {}
                Some(sha256) => changed.push(LineageFileChange {
                    name: file.name.clone(),
                    recorded_sha256: file.sha256.clone(),
                    current_sha256: Some(sha256),
                    change: StaleChange::Changed,
                }),
                None => changed.push(LineageFileChange {
                    name: file.name.clone(),
                    recorded_sha256: file.sha256.clone(),
                    current_sha256: None,
                    change: StaleChange::Missing,
                }),
            }
        }
        infos.push(LineageStaleInfo {
            id: entry.id,
            name: entry.name,
            stale: !changed.is_empty(),
            changed_files: changed,
            checked_at: checked_at.clone(),
        });
    }
    Ok(infos)
}

fn find_project_file(root: &Path, name: &str) -> Option<PathBuf> {
    let direct = root.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    let wanted = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let mut queue = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = queue.pop() {
        if depth > SEARCH_DEPTH {
            continue;
        }
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let file_name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if SKIPPED_DIRS.contains(&file_name.as_str()) {
                    continue;
                }
                queue.push((path, depth + 1));
                continue;
            }
            if file_name == wanted {
                return Some(path);
            }
        }
    }
    None
}

/// Matches a query against record names, file names, node names and field names.
pub fn search_graphs(
    project_root: &Path,
    query: &str,
) -> Result<Vec<LineageIndexEntry>, DbCanonError> {
    let needle = query.trim().to_ascii_lowercase();
    let paths = LineagePaths::new(project_root);
    let index = load_index(&paths)?;
    if needle.is_empty() {
        let mut entries = index.entries;
        entries.sort_by(|left, right| right.updated_at.cmp(&left.updated_at));
        return Ok(entries);
    }
    let mut hits = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for entry in index.entries {
        let matches_meta = entry.id.to_ascii_lowercase().contains(&needle)
            || entry.name.to_ascii_lowercase().contains(&needle)
            || entry
                .files
                .iter()
                .any(|file| file.name.to_ascii_lowercase().contains(&needle));
        let matches_graph = if matches_meta {
            false
        } else {
            match load_graph(project_root, &entry.id) {
                Ok(graph) => graph_matches(&graph, &needle),
                Err(_) => false,
            }
        };
        if (matches_meta || matches_graph) && seen.insert(entry.id.clone()) {
            hits.push(entry);
        }
    }
    hits.sort_by(|left, right| right.updated_at.cmp(&left.updated_at));
    Ok(hits)
}

fn graph_matches(graph: &LineageGraph, needle: &str) -> bool {
    graph.nodes.iter().any(|node| {
        node.id.to_ascii_lowercase().contains(needle)
            || node.name.to_ascii_lowercase().contains(needle)
            || node
                .display_name
                .as_deref()
                .map(|value| value.to_ascii_lowercase().contains(needle))
                .unwrap_or(false)
            || node
                .description
                .as_deref()
                .map(|value| value.to_ascii_lowercase().contains(needle))
                .unwrap_or(false)
            || node
                .fields
                .iter()
                .any(|field| field.name.to_ascii_lowercase().contains(needle))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lineage::model::{
        edge_id, EvidenceRef, EvidenceType, FieldOrigin, LineageEdge, LineageField, LineageFileRef,
        LineageNode, NodeKind, RelationType, SCHEMA_VERSION,
    };
    use std::path::PathBuf;

    fn temp_root(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("dbcanon-lineage-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn sample_graph(name: &str) -> LineageGraph {
        LineageGraph {
            schema_version: SCHEMA_VERSION.to_string(),
            id: String::new(),
            name: name.to_string(),
            created_at: "2026-01-01T00:00:00Z".to_string(),
            updated_at: String::new(),
            analysis_run_id: "run-1".to_string(),
            files: vec![LineageFileRef {
                file_id: "f1".to_string(),
                name: "etl_order.sql".to_string(),
                sha256: sha256_hex(b"SELECT 1"),
                chars: 8,
                kind: crate::lineage::model::FileKind::Sql,
                parser: "sqlparser-0.59".to_string(),
            }],
            nodes: vec![
                LineageNode {
                    id: "t:ods_order".to_string(),
                    kind: NodeKind::Table,
                    name: "ods_order".to_string(),
                    fields: vec![LineageField {
                        id: "id".to_string(),
                        name: "id".to_string(),
                        data_type: None,
                        description: None,
                        origin: FieldOrigin::Parsed,
                    }],
                    ..LineageNode::default()
                },
                LineageNode {
                    id: "t:dwd_order".to_string(),
                    kind: NodeKind::Table,
                    name: "dwd_order".to_string(),
                    fields: vec![LineageField {
                        id: "order_id".to_string(),
                        name: "order_id".to_string(),
                        data_type: None,
                        description: None,
                        origin: FieldOrigin::Parsed,
                    }],
                    ..LineageNode::default()
                },
            ],
            edges: vec![LineageEdge {
                id: edge_id(
                    "t:ods_order",
                    "t:dwd_order",
                    Some("id"),
                    Some("order_id"),
                    RelationType::Rename,
                ),
                source_node_id: "t:ods_order".to_string(),
                target_node_id: "t:dwd_order".to_string(),
                source_field_id: Some("id".to_string()),
                target_field_id: Some("order_id".to_string()),
                relation_type: RelationType::Rename,
                evidence_type: EvidenceType::ParserAst,
                evidence_refs: vec![EvidenceRef {
                    file_id: "f1".to_string(),
                    file_version: sha256_hex(b"SELECT 1"),
                    start_line: 1,
                    end_line: 1,
                    quote: "SELECT 1".to_string(),
                }],
                verification_status: VerificationStatus::Parsed,
                ..LineageEdge::default()
            }],
            ..LineageGraph::default()
        }
    }

    #[test]
    fn save_load_list_and_delete_round_trip() {
        let root = temp_root("roundtrip");
        let mut graph = sample_graph("订单血缘");
        let entry = save_graph(&root, "订单血缘", &mut graph).unwrap();
        assert_eq!(entry.node_count, 2);
        assert_eq!(entry.edge_count, 1);
        assert!(entry.id.starts_with("lg-"), "{}", entry.id);
        assert_eq!(entry.status, GraphStatus::Saved);

        let loaded = load_graph(&root, &entry.id).unwrap();
        assert_eq!(loaded.nodes.len(), 2);
        assert_eq!(loaded.edges.len(), 1);
        assert_eq!(loaded.status, GraphStatus::Saved);
        assert_eq!(loaded.name, "订单血缘");

        let listed = list_graphs(&root).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, entry.id);

        assert!(delete_graph(&root, &entry.id).unwrap());
        assert!(list_graphs(&root).unwrap().is_empty());
        assert!(!delete_graph(&root, &entry.id).unwrap());
        assert!(load_graph(&root, &entry.id).is_err());
    }

    #[test]
    fn saving_the_same_id_twice_overwrites_in_place() {
        let root = temp_root("idempotent");
        let mut graph = sample_graph("订单血缘");
        let first = save_graph(&root, "订单血缘", &mut graph).unwrap();
        graph.edges.clear();
        let second = save_graph(&root, "订单血缘", &mut graph).unwrap();
        assert_eq!(first.id, second.id);
        assert_eq!(list_graphs(&root).unwrap().len(), 1);
        assert_eq!(load_graph(&root, &first.id).unwrap().edges.len(), 0);
    }

    #[test]
    fn a_new_analysis_of_the_same_name_becomes_a_new_version() {
        let root = temp_root("versioned");
        let mut first = sample_graph("订单血缘");
        first.created_at = "2026-01-01T00:00:00Z".to_string();
        let first_entry = save_graph(&root, "订单血缘", &mut first).unwrap();
        let mut second = sample_graph("订单血缘");
        second.created_at = "2026-02-01T00:00:00Z".to_string();
        let second_entry = save_graph(&root, "订单血缘", &mut second).unwrap();
        assert_ne!(first_entry.id, second_entry.id);
        assert_eq!(
            second_entry.previous_id.as_deref(),
            Some(first_entry.id.as_str())
        );
        assert_eq!(list_graphs(&root).unwrap().len(), 2);
    }

    #[test]
    fn review_accept_reject_and_reopen_round_trip() {
        let root = temp_root("review");
        let mut graph = sample_graph("订单血缘");
        let entry = save_graph(&root, "订单血缘", &mut graph).unwrap();
        let edge_id = graph.edges[0].id.clone();

        let accepted = review_edge(
            &root,
            &entry.id,
            &LineageReview {
                edge_id: edge_id.clone(),
                action: LineageReviewAction::Accept,
                actor: "alice".to_string(),
                note: Some("口径已确认".to_string()),
                source_field: None,
                target_field: None,
                expression: None,
            },
        )
        .unwrap();
        assert_eq!(
            accepted.edges[0].verification_status,
            VerificationStatus::Accepted
        );
        assert_eq!(accepted.edges[0].reviewed_by.as_deref(), Some("alice"));
        assert_eq!(accepted.edges[0].review_note.as_deref(), Some("口径已确认"));

        let rejected = review_edge(
            &root,
            &entry.id,
            &LineageReview {
                edge_id: edge_id.clone(),
                action: LineageReviewAction::Reject,
                actor: "bob".to_string(),
                note: None,
                source_field: None,
                target_field: None,
                expression: None,
            },
        )
        .unwrap();
        assert_eq!(
            rejected.edges[0].verification_status,
            VerificationStatus::Rejected
        );
        assert_eq!(rejected.quality.edges_rejected, 1);

        let reopened = review_edge(
            &root,
            &entry.id,
            &LineageReview {
                edge_id: edge_id.clone(),
                action: LineageReviewAction::Reopen,
                actor: "bob".to_string(),
                note: None,
                source_field: None,
                target_field: None,
                expression: None,
            },
        )
        .unwrap();
        assert_eq!(
            reopened.edges[0].verification_status,
            VerificationStatus::Parsed
        );
        assert!(reopened.edges[0].reviewed_by.is_none());
        assert_eq!(
            reopened.quality.coverage_note.matches("共 ").count(),
            1,
            "reviewing must not append the coverage note again: {}",
            reopened.quality.coverage_note
        );
        let stored = load_graph(&root, &entry.id).unwrap();
        assert_eq!(
            stored.edges[0].verification_status,
            VerificationStatus::Parsed
        );
    }

    #[test]
    fn review_can_correct_a_field_and_rejects_unknown_fields() {
        let root = temp_root("review-fields");
        let mut graph = sample_graph("订单血缘");
        let entry = save_graph(&root, "订单血缘", &mut graph).unwrap();
        let edge_id = graph.edges[0].id.clone();
        let error = review_edge(
            &root,
            &entry.id,
            &LineageReview {
                edge_id: edge_id.clone(),
                action: LineageReviewAction::Accept,
                actor: "alice".to_string(),
                note: None,
                source_field: Some("missing".to_string()),
                target_field: None,
                expression: None,
            },
        )
        .unwrap_err();
        assert!(error.to_string().contains("does not belong"), "{error}");

        let fixed = review_edge(
            &root,
            &entry.id,
            &LineageReview {
                edge_id,
                action: LineageReviewAction::Accept,
                actor: "alice".to_string(),
                note: None,
                source_field: Some("id".to_string()),
                target_field: Some("order_id".to_string()),
                expression: Some("id".to_string()),
            },
        )
        .unwrap();
        assert_eq!(fixed.edges[0].expression.as_deref(), Some("id"));
    }

    #[test]
    fn staleness_detects_changed_and_missing_files() {
        let root = temp_root("stale");
        fs::write(root.join("etl_order.sql"), "SELECT 1").unwrap();
        let mut graph = sample_graph("订单血缘");
        let entry = save_graph(&root, "订单血缘", &mut graph).unwrap();
        let before = staleness(&root).unwrap();
        assert_eq!(before.len(), 1);
        assert!(!before[0].stale, "{:?}", before[0]);

        fs::write(root.join("etl_order.sql"), "SELECT 2").unwrap();
        let after = staleness(&root).unwrap();
        assert!(after[0].stale);
        assert_eq!(after[0].changed_files.len(), 1);
        assert_eq!(after[0].changed_files[0].change, StaleChange::Changed);
        assert_eq!(after[0].changed_files[0].name, "etl_order.sql");

        fs::remove_file(root.join("etl_order.sql")).unwrap();
        let missing = staleness(&root).unwrap();
        assert!(missing[0].stale);
        assert_eq!(missing[0].changed_files[0].change, StaleChange::Missing);
        assert!(missing[0].changed_files[0].current_sha256.is_none());
        let _ = entry;
    }

    #[test]
    fn staleness_finds_files_in_sub_directories() {
        let root = temp_root("stale-nested");
        fs::create_dir_all(root.join("sql")).unwrap();
        fs::write(root.join("sql/etl_order.sql"), "SELECT 1").unwrap();
        let mut graph = sample_graph("订单血缘");
        save_graph(&root, "订单血缘", &mut graph).unwrap();
        let infos = staleness(&root).unwrap();
        assert!(!infos[0].stale, "{:?}", infos[0]);
    }

    #[test]
    fn search_matches_names_files_nodes_and_fields() {
        let root = temp_root("search");
        let mut graph = sample_graph("订单血缘");
        save_graph(&root, "订单血缘", &mut graph).unwrap();
        assert_eq!(search_graphs(&root, "订单").unwrap().len(), 1);
        assert_eq!(search_graphs(&root, "etl_order").unwrap().len(), 1);
        assert_eq!(search_graphs(&root, "ods_order").unwrap().len(), 1);
        assert_eq!(search_graphs(&root, "order_id").unwrap().len(), 1);
        assert_eq!(search_graphs(&root, "nothing-here").unwrap().len(), 0);
        assert_eq!(search_graphs(&root, "").unwrap().len(), 1);
    }

    #[test]
    fn ids_are_validated_against_path_traversal() {
        let root = temp_root("ids");
        assert!(load_graph(&root, "../etc/passwd").is_err());
        assert!(delete_graph(&root, "a/b").is_err());
        assert!(save_graph(&root, "x", &mut sample_graph("x")).is_ok());
    }
}
