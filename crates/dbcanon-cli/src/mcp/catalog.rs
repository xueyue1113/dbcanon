use std::collections::{BTreeMap, HashSet};

use dbcanon_core::issue::{is_resolved, resolution_note};
use dbcanon_export::registry::RegistryDocument;
use dbcanon_types::assets::{is_temporary_object, GapReport};
use dbcanon_types::schema::{SchemaColumn, SchemaTable, SchemaTrap};
use dbcanon_types::{AssetStatus, ScanSnapshot};

pub(super) fn build_tables_from_snapshot_and_registry(
    snapshot: &ScanSnapshot,
    registry: &RegistryDocument,
) -> Vec<SchemaTable> {
    let concept_names: BTreeMap<&str, &str> = registry
        .concepts
        .iter()
        .map(|c| (c.id.as_str(), c.name.as_str()))
        .collect();

    let mut notes_by_field: BTreeMap<(String, String), String> = BTreeMap::new();
    let known_fields: HashSet<(String, String)> = snapshot
        .catalog
        .tables
        .iter()
        .flat_map(|t| {
            t.columns
                .iter()
                .map(move |c| (t.name.clone(), c.name.clone()))
        })
        .collect();
    for issue in &registry.issues {
        if !is_resolved(issue) {
            continue;
        }
        let Some(note) = resolution_note(issue) else {
            continue;
        };
        for token in
            note.split(|c: char| c.is_whitespace() || "，。；、（）()【】[]{}:：,;".contains(c))
        {
            let Some((table, column)) = token.rsplit_once('.') else {
                continue;
            };
            let key = (table.trim().to_string(), column.trim().to_string());
            if known_fields.contains(&key) {
                notes_by_field.entry(key).or_insert_with(|| note.clone());
            }
        }
    }

    let mut tables = Vec::with_capacity(snapshot.catalog.tables.len());
    for table in &snapshot.catalog.tables {
        let mut primary_key = Vec::new();
        let mut unique_columns = Vec::new();
        let mut columns = Vec::with_capacity(table.columns.len());
        for col in &table.columns {
            if col.primary_key {
                primary_key.push(col.name.clone());
            }
            if col.unique {
                unique_columns.push(col.name.clone());
            }
            let mapping = registry
                .field_mappings
                .iter()
                .find(|m| m.field.table == table.name && m.field.column == col.name);
            let (concept_id, concept_name, semantic_status, mapping_note) = match mapping {
                Some(m) => {
                    let cid = m.concept_id.clone();
                    let cname = cid
                        .as_deref()
                        .and_then(|id| concept_names.get(id).copied())
                        .map(str::to_string);
                    let mnote = m
                        .evidence
                        .iter()
                        .find(|e| e.kind == "manual_confirmation")
                        .map(|e| e.summary.clone());
                    (cid, cname, status_label(m.status).to_string(), mnote)
                }
                None => (None, None, "none".to_string(), None),
            };
            let note = notes_by_field
                .get(&(table.name.clone(), col.name.clone()))
                .cloned()
                .or(mapping_note);
            columns.push(SchemaColumn {
                name: col.name.clone(),
                data_type: col.data_type.clone(),
                nullable: col.nullable,
                primary_key: col.primary_key,
                unique: col.unique,
                comment: col.comment.clone(),
                comment_source: col.comment_source.clone(),
                concept_id,
                concept_name,
                semantic_status,
                note,
            });
        }
        tables.push(SchemaTable {
            name: table.name.clone(),
            kind: table.kind.clone(),
            comment: table.comment.clone(),
            temporary: is_temporary_object(&table.name),
            primary_key,
            unique_columns,
            columns,
        });
    }
    tables.sort_by(|a, b| a.name.cmp(&b.name));
    tables
}

pub(super) fn build_traps(
    snapshot: &ScanSnapshot,
    registry: &RegistryDocument,
    gaps: Option<&GapReport>,
) -> Vec<SchemaTrap> {
    let mut traps = Vec::new();
    let mut seen_ids = HashSet::new();

    for issue in &registry.issues {
        let resolved = is_resolved(issue);
        let note = resolution_note(issue);
        let summary = issue
            .evidence
            .iter()
            .filter(|e| {
                e.kind != "metric_name"
                    && e.kind != "issue_resolution"
                    && e.kind != dbcanon_types::semantic::EVIDENCE_KIND_SEMANTIC_SIGNATURE
            })
            .map(|e| e.summary.as_str())
            .collect::<Vec<_>>()
            .join(" | ");
        let mut subjects = Vec::new();
        for ev in &issue.evidence {
            if let Some(src) = &ev.source {
                if !subjects.contains(src) {
                    subjects.push(src.clone());
                }
            }
        }
        if let Some(src) = &issue.source {
            if !subjects.contains(src) {
                subjects.push(src.clone());
            }
        }
        seen_ids.insert(issue.id.clone());
        traps.push(SchemaTrap {
            id: issue.id.clone(),
            kind: issue.kind.clone(),
            severity: issue.severity.clone(),
            status: status_label(issue.status).to_string(),
            summary: if summary.is_empty() {
                issue.kind.clone()
            } else {
                summary
            },
            subjects,
            resolved,
            resolution_note: note,
        });
    }

    if let Some(gap_report) = gaps {
        for entry in gap_report.actionable.iter().chain(&gap_report.review) {
            if !matches!(
                entry.kind.as_str(),
                "metric_conflict"
                    | "same_comment_different_data"
                    | "same_name_different_meaning"
                    | "sql_parse_failure"
                    | "source_failure"
                    | "duplicate_table_name"
                    | "cross_table_field_name"
            ) {
                continue;
            }
            if entry
                .related
                .iter()
                .any(|related_id| seen_ids.contains(related_id))
            {
                continue;
            }
            if seen_ids.insert(entry.id.clone()) {
                traps.push(SchemaTrap {
                    id: entry.id.clone(),
                    kind: entry.kind.clone(),
                    severity: entry.severity.clone(),
                    status: entry.group.clone(),
                    summary: entry.detail.clone(),
                    subjects: vec![entry.subject.clone()],
                    resolved: false,
                    resolution_note: None,
                });
            }
        }
    }

    for table in &snapshot.catalog.tables {
        if is_temporary_object(&table.name) {
            let id = format!("trap_temporary_{}", table.name);
            if seen_ids.insert(id.clone()) {
                traps.push(SchemaTrap {
                    id,
                    kind: "temporary_object".to_string(),
                    severity: "low".to_string(),
                    status: "warning".to_string(),
                    summary: format!(
                        "Temporary/backup object '{}' should not be used for production metrics.",
                        table.name
                    ),
                    subjects: vec![table.name.clone()],
                    resolved: false,
                    resolution_note: None,
                });
            }
        }
    }

    traps
}

pub(super) fn status_label(status: AssetStatus) -> &'static str {
    match status {
        AssetStatus::Confirmed => "confirmed",
        AssetStatus::Inferred => "inferred",
        AssetStatus::Conflict => "conflict",
        AssetStatus::Pending => "pending",
    }
}
