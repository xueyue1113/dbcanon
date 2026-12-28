use std::path::{Path, PathBuf};
use std::sync::Arc;

use dbcanon_core::project::ProjectPaths;
use dbcanon_types::DbCanonError;

use crate::command_result;

use super::index::{evict_project, load_project};
use super::query::find_table;
use super::types::*;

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

pub(super) fn table_note_save_impl(
    input: TableNoteSaveInput,
) -> Result<TableNoteSaveResult, String> {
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
        evict_project(&root);
        Ok(TableNoteSaveResult {
            note,
            updated_at: Some(now),
            updated_by: actor,
        })
    })
}

pub(super) fn sync_registry_note(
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
