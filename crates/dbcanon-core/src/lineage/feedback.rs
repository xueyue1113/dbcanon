//! Evidence-backed lineage feedback engine for comment propagation, sensitivity propagation,
//! and table-level lineage role profiling.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use dbcanon_types::annotations::{AnnotationEntry, AnnotationSource};
use dbcanon_types::governance::{
    effective_table_security_level, lookup_table_governance, resolve_column_governance,
    GovernanceDocument, PiiState, SecurityLevel,
};
use dbcanon_types::time::now_iso8601;
use dbcanon_types::ScanSnapshot;
use serde::{Deserialize, Serialize};

use crate::lineage::model::{LineageGraph, LineageNode, VerificationStatus};

const MAX_FEEDBACK_HOPS: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentFeedbackSuggestion {
    pub target_table: String,
    pub target_column: String,
    pub suggested_meaning: String,
    pub source_table: String,
    pub source_column: String,
    pub confidence: String,
    pub path: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SensitivityFeedbackSuggestion {
    pub target_table: String,
    pub target_column: Option<String>,
    pub current_level: String,
    pub suggested_level: String,
    pub propagate_pii: bool,
    pub source_table: String,
    pub source_column: Option<String>,
    pub path: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableLineageRole {
    Source,
    Hub,
    Bridge,
    Sink,
    Orphan,
}

impl TableLineageRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Hub => "hub",
            Self::Bridge => "bridge",
            Self::Sink => "sink",
            Self::Orphan => "orphan",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableLineageProfile {
    pub table: String,
    pub layer: String,
    pub upstream_count: usize,
    pub downstream_count: usize,
    pub dws_ads_downstream_count: usize,
    pub role: TableLineageRole,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineageFeedbackPlan {
    pub comment_suggestions: Vec<CommentFeedbackSuggestion>,
    pub sensitivity_suggestions: Vec<SensitivityFeedbackSuggestion>,
    pub table_profiles: Vec<TableLineageProfile>,
    pub summary: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FeedbackApplyResult {
    pub applied_comments: usize,
    pub skipped_comments: usize,
    pub applied_sensitivity: usize,
    pub skipped_sensitivity: usize,
}

type FieldKey = (String, String);

struct SnapshotIndex {
    canonical_table: BTreeMap<String, String>,
    canonical_bare: BTreeMap<String, Option<String>>,
    canonical_column: BTreeMap<FieldKey, String>,
    table_columns: BTreeMap<String, Vec<String>>,
    source_comments: BTreeMap<FieldKey, String>,
}

impl SnapshotIndex {
    fn build(snapshot: &ScanSnapshot) -> Self {
        let mut canonical_table = BTreeMap::new();
        let mut canonical_bare: BTreeMap<String, Option<String>> = BTreeMap::new();
        let mut canonical_column = BTreeMap::new();
        let mut table_columns: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut source_comments = BTreeMap::new();

        for table in &snapshot.catalog.tables {
            let t_key = normalize_ident(&table.name);
            canonical_table
                .entry(t_key.clone())
                .or_insert_with(|| table.name.clone());
            let bare = bare_table_name(&t_key);
            canonical_bare
                .entry(bare.to_string())
                .and_modify(|slot| *slot = None)
                .or_insert_with(|| Some(t_key.clone()));

            let cols = table_columns.entry(t_key.clone()).or_default();
            for col in &table.columns {
                let c_key = normalize_ident(&col.name);
                canonical_column
                    .entry((t_key.clone(), c_key.clone()))
                    .or_insert_with(|| col.name.clone());
                cols.push(col.name.clone());
                if let Some(comment) = clean_effective_comment(col.comment.as_deref(), &col.name) {
                    source_comments.insert((t_key.clone(), c_key), comment);
                }
            }
        }

        Self {
            canonical_table,
            canonical_bare,
            canonical_column,
            table_columns,
            source_comments,
        }
    }

    fn resolve_table_key(&self, raw: &str) -> String {
        let key = normalize_ident(raw);
        if self.canonical_table.contains_key(&key) {
            return key;
        }
        let bare = bare_table_name(&key);
        if let Some(Some(mapped)) = self.canonical_bare.get(bare) {
            return mapped.clone();
        }
        key
    }

    fn display_table<'a>(&'a self, table_key: &'a str, fallback: &'a str) -> &'a str {
        self.canonical_table
            .get(table_key)
            .map(String::as_str)
            .unwrap_or(fallback)
    }

    fn display_column<'a>(&'a self, table_key: &str, col_key: &str, fallback: &'a str) -> &'a str {
        self.canonical_column
            .get(&(table_key.to_string(), col_key.to_string()))
            .map(String::as_str)
            .unwrap_or(fallback)
    }
}

struct AnnotationLookup {
    human: BTreeMap<FieldKey, String>,
    ai: BTreeMap<FieldKey, String>,
}

impl AnnotationLookup {
    fn build(entries: Option<&[AnnotationEntry]>, index: &SnapshotIndex) -> Self {
        let mut human = BTreeMap::new();
        let mut ai = BTreeMap::new();
        for entry in entries.unwrap_or(&[]) {
            let Some(ref col) = entry.column else {
                continue;
            };
            let Some(comment) = clean_effective_comment(entry.comment.as_deref(), col) else {
                continue;
            };
            let t_key = index.resolve_table_key(&entry.table);
            let c_key = normalize_ident(col);
            match entry.source {
                AnnotationSource::Human => {
                    human.insert((t_key, c_key), comment);
                }
                AnnotationSource::Ai => {
                    ai.insert((t_key, c_key), comment);
                }
                AnnotationSource::SourceDb => {}
            }
        }
        Self { human, ai }
    }

    fn get(&self, key: &FieldKey) -> Option<&str> {
        self.human
            .get(key)
            .or_else(|| self.ai.get(key))
            .map(String::as_str)
    }
}

fn normalize_ident(value: &str) -> String {
    value.trim().to_ascii_lowercase()
}

fn bare_table_name(lower_table: &str) -> &str {
    lower_table
        .rsplit_once('.')
        .map(|(_, bare)| bare)
        .unwrap_or(lower_table)
}

fn canon_for_echo(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !ch.is_whitespace() && *ch != '_' && *ch != '-')
        .flat_map(char::to_lowercase)
        .collect()
}

fn clean_effective_comment(comment: Option<&str>, column_name: &str) -> Option<String> {
    let trimmed = comment?.trim();
    if trimmed.is_empty() {
        return None;
    }
    if canon_for_echo(trimmed) == canon_for_echo(column_name) {
        return None;
    }
    Some(trimmed.to_string())
}

fn resolve_field_name<'a>(node: &'a LineageNode, field_id: &'a str) -> &'a str {
    node.fields
        .iter()
        .find(|field| field.id == field_id)
        .map(|field| field.name.as_str())
        .unwrap_or(field_id)
}

fn classify_warehouse_layer(table_name: &str) -> String {
    let lower = normalize_ident(table_name);
    let bare = bare_table_name(&lower);
    let schema = if lower.contains('.') {
        lower.split('.').next().unwrap_or("")
    } else {
        ""
    };
    if bare.starts_with("ads_") || schema == "ads" {
        "ADS".to_string()
    } else if bare.starts_with("dws_") || schema == "dws" {
        "DWS".to_string()
    } else if bare.starts_with("dwd_") || schema == "dwd" {
        "DWD".to_string()
    } else if bare.starts_with("dim_") || schema == "dim" {
        "DIM".to_string()
    } else if bare.starts_with("ods_") || schema == "ods" {
        "ODS".to_string()
    } else if bare.starts_with("stg_") || schema == "stg" {
        "STG".to_string()
    } else {
        "OTHER".to_string()
    }
}

fn confidence_for_hops(hops: usize) -> &'static str {
    match hops {
        0 | 1 => "high",
        2 => "medium",
        _ => "low",
    }
}

fn level_rank(level: &str) -> u8 {
    match SecurityLevel::parse(level) {
        Some(SecurityLevel::L4) => 4,
        Some(SecurityLevel::L3) => 3,
        Some(SecurityLevel::L2) => 2,
        Some(SecurityLevel::L1) => 1,
        None => 0,
    }
}

struct MergedEdges {
    field_out: BTreeMap<FieldKey, BTreeSet<FieldKey>>,
    table_out: BTreeMap<String, BTreeSet<String>>,
    table_in: BTreeMap<String, BTreeSet<String>>,
    field_display: BTreeMap<FieldKey, (String, String)>,
    table_display: BTreeMap<String, String>,
}

fn merge_graphs(graphs: &[LineageGraph], index: &SnapshotIndex) -> MergedEdges {
    let mut field_out: BTreeMap<FieldKey, BTreeSet<FieldKey>> = BTreeMap::new();
    let mut table_out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut table_in: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut field_display: BTreeMap<FieldKey, (String, String)> = BTreeMap::new();
    let mut table_display: BTreeMap<String, String> = BTreeMap::new();

    for graph in graphs {
        let nodes: BTreeMap<&str, &LineageNode> = graph
            .nodes
            .iter()
            .map(|node| (node.id.as_str(), node))
            .collect();

        for edge in &graph.edges {
            if matches!(
                edge.verification_status,
                VerificationStatus::Rejected | VerificationStatus::Superseded
            ) {
                continue;
            }
            let (Some(src_node), Some(dst_node)) = (
                nodes.get(edge.source_node_id.as_str()),
                nodes.get(edge.target_node_id.as_str()),
            ) else {
                continue;
            };
            let src_raw = src_node.name.trim();
            let dst_raw = dst_node.name.trim();
            if src_raw.is_empty() || dst_raw.is_empty() {
                continue;
            }
            let src_t = index.resolve_table_key(src_raw);
            let dst_t = index.resolve_table_key(dst_raw);
            table_display
                .entry(src_t.clone())
                .or_insert_with(|| index.display_table(&src_t, src_raw).to_string());
            table_display
                .entry(dst_t.clone())
                .or_insert_with(|| index.display_table(&dst_t, dst_raw).to_string());

            if src_t != dst_t {
                table_out
                    .entry(src_t.clone())
                    .or_default()
                    .insert(dst_t.clone());
                table_in
                    .entry(dst_t.clone())
                    .or_default()
                    .insert(src_t.clone());
            }

            let (Some(src_field_id), Some(dst_field_id)) = (
                edge.source_field_id.as_deref(),
                edge.target_field_id.as_deref(),
            ) else {
                continue;
            };
            let src_col_raw = resolve_field_name(src_node, src_field_id).trim();
            let dst_col_raw = resolve_field_name(dst_node, dst_field_id).trim();
            if src_col_raw.is_empty() || dst_col_raw.is_empty() {
                continue;
            }
            let src_key = (src_t.clone(), normalize_ident(src_col_raw));
            let dst_key = (dst_t.clone(), normalize_ident(dst_col_raw));
            if src_key == dst_key {
                continue;
            }
            let src_tbl_disp = table_display
                .get(&src_t)
                .cloned()
                .unwrap_or_else(|| src_raw.to_string());
            let dst_tbl_disp = table_display
                .get(&dst_t)
                .cloned()
                .unwrap_or_else(|| dst_raw.to_string());
            field_display.entry(src_key.clone()).or_insert_with(|| {
                (
                    src_tbl_disp,
                    index
                        .display_column(&src_t, &src_key.1, src_col_raw)
                        .to_string(),
                )
            });
            field_display.entry(dst_key.clone()).or_insert_with(|| {
                (
                    dst_tbl_disp,
                    index
                        .display_column(&dst_t, &dst_key.1, dst_col_raw)
                        .to_string(),
                )
            });
            field_out.entry(src_key).or_default().insert(dst_key);
        }
    }

    MergedEdges {
        field_out,
        table_out,
        table_in,
        field_display,
        table_display,
    }
}

fn effective_comment(
    key: &FieldKey,
    index: &SnapshotIndex,
    ann_lookup: &AnnotationLookup,
) -> Option<String> {
    ann_lookup
        .get(key)
        .or_else(|| index.source_comments.get(key).map(String::as_str))
        .map(str::to_string)
}

fn compute_comment_suggestions(
    merged: &MergedEdges,
    index: &SnapshotIndex,
    ann_lookup: &AnnotationLookup,
) -> Vec<CommentFeedbackSuggestion> {
    let mut sources: BTreeSet<FieldKey> = BTreeSet::new();
    for key in merged.field_out.keys() {
        if effective_comment(key, index, ann_lookup).is_some() {
            sources.insert(key.clone());
        }
    }

    let mut best: BTreeMap<FieldKey, (usize, CommentFeedbackSuggestion)> = BTreeMap::new();

    for source_key in sources {
        let Some(meaning) = effective_comment(&source_key, index, ann_lookup) else {
            continue;
        };
        let Some((src_table, src_col)) = merged.field_display.get(&source_key) else {
            continue;
        };

        let mut visited = BTreeSet::new();
        visited.insert(source_key.clone());
        let mut queue: VecDeque<(FieldKey, Vec<String>)> = VecDeque::new();
        queue.push_back((source_key.clone(), vec![format!("{src_table}.{src_col}")]));

        while let Some((current, path)) = queue.pop_front() {
            let hops = path.len().saturating_sub(1);
            if hops >= MAX_FEEDBACK_HOPS {
                continue;
            }
            let Some(neighbors) = merged.field_out.get(&current) else {
                continue;
            };
            for next_key in neighbors {
                if !visited.insert(next_key.clone()) {
                    continue;
                }
                let Some((dst_table, dst_col)) = merged.field_display.get(next_key) else {
                    continue;
                };
                let mut next_path = path.clone();
                next_path.push(format!("{dst_table}.{dst_col}"));
                let next_hops = next_path.len().saturating_sub(1);

                if effective_comment(next_key, index, ann_lookup).is_none() {
                    let candidate = CommentFeedbackSuggestion {
                        target_table: dst_table.clone(),
                        target_column: dst_col.clone(),
                        suggested_meaning: meaning.clone(),
                        source_table: src_table.clone(),
                        source_column: src_col.clone(),
                        confidence: confidence_for_hops(next_hops).to_string(),
                        path: next_path.clone(),
                    };
                    let replace = match best.get(next_key) {
                        None => true,
                        Some((prev_hops, prev)) => {
                            (
                                next_hops,
                                candidate.source_table.as_str(),
                                candidate.source_column.as_str(),
                            ) < (
                                *prev_hops,
                                prev.source_table.as_str(),
                                prev.source_column.as_str(),
                            )
                        }
                    };
                    if replace {
                        best.insert(next_key.clone(), (next_hops, candidate));
                    }
                }

                queue.push_back((next_key.clone(), next_path));
            }
        }
    }

    let mut suggestions: Vec<CommentFeedbackSuggestion> =
        best.into_values().map(|(_, item)| item).collect();
    suggestions.sort_by(|left, right| {
        (
            left.target_table.as_str(),
            left.target_column.as_str(),
            left.source_table.as_str(),
            left.source_column.as_str(),
        )
            .cmp(&(
                right.target_table.as_str(),
                right.target_column.as_str(),
                right.source_table.as_str(),
                right.source_column.as_str(),
            ))
    });
    suggestions
}

fn compute_sensitivity_suggestions(
    merged: &MergedEdges,
    index: &SnapshotIndex,
    governance: Option<&GovernanceDocument>,
) -> Vec<SensitivityFeedbackSuggestion> {
    let mut field_best: BTreeMap<FieldKey, (u8, bool, usize, SensitivityFeedbackSuggestion)> =
        BTreeMap::new();

    for source_key in merged.field_out.keys() {
        let Some((src_table, src_col)) = merged.field_display.get(source_key) else {
            continue;
        };
        if governance.is_some_and(|gov| gov.is_pii_ignored(src_table, src_col)) {
            continue;
        }
        let src_eff = resolve_column_governance(src_table, src_col, governance);
        let is_confirmed_pii = src_eff.pii_state == Some(PiiState::Confirmed);
        let is_high_level = matches!(
            src_eff.security_level,
            Some(SecurityLevel::L3 | SecurityLevel::L4)
        );
        if !is_confirmed_pii && !is_high_level {
            continue;
        }
        let src_level =
            src_eff
                .security_level
                .unwrap_or(SecurityLevel::L3)
                .max(if is_confirmed_pii {
                    SecurityLevel::L3
                } else {
                    SecurityLevel::L1
                });

        let mut visited = BTreeSet::new();
        visited.insert(source_key.clone());
        let mut queue: VecDeque<(FieldKey, Vec<String>)> = VecDeque::new();
        queue.push_back((source_key.clone(), vec![format!("{src_table}.{src_col}")]));

        while let Some((current, path)) = queue.pop_front() {
            let hops = path.len().saturating_sub(1);
            if hops >= MAX_FEEDBACK_HOPS {
                continue;
            }
            let Some(neighbors) = merged.field_out.get(&current) else {
                continue;
            };
            for next_key in neighbors {
                if !visited.insert(next_key.clone()) {
                    continue;
                }
                let Some((dst_table, dst_col)) = merged.field_display.get(next_key) else {
                    continue;
                };
                let mut next_path = path.clone();
                next_path.push(format!("{dst_table}.{dst_col}"));
                let next_hops = next_path.len().saturating_sub(1);

                if !governance.is_some_and(|gov| gov.is_pii_ignored(dst_table, dst_col)) {
                    let dst_eff = resolve_column_governance(dst_table, dst_col, governance);
                    let dst_level = dst_eff.security_level;
                    let needs_level_upgrade = dst_level.map(|lvl| lvl < src_level).unwrap_or(true);
                    let propagate_pii = is_confirmed_pii
                        && !matches!(
                            dst_eff.pii_state,
                            Some(PiiState::Confirmed | PiiState::Dismissed)
                        );
                    if needs_level_upgrade || propagate_pii {
                        let suggested_level =
                            dst_level.map(|lvl| lvl.max(src_level)).unwrap_or(src_level);
                        let current_level = dst_level
                            .map(|lvl| lvl.as_str().to_string())
                            .unwrap_or_else(|| "unclassified".to_string());
                        let rank = level_rank(suggested_level.as_str());
                        let candidate = SensitivityFeedbackSuggestion {
                            target_table: dst_table.clone(),
                            target_column: Some(dst_col.clone()),
                            current_level,
                            suggested_level: suggested_level.as_str().to_string(),
                            propagate_pii,
                            source_table: src_table.clone(),
                            source_column: Some(src_col.clone()),
                            path: next_path.clone(),
                        };
                        let replace = match field_best.get(next_key) {
                            None => true,
                            Some((prev_rank, prev_pii, prev_hops, prev)) => {
                                (
                                    std::cmp::Reverse(rank),
                                    std::cmp::Reverse(propagate_pii),
                                    next_hops,
                                    candidate.source_table.as_str(),
                                    candidate.source_column.as_deref(),
                                ) < (
                                    std::cmp::Reverse(*prev_rank),
                                    std::cmp::Reverse(*prev_pii),
                                    *prev_hops,
                                    prev.source_table.as_str(),
                                    prev.source_column.as_deref(),
                                )
                            }
                        };
                        if replace {
                            field_best.insert(
                                next_key.clone(),
                                (rank, propagate_pii, next_hops, candidate),
                            );
                        }
                    }
                }

                queue.push_back((next_key.clone(), next_path));
            }
        }
    }

    let mut table_best: BTreeMap<String, (u8, usize, SensitivityFeedbackSuggestion)> =
        BTreeMap::new();
    for src_t in merged.table_out.keys() {
        let Some(src_table_name) = merged.table_display.get(src_t) else {
            continue;
        };
        let col_refs: Vec<&str> = index
            .table_columns
            .get(src_t)
            .map(|cols| cols.iter().map(String::as_str).collect())
            .unwrap_or_default();
        let src_level = effective_table_security_level(src_table_name, &col_refs, governance);
        let Some(src_level) =
            src_level.filter(|lvl| matches!(lvl, SecurityLevel::L3 | SecurityLevel::L4))
        else {
            continue;
        };

        let mut visited = BTreeSet::new();
        visited.insert(src_t.clone());
        let mut queue: VecDeque<(String, Vec<String>)> = VecDeque::new();
        queue.push_back((src_t.clone(), vec![src_table_name.clone()]));

        while let Some((current, path)) = queue.pop_front() {
            let hops = path.len().saturating_sub(1);
            if hops >= MAX_FEEDBACK_HOPS {
                continue;
            }
            let Some(neighbors) = merged.table_out.get(&current) else {
                continue;
            };
            for next_t in neighbors {
                if !visited.insert(next_t.clone()) {
                    continue;
                }
                let Some(dst_table_name) = merged.table_display.get(next_t) else {
                    continue;
                };
                let mut next_path = path.clone();
                next_path.push(dst_table_name.clone());
                let next_hops = next_path.len().saturating_sub(1);

                let dst_col_refs: Vec<&str> = index
                    .table_columns
                    .get(next_t)
                    .map(|cols| cols.iter().map(String::as_str).collect())
                    .unwrap_or_default();
                let dst_level =
                    effective_table_security_level(dst_table_name, &dst_col_refs, governance);
                let has_explicit_field_suggestion = field_best.keys().any(|(tbl, _)| tbl == next_t);
                if !has_explicit_field_suggestion
                    && dst_level.map(|lvl| lvl < src_level).unwrap_or(true)
                {
                    let current_level = dst_level
                        .map(|lvl| lvl.as_str().to_string())
                        .unwrap_or_else(|| "unclassified".to_string());
                    let rank = level_rank(src_level.as_str());
                    let candidate = SensitivityFeedbackSuggestion {
                        target_table: dst_table_name.clone(),
                        target_column: None,
                        current_level,
                        suggested_level: src_level.as_str().to_string(),
                        propagate_pii: false,
                        source_table: src_table_name.clone(),
                        source_column: None,
                        path: next_path.clone(),
                    };
                    let replace = match table_best.get(next_t) {
                        None => true,
                        Some((prev_rank, prev_hops, prev)) => {
                            (
                                std::cmp::Reverse(rank),
                                next_hops,
                                candidate.source_table.as_str(),
                            ) < (
                                std::cmp::Reverse(*prev_rank),
                                *prev_hops,
                                prev.source_table.as_str(),
                            )
                        }
                    };
                    if replace {
                        table_best.insert(next_t.clone(), (rank, next_hops, candidate));
                    }
                }

                queue.push_back((next_t.clone(), next_path));
            }
        }
    }

    let mut suggestions: Vec<SensitivityFeedbackSuggestion> = field_best
        .into_values()
        .map(|(_, _, _, item)| item)
        .chain(table_best.into_values().map(|(_, _, item)| item))
        .collect();
    suggestions.sort_by(|left, right| {
        (
            left.target_table.as_str(),
            left.target_column.as_deref(),
            left.source_table.as_str(),
            left.source_column.as_deref(),
        )
            .cmp(&(
                right.target_table.as_str(),
                right.target_column.as_deref(),
                right.source_table.as_str(),
                right.source_column.as_deref(),
            ))
    });
    suggestions
}

fn count_dws_ads_downstream(start: &str, merged: &MergedEdges) -> usize {
    let mut visited = BTreeSet::new();
    visited.insert(start.to_string());
    let mut queue = VecDeque::new();
    queue.push_back(start.to_string());
    let mut count = 0usize;

    while let Some(current) = queue.pop_front() {
        let Some(neighbors) = merged.table_out.get(&current) else {
            continue;
        };
        for next in neighbors {
            if !visited.insert(next.clone()) {
                continue;
            }
            let display = merged
                .table_display
                .get(next)
                .map(String::as_str)
                .unwrap_or(next.as_str());
            let layer = classify_warehouse_layer(display);
            if layer == "DWS" || layer == "ADS" {
                count += 1;
            }
            queue.push_back(next.clone());
        }
    }
    count
}

fn compute_table_profiles(
    merged: &MergedEdges,
    snapshot: &ScanSnapshot,
) -> Vec<TableLineageProfile> {
    let mut profiles = Vec::with_capacity(snapshot.catalog.tables.len());
    let mut seen = BTreeSet::new();

    for table in &snapshot.catalog.tables {
        let key = normalize_ident(&table.name);
        if !seen.insert(key.clone()) {
            continue;
        }
        let upstream_count = merged.table_in.get(&key).map(BTreeSet::len).unwrap_or(0);
        let downstream_count = merged.table_out.get(&key).map(BTreeSet::len).unwrap_or(0);
        let dws_ads_downstream_count = count_dws_ads_downstream(&key, merged);
        let role = if upstream_count == 0 && downstream_count == 0 {
            TableLineageRole::Orphan
        } else if upstream_count == 0 {
            TableLineageRole::Source
        } else if downstream_count == 0 {
            TableLineageRole::Sink
        } else if downstream_count >= 3 {
            TableLineageRole::Hub
        } else {
            TableLineageRole::Bridge
        };

        profiles.push(TableLineageProfile {
            table: table.name.clone(),
            layer: classify_warehouse_layer(&table.name),
            upstream_count,
            downstream_count,
            dws_ads_downstream_count,
            role,
        });
    }

    profiles.sort_by(|left, right| left.table.cmp(&right.table));
    profiles
}

/// Computes comment propagation suggestions, sensitivity propagation suggestions, and table-level
/// lineage role profiles across one or more lineage graphs.
///
/// Uses the repository's existing `AnnotationEntry` slice representation (there is no separate
/// `AnnotationsDocument` type). Edges marked `Rejected` or `Superseded` are ignored.
/// `upstream_count`/`downstream_count` count deduplicated direct neighbors; `dws_ads_downstream_count`
/// counts deduplicated transitively reachable `DWS`/`ADS` tables.
pub fn compute_lineage_feedback(
    graphs: &[LineageGraph],
    snapshot: &ScanSnapshot,
    governance: Option<&GovernanceDocument>,
    annotations: Option<&[AnnotationEntry]>,
) -> LineageFeedbackPlan {
    let index = SnapshotIndex::build(snapshot);
    let ann_lookup = AnnotationLookup::build(annotations, &index);
    let merged = merge_graphs(graphs, &index);

    let comment_suggestions = compute_comment_suggestions(&merged, &index, &ann_lookup);
    let sensitivity_suggestions = compute_sensitivity_suggestions(&merged, &index, governance);
    let table_profiles = compute_table_profiles(&merged, snapshot);

    let hub_count = table_profiles
        .iter()
        .filter(|profile| profile.role == TableLineageRole::Hub)
        .count();
    let orphan_count = table_profiles
        .iter()
        .filter(|profile| profile.role == TableLineageRole::Orphan)
        .count();
    let summary = format!(
        "comment_suggestions={}, sensitivity_suggestions={}, tables={} (hubs={}, orphans={})",
        comment_suggestions.len(),
        sensitivity_suggestions.len(),
        table_profiles.len(),
        hub_count,
        orphan_count,
    );

    LineageFeedbackPlan {
        comment_suggestions,
        sensitivity_suggestions,
        table_profiles,
        summary,
    }
}

fn clean_actor(actor: &str) -> Option<String> {
    let trimmed = actor.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn confidence_to_score(confidence: &str) -> Option<f32> {
    match confidence.trim().to_ascii_lowercase().as_str() {
        "high" => Some(0.9),
        "medium" => Some(0.7),
        "low" => Some(0.5),
        _ => None,
    }
}

/// Applies comment feedback suggestions into an in-memory annotation entry list.
///
/// Returns `(applied_count, skipped_count)`. Existing non-empty comments are preserved unless
/// `overwrite` is true.
pub fn apply_comment_feedback(
    annotations: &mut Vec<AnnotationEntry>,
    suggestions: &[CommentFeedbackSuggestion],
    actor: &str,
    overwrite: bool,
) -> (usize, usize) {
    let now = now_iso8601();
    let actor_opt = clean_actor(actor);
    let mut applied = 0usize;
    let mut skipped = 0usize;

    for suggestion in suggestions {
        let meaning = suggestion.suggested_meaning.trim();
        let target_table = suggestion.target_table.trim();
        let target_column = suggestion.target_column.trim();
        if meaning.is_empty() || target_table.is_empty() || target_column.is_empty() {
            skipped += 1;
            continue;
        }

        let existing_pos = annotations.iter().position(|entry| {
            entry.table.eq_ignore_ascii_case(target_table)
                && entry
                    .column
                    .as_deref()
                    .is_some_and(|col| col.eq_ignore_ascii_case(target_column))
        });

        if let Some(pos) = existing_pos {
            let has_existing_text = annotations[pos]
                .comment
                .as_deref()
                .map(|text| !text.trim().is_empty())
                .unwrap_or(false);
            if has_existing_text && !overwrite {
                skipped += 1;
                continue;
            }
            let entry = &mut annotations[pos];
            entry.comment = Some(meaning.to_string());
            entry.source = AnnotationSource::Human;
            entry.confidence = confidence_to_score(&suggestion.confidence);
            entry.confirmed = true;
            entry.updated_at = Some(now.clone());
            entry.updated_by = actor_opt.clone();
            applied += 1;
        } else {
            annotations.push(AnnotationEntry {
                table: target_table.to_string(),
                column: Some(target_column.to_string()),
                comment: Some(meaning.to_string()),
                source: AnnotationSource::Human,
                confidence: confidence_to_score(&suggestion.confidence),
                confirmed: true,
                updated_at: Some(now.clone()),
                updated_by: actor_opt.clone(),
            });
            applied += 1;
        }
    }

    (applied, skipped)
}

fn find_table_key_mut(doc: &mut GovernanceDocument, table: &str) -> String {
    if doc.tables.contains_key(table) {
        return table.to_string();
    }
    let bare = table.rsplit('.').next().unwrap_or(table);
    if doc.tables.contains_key(bare) {
        return bare.to_string();
    }
    if let Some(existing) = doc
        .tables
        .keys()
        .find(|key| key.eq_ignore_ascii_case(table) || key.eq_ignore_ascii_case(bare))
    {
        return existing.clone();
    }
    table.to_string()
}

/// Applies sensitivity feedback suggestions to a `GovernanceDocument` (upgrade-only).
///
/// Never downgrades an existing security level, skips `pii_ignore` entries, and never overwrites
/// manually `Dismissed` PII states. Returns `(applied_count, skipped_count)`.
pub fn apply_sensitivity_feedback(
    governance: &mut GovernanceDocument,
    suggestions: &[SensitivityFeedbackSuggestion],
    actor: &str,
) -> (usize, usize) {
    let now = now_iso8601();
    let actor_opt = clean_actor(actor);
    let mut applied = 0usize;
    let mut skipped = 0usize;

    for suggestion in suggestions {
        let Some(target_level) = SecurityLevel::parse(&suggestion.suggested_level) else {
            skipped += 1;
            continue;
        };
        let target_table = suggestion.target_table.trim();
        if target_table.is_empty() {
            skipped += 1;
            continue;
        }

        if let Some(ref raw_col) = suggestion.target_column {
            let target_col = raw_col.trim();
            if target_col.is_empty() || governance.is_pii_ignored(target_table, target_col) {
                skipped += 1;
                continue;
            }
            let current_eff = resolve_column_governance(target_table, target_col, Some(governance));
            let table_key = find_table_key_mut(governance, target_table);
            let table_entry = governance.tables.entry(table_key).or_default();
            let col_key = table_entry
                .columns
                .keys()
                .find(|k| k.eq_ignore_ascii_case(target_col))
                .cloned()
                .unwrap_or_else(|| target_col.to_string());
            let col_entry = table_entry.columns.entry(col_key).or_default();

            let mut changed = false;
            let should_upgrade_level = col_entry
                .security_level
                .or(current_eff.security_level)
                .map(|lvl| target_level > lvl)
                .unwrap_or(true);
            if should_upgrade_level {
                col_entry.security_level = Some(target_level);
                changed = true;
            }

            if suggestion.propagate_pii
                && !matches!(
                    col_entry.pii_state.or(current_eff.pii_state),
                    Some(PiiState::Confirmed | PiiState::Dismissed)
                )
            {
                col_entry.pii_state = Some(PiiState::Confirmed);
                changed = true;
            }

            if changed {
                col_entry.reviewed_by = actor_opt.clone();
                col_entry.reviewed_at = Some(now.clone());
                applied += 1;
            } else {
                skipped += 1;
            }
        } else {
            let current_table_level =
                lookup_table_governance(governance, target_table).and_then(|t| t.security_level);
            let should_upgrade_level = current_table_level
                .map(|lvl| target_level > lvl)
                .unwrap_or(true);
            if should_upgrade_level {
                let table_key = find_table_key_mut(governance, target_table);
                let table_entry = governance.tables.entry(table_key).or_default();
                table_entry.security_level = Some(target_level);
                applied += 1;
            } else {
                skipped += 1;
            }
        }
    }

    if applied > 0 {
        governance.record_audit(
            "lineage_sensitivity_feedback",
            applied,
            format!("propagated sensitivity for {applied} target(s), skipped {skipped}"),
            actor_opt,
            Some(now),
        );
    }

    (applied, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lineage::model::{LineageEdge, LineageField};
    use dbcanon_types::governance::{ColumnGovernance, PiiCategory, TableGovernance};
    use dbcanon_types::{Catalog, ColumnMeta, TableMeta};

    fn col_meta(name: &str, comment: Option<&str>) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: "VARCHAR".to_string(),
            nullable: true,
            comment: comment.map(str::to_string),
            primary_key: false,
            unique: false,
            comment_source: None,
        }
    }

    fn table_meta(name: &str, cols: Vec<ColumnMeta>) -> TableMeta {
        TableMeta {
            name: name.to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: cols,
        }
    }

    fn node(id: &str, name: &str, fields: &[&str]) -> LineageNode {
        LineageNode {
            id: id.to_string(),
            name: name.to_string(),
            fields: fields
                .iter()
                .map(|f| LineageField {
                    id: format!("{id}.{f}"),
                    name: (*f).to_string(),
                    ..LineageField::default()
                })
                .collect(),
            ..LineageNode::default()
        }
    }

    fn field_edge(
        id: &str,
        src_node: &str,
        src_field: &str,
        dst_node: &str,
        dst_field: &str,
        status: VerificationStatus,
    ) -> LineageEdge {
        LineageEdge {
            id: id.to_string(),
            source_node_id: src_node.to_string(),
            target_node_id: dst_node.to_string(),
            source_field_id: Some(format!("{src_node}.{src_field}")),
            target_field_id: Some(format!("{dst_node}.{dst_field}")),
            verification_status: status,
            ..LineageEdge::default()
        }
    }

    #[test]
    fn computes_comment_sensitivity_and_table_roles_with_cycle_safety() {
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                tables: vec![
                    table_meta(
                        "ods_user",
                        vec![
                            col_meta("mobile", Some("用户手机号")),
                            col_meta("nick", Some("nick")),
                        ],
                    ),
                    table_meta(
                        "dwd_user",
                        vec![col_meta("phone_no", None), col_meta("nick_out", None)],
                    ),
                    table_meta("dws_user_daily", vec![col_meta("contact", None)]),
                    table_meta("ads_user_1", vec![col_meta("contact", None)]),
                    table_meta("ads_user_2", vec![col_meta("contact", None)]),
                    table_meta("ads_user_3", vec![col_meta("contact", None)]),
                    table_meta("dim_unused", vec![col_meta("id", Some("主键"))]),
                ],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };

        let graph = LineageGraph {
            nodes: vec![
                node("n1", "ods_user", &["mobile", "nick"]),
                node("n2", "dwd_user", &["phone_no", "nick_out"]),
                node("n3", "dws_user_daily", &["contact"]),
                node("n4", "ads_user_1", &["contact"]),
                node("n5", "ads_user_2", &["contact"]),
                node("n6", "ads_user_3", &["contact"]),
            ],
            edges: vec![
                field_edge(
                    "e1",
                    "n1",
                    "mobile",
                    "n2",
                    "phone_no",
                    VerificationStatus::Accepted,
                ),
                field_edge(
                    "e2",
                    "n1",
                    "nick",
                    "n2",
                    "nick_out",
                    VerificationStatus::Accepted,
                ),
                field_edge(
                    "e3",
                    "n2",
                    "phone_no",
                    "n3",
                    "contact",
                    VerificationStatus::Parsed,
                ),
                field_edge(
                    "e4",
                    "n3",
                    "contact",
                    "n4",
                    "contact",
                    VerificationStatus::Parsed,
                ),
                field_edge(
                    "e5",
                    "n3",
                    "contact",
                    "n5",
                    "contact",
                    VerificationStatus::Parsed,
                ),
                field_edge(
                    "e6",
                    "n3",
                    "contact",
                    "n6",
                    "contact",
                    VerificationStatus::Parsed,
                ),
                field_edge(
                    "e_cycle",
                    "n3",
                    "contact",
                    "n1",
                    "mobile",
                    VerificationStatus::Accepted,
                ),
                field_edge(
                    "e_rej",
                    "n1",
                    "mobile",
                    "n6",
                    "contact",
                    VerificationStatus::Rejected,
                ),
            ],
            ..LineageGraph::default()
        };

        let mut gov = GovernanceDocument::default();
        let mut ods_gov = TableGovernance::default();
        ods_gov.columns.insert(
            "mobile".to_string(),
            ColumnGovernance {
                security_level: Some(SecurityLevel::L4),
                pii_state: Some(PiiState::Confirmed),
                pii_category: Some(PiiCategory::Phone),
                ..ColumnGovernance::default()
            },
        );
        gov.tables.insert("ods_user".to_string(), ods_gov);
        gov.pii_ignore.push("ads_user_3.contact".to_string());

        let plan = compute_lineage_feedback(&[graph], &snapshot, Some(&gov), None);

        assert!(plan.comment_suggestions.iter().any(|s| {
            s.target_table == "dwd_user"
                && s.target_column == "phone_no"
                && s.suggested_meaning == "用户手机号"
                && s.confidence == "high"
        }));
        assert!(plan.comment_suggestions.iter().any(|s| {
            s.target_table == "dws_user_daily"
                && s.target_column == "contact"
                && s.confidence == "medium"
        }));
        assert!(!plan
            .comment_suggestions
            .iter()
            .any(|s| s.target_column == "nick_out"));

        let dws_sens = plan
            .sensitivity_suggestions
            .iter()
            .find(|s| {
                s.target_table == "dws_user_daily" && s.target_column.as_deref() == Some("contact")
            })
            .expect("dws sensitivity suggestion");
        assert_eq!(dws_sens.current_level, "unclassified");
        assert_eq!(dws_sens.suggested_level, "L4");
        assert!(dws_sens.propagate_pii);

        assert!(!plan.sensitivity_suggestions.iter().any(
            |s| s.target_table == "ads_user_3" && s.target_column.as_deref() == Some("contact")
        ));

        let role_of = |name: &str| {
            plan.table_profiles
                .iter()
                .find(|p| p.table == name)
                .unwrap()
                .role
        };
        assert_eq!(role_of("ods_user"), TableLineageRole::Bridge);
        assert_eq!(role_of("dws_user_daily"), TableLineageRole::Hub);
        assert_eq!(role_of("ads_user_1"), TableLineageRole::Sink);
        assert_eq!(role_of("dim_unused"), TableLineageRole::Orphan);

        let dwd_profile = plan
            .table_profiles
            .iter()
            .find(|p| p.table == "dwd_user")
            .unwrap();
        assert_eq!(dwd_profile.dws_ads_downstream_count, 4);
    }

    #[test]
    fn apply_comment_and_sensitivity_respect_overwrite_dismissed_and_upgrade_only() {
        let mut annotations = vec![AnnotationEntry {
            table: "dwd_user".to_string(),
            column: Some("phone_no".to_string()),
            comment: Some("已有注释".to_string()),
            source: AnnotationSource::Human,
            confidence: None,
            confirmed: true,
            updated_at: None,
            updated_by: None,
        }];
        let comment_suggestions = vec![
            CommentFeedbackSuggestion {
                target_table: "dwd_user".to_string(),
                target_column: "phone_no".to_string(),
                suggested_meaning: "新建议".to_string(),
                source_table: "ods_user".to_string(),
                source_column: "mobile".to_string(),
                confidence: "high".to_string(),
                path: vec![
                    "ods_user.mobile".to_string(),
                    "dwd_user.phone_no".to_string(),
                ],
            },
            CommentFeedbackSuggestion {
                target_table: "dws_user_daily".to_string(),
                target_column: "contact".to_string(),
                suggested_meaning: "用户联系方式".to_string(),
                source_table: "ods_user".to_string(),
                source_column: "mobile".to_string(),
                confidence: "medium".to_string(),
                path: vec![
                    "ods_user.mobile".to_string(),
                    "dws_user_daily.contact".to_string(),
                ],
            },
        ];

        let (applied, skipped) =
            apply_comment_feedback(&mut annotations, &comment_suggestions, "alice", false);
        assert_eq!((applied, skipped), (1, 1));
        assert_eq!(annotations[0].comment.as_deref(), Some("已有注释"));
        assert_eq!(annotations[1].comment.as_deref(), Some("用户联系方式"));
        assert_eq!(annotations[1].updated_by.as_deref(), Some("alice"));
        assert!(annotations[1].updated_at.is_some());

        let (applied2, skipped2) =
            apply_comment_feedback(&mut annotations, &comment_suggestions, "bob", true);
        assert_eq!((applied2, skipped2), (2, 0));
        assert_eq!(annotations[0].comment.as_deref(), Some("新建议"));

        let mut gov = GovernanceDocument::default();
        let mut t = TableGovernance::default();
        t.columns.insert(
            "dismissed_col".to_string(),
            ColumnGovernance {
                security_level: Some(SecurityLevel::L2),
                pii_state: Some(PiiState::Dismissed),
                ..ColumnGovernance::default()
            },
        );
        t.columns.insert(
            "high_col".to_string(),
            ColumnGovernance {
                security_level: Some(SecurityLevel::L4),
                pii_state: Some(PiiState::Confirmed),
                ..ColumnGovernance::default()
            },
        );
        gov.tables.insert("dwd_user".to_string(), t);

        let sens = vec![
            SensitivityFeedbackSuggestion {
                target_table: "dwd_user".to_string(),
                target_column: Some("dismissed_col".to_string()),
                current_level: "L2".to_string(),
                suggested_level: "L3".to_string(),
                propagate_pii: true,
                source_table: "ods_user".to_string(),
                source_column: Some("mobile".to_string()),
                path: vec![],
            },
            SensitivityFeedbackSuggestion {
                target_table: "dwd_user".to_string(),
                target_column: Some("high_col".to_string()),
                current_level: "L4".to_string(),
                suggested_level: "L3".to_string(),
                propagate_pii: true,
                source_table: "ods_user".to_string(),
                source_column: Some("mobile".to_string()),
                path: vec![],
            },
        ];

        let (s_applied, s_skipped) = apply_sensitivity_feedback(&mut gov, &sens, "reviewer");
        assert_eq!((s_applied, s_skipped), (1, 1));
        let dismissed = &gov.tables["dwd_user"].columns["dismissed_col"];
        assert_eq!(dismissed.security_level, Some(SecurityLevel::L3));
        assert_eq!(dismissed.pii_state, Some(PiiState::Dismissed));
        assert_eq!(dismissed.reviewed_by.as_deref(), Some("reviewer"));
        assert!(dismissed.reviewed_at.is_some());
        assert_eq!(
            gov.tables["dwd_user"].columns["high_col"].security_level,
            Some(SecurityLevel::L4)
        );
        assert_eq!(gov.audit_log.len(), 1);
    }
}
