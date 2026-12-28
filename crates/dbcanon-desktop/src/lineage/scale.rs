use std::collections::BTreeSet;
use std::path::Path;

use dbcanon_core::lineage::feedback::{
    apply_comment_feedback, apply_sensitivity_feedback, compute_lineage_feedback,
    FeedbackApplyResult, LineageFeedbackPlan, TableLineageRole,
};
use dbcanon_core::lineage::impact::{trace_column_impact, ColumnImpactReport};
use dbcanon_core::lineage::scale::{
    build_catalog_lineage_overview, extract_ego_lineage, CatalogLineageOverview, EgoDirection,
    EgoLineageOptions, EgoLineageResult,
};
use dbcanon_core::lineage::LineageGraph;
use dbcanon_core::project::ProjectPaths;
use dbcanon_types::governance::{GovernanceDocument, PiiState, SecurityLevel};

use crate::command_result;

use super::types::*;

pub(super) fn load_saved_graphs_for_scale(root: &Path) -> Vec<LineageGraph> {
    let entries = match dbcanon_core::lineage::list_graphs(root) {
        Ok(list) => list,
        Err(_) => return Vec::new(),
    };
    entries
        .into_iter()
        .take(50)
        .filter_map(|entry| dbcanon_core::lineage::load_graph(root, &entry.id).ok())
        .collect()
}

pub(crate) fn lineage_catalog_overview_cached(
    input: LineageProjectInput,
    cache: &crate::cache::AppCache,
) -> Result<CatalogLineageOverview, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        let paths = ProjectPaths::new(root_text);
        let snapshot = cache.get_or_load_annotated_snapshot(&paths.root)?;
        let governance = paths.load_governance().ok();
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
        let saved_graphs = cache.get_or_load_lineage_graphs(&paths.root);
        Ok(build_catalog_lineage_overview(
            &snapshot,
            governance.as_ref(),
            downstream.as_ref(),
            &saved_graphs,
        ))
    })
}

pub(crate) fn lineage_ego_graph_cached(
    input: LineageEgoInput,
    cache: &crate::cache::AppCache,
) -> Result<EgoLineageResult, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        let paths = ProjectPaths::new(root_text);
        let snapshot = cache.get_or_load_annotated_snapshot(&paths.root)?;
        let governance = paths.load_governance().ok();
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
        let saved_graphs = cache.get_or_load_lineage_graphs(&paths.root);
        let options = EgoLineageOptions {
            focus_table: input.focus_table,
            direction: input
                .direction
                .as_deref()
                .map(EgoDirection::parse)
                .unwrap_or_default(),
            max_depth: input.max_depth.unwrap_or(2),
            max_nodes: input.max_nodes.unwrap_or(60),
        };
        Ok(extract_ego_lineage(
            &snapshot,
            governance.as_ref(),
            downstream.as_ref(),
            &saved_graphs,
            &options,
        ))
    })
}

fn merge_lineage_graphs(graphs: &[LineageGraph]) -> LineageGraph {
    let mut merged = LineageGraph::default();
    for (idx, graph) in graphs.iter().enumerate() {
        let prefix = format!("g{idx}:");
        for file in &graph.files {
            let mut next = file.clone();
            next.file_id = format!("{prefix}{}", file.file_id);
            merged.files.push(next);
        }
        for node in &graph.nodes {
            let mut next = node.clone();
            next.id = format!("{prefix}{}", node.id);
            merged.nodes.push(next);
        }
        for edge in &graph.edges {
            let mut next = edge.clone();
            next.id = format!("{prefix}{}", edge.id);
            next.source_node_id = format!("{prefix}{}", edge.source_node_id);
            next.target_node_id = format!("{prefix}{}", edge.target_node_id);
            for ev in &mut next.evidence_refs {
                ev.file_id = format!("{prefix}{}", ev.file_id);
            }
            merged.edges.push(next);
        }
    }
    merged
}

fn collect_sensitive_columns(
    governance: Option<&GovernanceDocument>,
    graph: &LineageGraph,
) -> BTreeSet<(String, String)> {
    let mut sensitive = BTreeSet::new();
    let Some(gov) = governance else {
        return sensitive;
    };
    let mut sensitive_tables = BTreeSet::new();
    let mut downgraded_columns = BTreeSet::new();
    for (table_name, table_gov) in &gov.tables {
        let table_lower = table_name.trim().to_ascii_lowercase();
        let table_high = matches!(
            table_gov.security_level,
            Some(SecurityLevel::L3 | SecurityLevel::L4)
        );
        if table_high {
            sensitive_tables.insert(table_lower.clone());
        }
        for (col_name, col_gov) in &table_gov.columns {
            let col_lower = col_name.trim().to_ascii_lowercase();
            let effective_level = col_gov.security_level.or(table_gov.security_level);
            let level_high = matches!(effective_level, Some(SecurityLevel::L3 | SecurityLevel::L4));
            let pii_high = matches!(
                col_gov.pii_state,
                Some(PiiState::Confirmed | PiiState::Suspected)
            ) && !gov.is_pii_ignored(table_name, col_name);
            if level_high || pii_high {
                sensitive.insert((table_lower.clone(), col_lower));
            } else if matches!(
                col_gov.security_level,
                Some(SecurityLevel::L1 | SecurityLevel::L2)
            ) {
                downgraded_columns.insert((table_lower.clone(), col_lower));
            }
        }
    }
    if !sensitive_tables.is_empty() {
        for node in &graph.nodes {
            let table_lower = node.name.trim().to_ascii_lowercase();
            if !sensitive_tables.contains(&table_lower) {
                continue;
            }
            for field in &node.fields {
                let key = (table_lower.clone(), field.name.trim().to_ascii_lowercase());
                if !downgraded_columns.contains(&key) {
                    sensitive.insert(key);
                }
            }
        }
        let node_map: std::collections::BTreeMap<&str, &dbcanon_core::lineage::model::LineageNode> =
            graph
                .nodes
                .iter()
                .map(|node| (node.id.as_str(), node))
                .collect();
        for edge in &graph.edges {
            for (node_id, field_id) in [
                (
                    edge.source_node_id.as_str(),
                    edge.source_field_id.as_deref(),
                ),
                (
                    edge.target_node_id.as_str(),
                    edge.target_field_id.as_deref(),
                ),
            ] {
                let (Some(node), Some(field_id)) = (node_map.get(node_id), field_id) else {
                    continue;
                };
                let table_lower = node.name.trim().to_ascii_lowercase();
                if !sensitive_tables.contains(&table_lower) {
                    continue;
                }
                let col_name = node
                    .fields
                    .iter()
                    .find(|field| field.id == field_id)
                    .map(|field| field.name.as_str())
                    .unwrap_or(field_id);
                let key = (table_lower, col_name.trim().to_ascii_lowercase());
                if !downgraded_columns.contains(&key) {
                    sensitive.insert(key);
                }
            }
        }
    }
    sensitive
}

pub(crate) fn lineage_column_impact_cached(
    input: LineageColumnImpactInput,
    cache: &crate::cache::AppCache,
) -> Result<ColumnImpactReport, String> {
    let table = input.table.trim().to_string();
    let column = input.column.trim().to_string();
    if table.is_empty() || column.is_empty() {
        return Err("表名和字段名不能为空".to_string());
    }
    let max_depth = input.max_depth.unwrap_or(4).clamp(1, 6);
    command_result(|| {
        let paths = ProjectPaths::new(input.project_root.trim());
        let saved_graphs = cache.get_or_load_lineage_graphs(&paths.root);
        let governance = paths.load_governance().ok();
        let merged = merge_lineage_graphs(&saved_graphs);
        let sensitive_columns = collect_sensitive_columns(governance.as_ref(), &merged);
        Ok(trace_column_impact(
            &merged,
            &table,
            &column,
            max_depth,
            &sensitive_columns,
        ))
    })
}

pub(super) async fn lineage_column_impact_impl(
    input: LineageColumnImpactInput,
    app: tauri::AppHandle,
) -> Result<ColumnImpactReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let cache_state = tauri::Manager::state::<crate::cache::AppCache>(&app);
        lineage_column_impact_cached(input, cache_state.inner())
    })
    .await
    .map_err(|error| format!("lineage_column_impact task failed: {error}"))?
}

pub(super) fn matches_table_name(candidate: &str, filter: &str) -> bool {
    let cand = candidate.trim();
    let flt = filter.trim();
    if cand.eq_ignore_ascii_case(flt) {
        return true;
    }
    if cand.contains('.') && flt.contains('.') {
        return false;
    }
    let cand_bare = cand.rsplit('.').next().unwrap_or(cand);
    let flt_bare = flt.rsplit('.').next().unwrap_or(flt);
    cand_bare.eq_ignore_ascii_case(flt_bare)
}

fn filter_feedback_plan_by_table(plan: &mut LineageFeedbackPlan, table_filter: &str) {
    plan.comment_suggestions.retain(|item| {
        matches_table_name(&item.target_table, table_filter)
            || matches_table_name(&item.source_table, table_filter)
    });
    plan.sensitivity_suggestions.retain(|item| {
        matches_table_name(&item.target_table, table_filter)
            || matches_table_name(&item.source_table, table_filter)
    });
    plan.table_profiles
        .retain(|item| matches_table_name(&item.table, table_filter));
    let hub_count = plan
        .table_profiles
        .iter()
        .filter(|profile| profile.role == TableLineageRole::Hub)
        .count();
    let orphan_count = plan
        .table_profiles
        .iter()
        .filter(|profile| profile.role == TableLineageRole::Orphan)
        .count();
    plan.summary = format!(
        "comment_suggestions={}, sensitivity_suggestions={}, tables={} (hubs={}, orphans={})",
        plan.comment_suggestions.len(),
        plan.sensitivity_suggestions.len(),
        plan.table_profiles.len(),
        hub_count,
        orphan_count,
    );
}

pub(crate) fn lineage_feedback_preview_cached(
    input: LineageFeedbackPreviewInput,
    cache: &crate::cache::AppCache,
) -> Result<LineageFeedbackPlan, String> {
    command_result(|| {
        let paths = ProjectPaths::new(input.project_root.trim());
        let saved_graphs = cache.get_or_load_lineage_graphs(&paths.root);
        let snapshot = paths.load_snapshot()?;
        let governance = paths.load_governance().ok();
        let annotations = paths.load_project_annotations().ok();
        let mut plan = compute_lineage_feedback(
            &saved_graphs,
            &snapshot,
            governance.as_ref(),
            annotations.as_deref(),
        );
        if let Some(table_filter) = input
            .table
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            filter_feedback_plan_by_table(&mut plan, table_filter);
        }
        Ok(plan)
    })
}

pub(super) async fn lineage_feedback_preview_impl(
    input: LineageFeedbackPreviewInput,
    app: tauri::AppHandle,
) -> Result<LineageFeedbackPlan, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let cache_state = tauri::Manager::state::<crate::cache::AppCache>(&app);
        lineage_feedback_preview_cached(input, cache_state.inner())
    })
    .await
    .map_err(|error| format!("lineage_feedback_preview task failed: {error}"))?
}

pub(crate) fn lineage_feedback_apply_cached(
    input: LineageFeedbackApplyInput,
    cache: &crate::cache::AppCache,
) -> Result<FeedbackApplyResult, String> {
    command_result(|| {
        let paths = ProjectPaths::new(input.project_root.trim());
        let saved_graphs = cache.get_or_load_lineage_graphs(&paths.root);
        let snapshot = paths.load_snapshot()?;
        let governance = paths.load_governance().ok();
        let annotations = paths.load_project_annotations().ok();
        let plan = compute_lineage_feedback(
            &saved_graphs,
            &snapshot,
            governance.as_ref(),
            annotations.as_deref(),
        );
        let actor = input
            .actor
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("desktop");
        let mut result = FeedbackApplyResult::default();

        if input.apply_comments {
            let mut entries = annotations.unwrap_or_default();
            let before = entries.clone();
            let (applied, skipped) = apply_comment_feedback(
                &mut entries,
                &plan.comment_suggestions,
                actor,
                input.overwrite_comments,
            );
            if applied > 0 {
                let ann_path = paths.annotations_path();
                for (idx, entry) in entries.iter().enumerate() {
                    let Some(column) = entry.column.as_deref() else {
                        continue;
                    };
                    let changed = match before.get(idx) {
                        Some(prev) => prev != entry,
                        None => true,
                    };
                    if !changed {
                        continue;
                    }
                    dbcanon_core::annotations::set_human_annotation_with_meta(
                        &ann_path,
                        &entry.table,
                        column,
                        entry.comment.as_deref(),
                        entry.updated_at.as_deref(),
                        entry.updated_by.as_deref(),
                    )?;
                }
            }
            result.applied_comments = applied;
            result.skipped_comments = skipped;
        }

        if input.apply_sensitivity {
            let mut doc = governance.unwrap_or_default();
            let (applied, skipped) =
                apply_sensitivity_feedback(&mut doc, &plan.sensitivity_suggestions, actor);
            if applied > 0 {
                dbcanon_core::governance::save_governance(&paths.governance_path(), &doc)?;
            }
            result.applied_sensitivity = applied;
            result.skipped_sensitivity = skipped;
        }

        if result.applied_comments > 0 || result.applied_sensitivity > 0 {
            cache.invalidate_project(&paths.root);
        }

        Ok(result)
    })
}

pub(super) async fn lineage_feedback_apply_impl(
    input: LineageFeedbackApplyInput,
    app: tauri::AppHandle,
) -> Result<FeedbackApplyResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let cache_state = tauri::Manager::state::<crate::cache::AppCache>(&app);
        lineage_feedback_apply_cached(input, cache_state.inner())
    })
    .await
    .map_err(|error| format!("lineage_feedback_apply task failed: {error}"))?
}
