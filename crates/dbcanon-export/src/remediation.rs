use std::collections::{BTreeMap, BTreeSet};

use dbcanon_types::annotations::COMMENT_SOURCE_DB;
use dbcanon_types::assets::is_temporary_object;
use dbcanon_types::{Issue, ScanSnapshot};
use serde::{Deserialize, Serialize};

use crate::impact::{table_downstream, DownstreamReference, DownstreamReport};
use crate::registry::RegistryDocument;

pub const REMEDIATION_FILE: &str = "remediation.md";

pub const KIND_SUPPLEMENT_COMMENT: &str = "supplement_comment";
pub const KIND_ISSUE_RESOLUTION: &str = "issue_resolution";
pub const KIND_CLEANUP_TEMPORARY: &str = "cleanup_temporary";

pub const REASON_SOURCE_COMMENT_ADDED: &str = "source_comment_added";
pub const REASON_OBJECT_REMOVED: &str = "object_removed";
pub const REASON_SOURCE_TABLE_REMOVED: &str = "source_table_removed";
pub const REASON_SOURCE_ISSUE_GONE: &str = "source_issue_gone";
pub const REASON_STILL_MISSING: &str = "still_missing";
pub const REASON_TABLE_STILL_PRESENT: &str = "table_still_present";
pub const REASON_ISSUE_STILL_OPEN: &str = "issue_still_open";
pub const REASON_NOT_RESCANNED: &str = "not_rescanned";

const ISSUE_RESOLUTION: &str = "issue_resolution";
const ISSUE_FIELDS_LIMIT: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemediationItem {
    pub id: String,
    pub kind: String,
    pub table: String,
    pub column: Option<String>,
    pub local_text: String,
    pub source_state: String,
    pub suggestion: String,
    pub issue_kind: Option<String>,
    pub fields: Vec<String>,
    pub downstream: Vec<DownstreamReference>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconciledItem {
    pub item: RemediationItem,
    pub verified: bool,
    pub reason: String,
    pub verified_at: Option<String>,
}

pub struct RemediationInput<'a> {
    pub snapshot: &'a ScanSnapshot,
    pub registry: Option<&'a RegistryDocument>,
    pub downstream: Option<&'a DownstreamReport>,
}

pub fn build_remediations(input: &RemediationInput) -> Vec<RemediationItem> {
    let mut items = Vec::new();
    let known = catalog_field_keys(input.snapshot);
    for table in &input.snapshot.catalog.tables {
        for column in &table.columns {
            let Some(comment) = column.comment.as_deref().map(str::trim) else {
                continue;
            };
            if comment.is_empty() || column.comment_source.as_deref() != Some("human") {
                continue;
            }
            items.push(RemediationItem {
                id: format!("comment:{}.{}", table.name, column.name),
                kind: KIND_SUPPLEMENT_COMMENT.to_string(),
                table: table.name.clone(),
                column: Some(column.name.clone()),
                local_text: comment.to_string(),
                source_state: "no_comment".to_string(),
                suggestion: "add_source_comment".to_string(),
                issue_kind: None,
                fields: vec![format!("{}.{}", table.name, column.name)],
                downstream: uses_for(input.downstream, &table.name, Some(&column.name)),
            });
        }
    }
    if let Some(registry) = input.registry {
        for issue in &registry.issues {
            let Some(note) = issue
                .evidence
                .iter()
                .find(|entry| entry.kind == ISSUE_RESOLUTION)
                .map(|entry| entry.summary.as_str())
            else {
                continue;
            };
            let fields: Vec<(String, String)> = issue_field_refs(issue)
                .into_iter()
                .filter(|(table, column)| known.contains(&field_key(table, column)))
                .collect();
            let first = fields
                .first()
                .cloned()
                .unwrap_or_else(|| (String::new(), String::new()));
            let mut downstream = Vec::new();
            for (table, column) in &fields {
                downstream.extend(uses_for(input.downstream, table, Some(column)));
            }
            downstream.sort();
            downstream.dedup();
            items.push(RemediationItem {
                id: format!("resolution:{}", issue.id),
                kind: KIND_ISSUE_RESOLUTION.to_string(),
                table: first.0.clone(),
                column: Some(first.1.clone()),
                local_text: note.to_string(),
                source_state: "conflicting_comments".to_string(),
                suggestion: "unify_in_source".to_string(),
                issue_kind: Some(issue.kind.clone()),
                fields: fields
                    .iter()
                    .map(|(table, column)| format!("{table}.{column}"))
                    .collect(),
                downstream,
            });
        }
    }
    for table in &input.snapshot.catalog.tables {
        if table.kind.eq_ignore_ascii_case("view") || !is_temporary_object(&table.name) {
            continue;
        }
        let downstream = uses_for(input.downstream, &table.name, None);
        items.push(RemediationItem {
            id: format!("cleanup:{}", table.name),
            kind: KIND_CLEANUP_TEMPORARY.to_string(),
            table: table.name.clone(),
            column: None,
            local_text: String::new(),
            source_state: "present".to_string(),
            suggestion: if downstream.is_empty() {
                "drop_when_unreferenced".to_string()
            } else {
                "move_consumers_first".to_string()
            },
            issue_kind: None,
            fields: Vec::new(),
            downstream,
        });
    }
    items
}

fn uses_for(
    downstream: Option<&DownstreamReport>,
    table: &str,
    column: Option<&str>,
) -> Vec<DownstreamReference> {
    let Some(entry) = downstream.and_then(|report| table_downstream(report, table)) else {
        return Vec::new();
    };
    match column {
        None => entry.uses.clone(),
        Some(column) => entry
            .columns
            .iter()
            .find(|entry| entry.column.eq_ignore_ascii_case(column))
            .map(|entry| entry.uses.clone())
            .unwrap_or_default(),
    }
}

pub fn issue_field_refs(issue: &Issue) -> Vec<(String, String)> {
    let mut tokens = Vec::new();
    let mut seen = BTreeSet::new();
    for entry in &issue.evidence {
        if entry.kind == dbcanon_types::semantic::EVIDENCE_KIND_SEMANTIC_SIGNATURE {
            continue;
        }
        for text in [Some(entry.summary.as_str()), entry.source.as_deref()]
            .into_iter()
            .flatten()
        {
            let mut current = String::new();
            for character in text.chars().chain(std::iter::once(' ')) {
                if character.is_ascii_alphanumeric() || character == '_' || character == '.' {
                    current.push(character);
                } else if !current.is_empty() {
                    if let Some((table, column)) = current.split_once('.') {
                        let key = format!(
                            "{}.{}",
                            table.to_ascii_lowercase(),
                            column.to_ascii_lowercase()
                        );
                        if seen.insert(key) {
                            tokens.push((table.to_string(), column.to_string()));
                        }
                    }
                    current.clear();
                }
            }
        }
        if tokens.len() >= ISSUE_FIELDS_LIMIT {
            break;
        }
    }
    tokens
}

pub fn reconcile_remediations(
    items: &[RemediationItem],
    current: Option<&ScanSnapshot>,
    current_registry: Option<&RegistryDocument>,
    verified_at: &str,
) -> Vec<ReconciledItem> {
    let tables = current.map(|snapshot| {
        snapshot
            .catalog
            .tables
            .iter()
            .map(|table| table.name.to_ascii_lowercase())
            .collect::<BTreeSet<_>>()
    });
    let columns = current.map(|snapshot| {
        snapshot
            .catalog
            .tables
            .iter()
            .flat_map(|table| {
                table.columns.iter().map(move |column| {
                    (
                        (
                            table.name.to_ascii_lowercase(),
                            column.name.to_ascii_lowercase(),
                        ),
                        column,
                    )
                })
            })
            .collect::<BTreeMap<_, _>>()
    });
    let column_keys = columns.as_ref().map(|columns| {
        columns
            .keys()
            .map(|(table, column)| field_key(table, column))
            .collect::<BTreeSet<_>>()
    });
    let open_issues: Vec<(String, BTreeSet<String>)> = current_registry
        .map(|registry| {
            registry
                .issues
                .iter()
                .map(|issue| (issue.kind.clone(), field_keys(issue, column_keys.as_ref())))
                .collect()
        })
        .unwrap_or_default();
    items
        .iter()
        .map(|item| {
            let reason = match (item.kind.as_str(), &columns) {
                (_, None) => REASON_NOT_RESCANNED.to_string(),
                (KIND_SUPPLEMENT_COMMENT, Some(columns)) => {
                    let key = (
                        item.table.to_ascii_lowercase(),
                        item.column.clone().unwrap_or_default().to_ascii_lowercase(),
                    );
                    match columns.get(&key) {
                        None => REASON_OBJECT_REMOVED.to_string(),
                        Some(column) if has_source_comment(column) => {
                            REASON_SOURCE_COMMENT_ADDED.to_string()
                        }
                        Some(_) => REASON_STILL_MISSING.to_string(),
                    }
                }
                (KIND_ISSUE_RESOLUTION, Some(_)) => {
                    let kind = item.issue_kind.clone().unwrap_or_default();
                    let item_keys: BTreeSet<String> = item
                        .fields
                        .iter()
                        .map(|field| field.to_ascii_lowercase())
                        .collect();
                    let still_open = open_issues.iter().any(|(issue_kind, keys)| {
                        *issue_kind == kind && keys.iter().any(|key| item_keys.contains(key))
                    });
                    if current_registry.is_none() {
                        REASON_NOT_RESCANNED.to_string()
                    } else if still_open {
                        REASON_ISSUE_STILL_OPEN.to_string()
                    } else {
                        REASON_SOURCE_ISSUE_GONE.to_string()
                    }
                }
                (_, Some(_)) => match &tables {
                    Some(tables) if tables.contains(&item.table.to_ascii_lowercase()) => {
                        REASON_TABLE_STILL_PRESENT.to_string()
                    }
                    Some(_) => REASON_SOURCE_TABLE_REMOVED.to_string(),
                    None => REASON_NOT_RESCANNED.to_string(),
                },
            };
            let verified = matches!(
                reason.as_str(),
                REASON_SOURCE_COMMENT_ADDED
                    | REASON_OBJECT_REMOVED
                    | REASON_SOURCE_TABLE_REMOVED
                    | REASON_SOURCE_ISSUE_GONE
            );
            ReconciledItem {
                item: item.clone(),
                verified,
                verified_at: verified.then(|| verified_at.to_string()),
                reason,
            }
        })
        .collect()
}

fn field_key(table: &str, column: &str) -> String {
    format!(
        "{}.{}",
        table.to_ascii_lowercase(),
        column.to_ascii_lowercase()
    )
}

fn catalog_field_keys(snapshot: &ScanSnapshot) -> BTreeSet<String> {
    snapshot
        .catalog
        .tables
        .iter()
        .flat_map(|table| {
            table
                .columns
                .iter()
                .map(move |column| field_key(&table.name, &column.name))
        })
        .collect()
}

fn field_keys(issue: &Issue, known: Option<&BTreeSet<String>>) -> BTreeSet<String> {
    issue_field_refs(issue)
        .into_iter()
        .map(|(table, column)| field_key(&table, &column))
        .filter(|key| known.is_none_or(|known| known.contains(key)))
        .collect()
}

fn has_source_comment(column: &dbcanon_types::ColumnMeta) -> bool {
    column
        .comment
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty())
        && matches!(
            column.comment_source.as_deref(),
            None | Some(COMMENT_SOURCE_DB)
        )
}
