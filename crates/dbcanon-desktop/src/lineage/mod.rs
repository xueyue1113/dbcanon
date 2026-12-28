use tauri::Emitter;

mod ai_repair;
mod analyze;
mod probe;
mod scale;
mod store;
mod types;

#[cfg(test)]
pub(crate) use ai_repair::build_verified_repair_candidates;
pub(crate) use scale::{lineage_catalog_overview_cached, lineage_ego_graph_cached};
pub(crate) use store::lineage_batch_review_sync;
pub use store::{lineage_delete, lineage_review, lineage_save};
pub use types::*;

#[tauri::command]
pub async fn lineage_ai_repair_script(
    input: LineageAiRepairInput,
) -> Result<LineageAiRepairResult, String> {
    ai_repair::lineage_ai_repair_script_impl(input).await
}

#[tauri::command]
pub async fn lineage_analyze(
    input: LineageAnalyzeInput,
    app: tauri::AppHandle,
) -> Result<LineageAnalyzeView, String> {
    let app_handle = app.clone();
    analyze::lineage_analyze_with_progress(input, move |event| {
        let _ = app_handle.emit("lineage:progress", &event);
    })
    .await
}

#[tauri::command]
pub fn lineage_catalog_sql_count(
    input: LineageProjectInput,
) -> Result<LineageCatalogSqlSummary, String> {
    analyze::lineage_catalog_sql_count_impl(input)
}

#[tauri::command]
pub async fn lineage_auto_from_catalog(
    input: LineageAutoCatalogInput,
    app: tauri::AppHandle,
) -> Result<LineageAnalyzeView, String> {
    let app_handle = app.clone();
    analyze::lineage_auto_from_catalog_with_progress(input, move |event| {
        let _ = app_handle.emit("lineage:progress", &event);
    })
    .await
}

#[tauri::command]
pub fn lineage_cleaning_rules_get(
    input: LineageProjectInput,
) -> Result<LineageCleaningRulesStore, String> {
    store::lineage_cleaning_rules_get_impl(input)
}

#[tauri::command]
pub fn lineage_cleaning_rules_save(
    input: LineageCleaningRulesSaveInput,
) -> Result<LineageCleaningRulesStore, String> {
    store::lineage_cleaning_rules_save_impl(input)
}

#[tauri::command]
pub fn lineage_list(
    input: LineageProjectInput,
) -> Result<Vec<dbcanon_core::lineage::LineageIndexEntry>, String> {
    store::lineage_list_impl(input)
}

#[tauri::command]
pub fn lineage_get(input: LineageIdInput) -> Result<dbcanon_core::lineage::LineageGraph, String> {
    store::lineage_get_impl(input)
}

#[tauri::command]
pub fn lineage_search(
    input: LineageSearchInput,
) -> Result<Vec<dbcanon_core::lineage::LineageIndexEntry>, String> {
    store::lineage_search_impl(input)
}

#[tauri::command]
pub fn lineage_staleness(
    input: LineageProjectInput,
) -> Result<Vec<dbcanon_core::lineage::LineageStaleInfo>, String> {
    store::lineage_staleness_impl(input)
}

#[tauri::command]
pub async fn lineage_column_impact(
    input: LineageColumnImpactInput,
    app: tauri::AppHandle,
) -> Result<dbcanon_core::lineage::impact::ColumnImpactReport, String> {
    scale::lineage_column_impact_impl(input, app).await
}

#[tauri::command]
pub async fn lineage_feedback_preview(
    input: LineageFeedbackPreviewInput,
    app: tauri::AppHandle,
) -> Result<dbcanon_core::lineage::feedback::LineageFeedbackPlan, String> {
    scale::lineage_feedback_preview_impl(input, app).await
}

#[tauri::command]
pub async fn lineage_feedback_apply(
    input: LineageFeedbackApplyInput,
    app: tauri::AppHandle,
) -> Result<dbcanon_core::lineage::feedback::FeedbackApplyResult, String> {
    scale::lineage_feedback_apply_impl(input, app).await
}

#[tauri::command]
pub async fn table_quality_probe_plan(
    input: TableQualityProbeInput,
) -> Result<dbcanon_core::quality_probe::TableProbeSqlPlan, String> {
    probe::table_quality_probe_plan_impl(input).await
}

#[tauri::command]
pub async fn table_quality_probe_run(
    input: TableQualityProbeRunInput,
) -> Result<dbcanon_core::quality_probe::TableQualityProbeReport, String> {
    probe::table_quality_probe_run_impl(input).await
}

#[tauri::command]
pub fn lineage_export_file(input: LineageExportFileInput) -> Result<String, String> {
    store::lineage_export_file_impl(input)
}

#[cfg(all(test, not(feature = "ai")))]
use ai_repair::*;
#[cfg(test)]
use analyze::*;
#[cfg(test)]
use dbcanon_core::lineage::LineageInputFile;
#[cfg(test)]
use dbcanon_core::project::ProjectPaths;
#[cfg(test)]
use probe::*;
#[cfg(test)]
use scale::*;
#[cfg(test)]
use store::*;
#[cfg(test)]
mod tests;
