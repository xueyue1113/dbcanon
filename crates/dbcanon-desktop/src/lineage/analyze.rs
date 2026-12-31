use dbcanon_core::lineage::LineageInputFile;
use dbcanon_core::project::ProjectPaths;

use crate::command_result;

use super::ai_repair::{analyze_ai_first, analyze_with_ai};
use super::types::*;

pub(super) async fn lineage_analyze_with_progress<F>(
    input: LineageAnalyzeInput,
    mut on_progress: F,
) -> Result<LineageAnalyzeView, String>
where
    F: FnMut(LineageProgressEvent) + Send,
{
    let started = std::time::Instant::now();
    let _ = &input.dialect;
    let inputs: Vec<LineageInputFile> = input
        .files
        .iter()
        .map(|file| LineageInputFile::new(file.name.clone(), file.content.clone()))
        .collect();
    let total_files = inputs.len();
    if input.use_ai && input.ai_first {
        match analyze_ai_first(
            &input.project_root,
            &inputs,
            &input.custom_format_hint,
            &mut on_progress,
        )
        .await
        {
            Ok(outcome) => {
                return Ok(LineageAnalyzeView {
                    graph: outcome.graph,
                    ai_used: true,
                    ai_error: None,
                    ai_prompt_version: Some(outcome.prompt_version),
                    detected_format: outcome.detected_format,
                    ai_cleaning_summary: outcome.cleaning_summary,
                    normalized_tasks: outcome.normalized_tasks,
                    ai_batch_total: outcome.ai_batch_total,
                    ai_batch_succeeded: outcome.ai_batch_succeeded,
                    ai_batch_fallback: outcome.ai_batch_fallback,
                    ai_dropped_segments: outcome.ai_dropped_segments,
                });
            }
            Err(message) => {
                on_progress(LineageProgressEvent {
                    phase: "fallback".to_string(),
                    current_batch: 0,
                    total_batches: 0,
                    total_files,
                    processed_files: 0,
                    cleaned_tasks: 0,
                    percent: 80,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    message: "AI 清洗失败，正在回退到本地规则解析".to_string(),
                });
                let mut graph = dbcanon_core::lineage::analyze_files(&inputs);
                if !input.project_root.trim().is_empty() {
                    let paths = ProjectPaths::new(input.project_root.trim());
                    if let Ok(snap) = paths.annotated_snapshot() {
                        let _ = dbcanon_core::lineage::scale::verify_graph_against_catalog(
                            &mut graph, &snap,
                        );
                    }
                }
                on_progress(LineageProgressEvent {
                    phase: "done".to_string(),
                    current_batch: 0,
                    total_batches: 0,
                    total_files,
                    processed_files: total_files,
                    cleaned_tasks: 0,
                    percent: 100,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    message: "血缘解析完成（已回退到本地规则）".to_string(),
                });
                return Ok(LineageAnalyzeView {
                    graph,
                    ai_used: false,
                    ai_error: Some(message),
                    ai_prompt_version: None,
                    detected_format: None,
                    ai_cleaning_summary: None,
                    normalized_tasks: Vec::new(),
                    ai_batch_total: 0,
                    ai_batch_succeeded: 0,
                    ai_batch_fallback: 0,
                    ai_dropped_segments: 0,
                });
            }
        }
    }
    on_progress(LineageProgressEvent {
        phase: "ast_merging".to_string(),
        current_batch: 0,
        total_batches: 0,
        total_files,
        processed_files: 0,
        cleaned_tasks: 0,
        percent: 50,
        elapsed_ms: started.elapsed().as_millis() as u64,
        message: "正在解析 SQL 字段级血缘".to_string(),
    });
    let mut graph = dbcanon_core::lineage::analyze_files(&inputs);
    if !input.project_root.trim().is_empty() {
        let paths = ProjectPaths::new(input.project_root.trim());
        if let Ok(snap) = paths.annotated_snapshot() {
            on_progress(LineageProgressEvent {
                phase: "catalog_align".to_string(),
                current_batch: 0,
                total_batches: 0,
                total_files,
                processed_files: total_files,
                cleaned_tasks: 0,
                percent: 90,
                elapsed_ms: started.elapsed().as_millis() as u64,
                message: "正在与库表目录对齐真实表名".to_string(),
            });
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
    on_progress(LineageProgressEvent {
        phase: "done".to_string(),
        current_batch: 0,
        total_batches: 0,
        total_files,
        processed_files: total_files,
        cleaned_tasks: 0,
        percent: 100,
        elapsed_ms: started.elapsed().as_millis() as u64,
        message: "血缘解析完成".to_string(),
    });
    Ok(LineageAnalyzeView {
        graph,
        ai_used,
        ai_error,
        ai_prompt_version,
        detected_format: None,
        ai_cleaning_summary: None,
        normalized_tasks: Vec::new(),
        ai_batch_total: 0,
        ai_batch_succeeded: 0,
        ai_batch_fallback: 0,
        ai_dropped_segments: 0,
    })
}

#[allow(dead_code)]
pub(super) async fn lineage_analyze_impl(
    input: LineageAnalyzeInput,
) -> Result<LineageAnalyzeView, String> {
    lineage_analyze_with_progress(input, |_| {}).await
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

pub(super) async fn lineage_auto_from_catalog_with_progress<F>(
    input: LineageAutoCatalogInput,
    on_progress: F,
) -> Result<LineageAnalyzeView, String>
where
    F: FnMut(LineageProgressEvent) + Send,
{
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
    lineage_analyze_with_progress(
        LineageAnalyzeInput {
            project_root: input.project_root,
            files,
            dialect: input.dialect,
            use_ai: input.use_ai,
            custom_format_hint: String::new(),
            ai_first: input.use_ai,
        },
        on_progress,
    )
    .await
}

#[cfg(test)]
#[allow(dead_code)]
pub(super) async fn lineage_auto_from_catalog_impl(
    input: LineageAutoCatalogInput,
) -> Result<LineageAnalyzeView, String> {
    lineage_auto_from_catalog_with_progress(input, |_| {}).await
}
