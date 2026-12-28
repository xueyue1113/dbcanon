use dbcanon_core::lineage::LineageInputFile;
use dbcanon_core::project::ProjectPaths;

use crate::command_result;

use super::ai_repair::{analyze_ai_first, analyze_with_ai};
use super::types::*;

pub(super) async fn lineage_analyze_impl(
    input: LineageAnalyzeInput,
) -> Result<LineageAnalyzeView, String> {
    let _ = &input.dialect;
    let inputs: Vec<LineageInputFile> = input
        .files
        .iter()
        .map(|file| LineageInputFile::new(file.name.clone(), file.content.clone()))
        .collect();
    if input.use_ai && input.ai_first {
        match analyze_ai_first(&input.project_root, &inputs, &input.custom_format_hint).await {
            Ok(outcome) => {
                return Ok(LineageAnalyzeView {
                    graph: outcome.graph,
                    ai_used: true,
                    ai_error: None,
                    ai_prompt_version: Some(outcome.prompt_version),
                    detected_format: outcome.detected_format,
                    ai_cleaning_summary: outcome.cleaning_summary,
                    normalized_tasks: outcome.normalized_tasks,
                });
            }
            Err(message) => {
                let mut graph = dbcanon_core::lineage::analyze_files(&inputs);
                if !input.project_root.trim().is_empty() {
                    let paths = ProjectPaths::new(input.project_root.trim());
                    if let Ok(snap) = paths.annotated_snapshot() {
                        let _ = dbcanon_core::lineage::scale::verify_graph_against_catalog(
                            &mut graph, &snap,
                        );
                    }
                }
                return Ok(LineageAnalyzeView {
                    graph,
                    ai_used: false,
                    ai_error: Some(message),
                    ai_prompt_version: None,
                    detected_format: None,
                    ai_cleaning_summary: None,
                    normalized_tasks: Vec::new(),
                });
            }
        }
    }
    let mut graph = dbcanon_core::lineage::analyze_files(&inputs);
    if !input.project_root.trim().is_empty() {
        let paths = ProjectPaths::new(input.project_root.trim());
        if let Ok(snap) = paths.annotated_snapshot() {
            let _ = dbcanon_core::lineage::scale::verify_graph_against_catalog(&mut graph, &snap);
        }
    }
    let mut ai_used = false;
    let mut ai_error = None;
    let mut ai_prompt_version = None;
    if input.use_ai {
        match analyze_with_ai(&input.project_root, &inputs, &mut graph).await {
            Ok(outcome) => {
                ai_used = true;
                ai_prompt_version = Some(outcome.prompt_version);
            }
            Err(message) => ai_error = Some(message),
        }
    }
    Ok(LineageAnalyzeView {
        graph,
        ai_used,
        ai_error,
        ai_prompt_version,
        detected_format: None,
        ai_cleaning_summary: None,
        normalized_tasks: Vec::new(),
    })
}

fn is_view_kind(kind: &str) -> bool {
    let lower = kind.trim().to_ascii_lowercase();
    lower == "view" || lower == "materialized view"
}

pub(super) fn routine_to_lineage_file(
    routine: &dbcanon_types::Routine,
) -> Option<LineageFileInput> {
    let trimmed = routine.sql.as_deref()?.trim();
    if trimmed.is_empty() {
        return None;
    }
    if is_view_kind(&routine.kind) {
        let starts_with_create = trimmed
            .split_whitespace()
            .next()
            .is_some_and(|word| word.eq_ignore_ascii_case("CREATE"));
        let content = if starts_with_create {
            trimmed.to_string()
        } else {
            format!(
                "CREATE VIEW {} AS\n{};",
                routine.name,
                trimmed.trim_end_matches(';')
            )
        };
        Some(LineageFileInput {
            name: format!("view/{}.sql", routine.name),
            content,
        })
    } else {
        Some(LineageFileInput {
            name: format!("routine/{}.sql", routine.name),
            content: trimmed.to_string(),
        })
    }
}

pub(super) fn lineage_catalog_sql_count_impl(
    input: LineageProjectInput,
) -> Result<LineageCatalogSqlSummary, String> {
    let paths = ProjectPaths::new(input.project_root.trim());
    if !paths.has_snapshot() {
        return Ok(LineageCatalogSqlSummary {
            view_count: 0,
            routine_count: 0,
            total: 0,
        });
    }
    let snapshot = command_result(|| paths.load_snapshot())?;
    let mut view_count = 0usize;
    let mut routine_count = 0usize;
    for routine in &snapshot.routines {
        if !routine
            .sql
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty())
        {
            continue;
        }
        if is_view_kind(&routine.kind) {
            view_count += 1;
        } else {
            routine_count += 1;
        }
    }
    Ok(LineageCatalogSqlSummary {
        view_count,
        routine_count,
        total: view_count + routine_count,
    })
}

pub(super) async fn lineage_auto_from_catalog_impl(
    input: LineageAutoCatalogInput,
) -> Result<LineageAnalyzeView, String> {
    let paths = ProjectPaths::new(input.project_root.trim());
    let snapshot = command_result(|| paths.load_snapshot())?;
    let files: Vec<LineageFileInput> = snapshot
        .routines
        .iter()
        .filter_map(routine_to_lineage_file)
        .collect();
    if files.is_empty() {
        return Err("no view or routine definitions found in scanned snapshot".to_string());
    }
    lineage_analyze_impl(LineageAnalyzeInput {
        project_root: input.project_root,
        files,
        dialect: input.dialect,
        use_ai: input.use_ai,
        custom_format_hint: String::new(),
        ai_first: input.use_ai,
    })
    .await
}
