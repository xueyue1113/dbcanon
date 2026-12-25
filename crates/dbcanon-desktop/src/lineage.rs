use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use dbcanon_core::lineage::feedback::{
    apply_comment_feedback, apply_sensitivity_feedback, compute_lineage_feedback,
    FeedbackApplyResult, LineageFeedbackPlan, TableLineageRole,
};
use dbcanon_core::lineage::impact::{trace_column_impact, ColumnImpactReport};
use dbcanon_core::lineage::scale::{
    build_catalog_lineage_overview, extract_ego_lineage, CatalogLineageOverview, EgoDirection,
    EgoLineageOptions, EgoLineageResult,
};
#[cfg(any(feature = "ai", test))]
use dbcanon_core::lineage::AiCandidateEdge as VerifyCandidateEdge;
use dbcanon_core::lineage::{
    LineageEdge, LineageGraph, LineageIndexEntry, LineageInputFile, LineageReview,
    LineageReviewAction, LineageStaleInfo,
};
use dbcanon_core::project::ProjectPaths;
use dbcanon_core::quality_probe::{
    evaluate_probe_metrics, generate_table_probe_sql, ProbeDialect, ProbeOptions,
    TableProbeSqlPlan, TableQualityProbeReport,
};
use dbcanon_query::{
    CellValue, ConnectionTarget as QueryConnectionTarget, QueryExecuteInput, QueryService,
    QuerySource, QueryStatus,
};
use dbcanon_types::connection::ConnectionProfile;
use dbcanon_types::governance::{GovernanceDocument, PiiState, SecurityLevel};
use dbcanon_types::{QueryLimits, QueryResultView, TableMeta};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::command_result;
use crate::connections::{app_data_dir, ConnectionStore};
use crate::query::KeyringQueryExecutor;

#[cfg(feature = "ai")]
const LINEAGE_DEADLINE_SECS: u64 = 120;

#[cfg(feature = "ai")]
const AI_DIGEST_MAX_CHARS: usize = 24_000;

#[cfg(not(feature = "ai"))]
const AI_DISABLED_TEXT: &str = "当前版本未包含 AI 协作";

#[derive(Debug, Clone, Deserialize)]
pub struct LineageFileInput {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub content: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageAnalyzeInput {
    #[serde(default)]
    pub project_root: String,
    #[serde(default)]
    pub files: Vec<LineageFileInput>,
    #[serde(default)]
    pub dialect: Option<String>,
    #[serde(default)]
    pub use_ai: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct LineageCatalogSqlSummary {
    pub view_count: usize,
    pub routine_count: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageAutoCatalogInput {
    pub project_root: String,
    #[serde(default)]
    pub dialect: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageEgoInput {
    pub project_root: String,
    pub focus_table: String,
    #[serde(default)]
    pub direction: Option<String>,
    #[serde(default)]
    pub max_depth: Option<usize>,
    #[serde(default)]
    pub max_nodes: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageColumnImpactInput {
    pub project_root: String,
    pub table: String,
    pub column: String,
    #[serde(default)]
    pub max_depth: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageFeedbackPreviewInput {
    pub project_root: String,
    #[serde(default)]
    pub table: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageFeedbackApplyInput {
    pub project_root: String,
    #[serde(default)]
    pub apply_comments: bool,
    #[serde(default)]
    pub apply_sensitivity: bool,
    #[serde(default)]
    pub overwrite_comments: bool,
    #[serde(default)]
    pub actor: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TableQualityProbeInput {
    pub project_root: String,
    pub table: String,
    #[serde(default)]
    pub dialect: Option<String>,
    #[serde(default)]
    pub sample_limit: Option<u64>,
    #[serde(default)]
    pub max_columns: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TableQualityProbeRunInput {
    pub project_root: String,
    pub connection_id: String,
    pub table: String,
    #[serde(default)]
    pub sample_limit: Option<u64>,
    #[serde(default)]
    pub max_columns: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LineageAnalyzeView {
    pub graph: LineageGraph,
    pub ai_used: bool,
    pub ai_error: Option<String>,
    pub ai_prompt_version: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageSaveInput {
    pub project_root: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub graph: LineageGraph,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageProjectInput {
    pub project_root: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageIdInput {
    pub project_root: String,
    pub id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageReviewInput {
    pub project_root: String,
    pub id: String,
    pub edge_id: String,
    pub action: String,
    pub actor: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub source_field: Option<String>,
    #[serde(default)]
    pub target_field: Option<String>,
    #[serde(default)]
    pub expression: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageBatchReviewInput {
    pub project_root: String,
    pub graph_id: String,
    pub edge_ids: Vec<String>,
    pub decision: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LineageBatchReviewResult {
    pub graph: LineageGraph,
    pub updated_count: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageSearchInput {
    pub project_root: String,
    #[serde(default)]
    pub query: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageExportFileInput {
    pub project_root: String,
    pub file_name: String,
    pub content: String,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(not(feature = "ai"), allow(dead_code))]
pub struct LineageAiRepairInput {
    pub project_root: String,
    pub graph_id: String,
    pub file_id: String,
    pub sql_text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LineageAiRepairCandidate {
    pub edge: LineageEdge,
    pub change_kind: String,
    pub diff_summary: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LineageAiRepairResult {
    pub file_id: String,
    pub candidates: Vec<LineageAiRepairCandidate>,
    pub quarantined_count: usize,
    pub summary: String,
    pub prompt_version: Option<String>,
}

#[cfg(any(feature = "ai", test))]
pub(crate) fn build_verified_repair_candidates(
    file_id: &str,
    file_name: &str,
    sql_text: &str,
    existing_graph: Option<&LineageGraph>,
    raw_candidates: &[VerifyCandidateEdge],
    model_name: &str,
) -> (Vec<LineageAiRepairCandidate>, usize) {
    let inputs = vec![LineageInputFile::new(file_name, sql_text)];
    let mut repair_graph = dbcanon_core::lineage::analyze_files(&inputs);
    let before_issues = repair_graph.issues.len();
    dbcanon_core::lineage::apply_ai_candidates(
        &inputs,
        &mut repair_graph,
        raw_candidates,
        model_name,
        false,
    );
    let quarantined_count = repair_graph
        .issues
        .iter()
        .skip(before_issues)
        .filter(|issue| {
            issue.code == "ai_candidate_rejected"
                || issue.code == "invalid_quote"
                || issue.code == "missing_evidence"
                || issue.message.contains("找不到")
                || issue.message.contains("未知文件")
                || issue.message.contains("不可访问")
        })
        .count();
    let existing_by_id: std::collections::BTreeMap<&str, &LineageEdge> = existing_graph
        .map(|graph| {
            graph
                .edges
                .iter()
                .map(|edge| (edge.id.as_str(), edge))
                .collect()
        })
        .unwrap_or_default();
    let mut verified_candidates = Vec::new();
    for edge in repair_graph.edges {
        if !edge
            .evidence_refs
            .iter()
            .any(|item| !item.quote.trim().is_empty())
        {
            continue;
        }
        let is_ai_edge = edge.ai_model.is_some()
            || edge.verification_status == dbcanon_core::lineage::VerificationStatus::Inferred
            || edge.verification_status
                == dbcanon_core::lineage::VerificationStatus::ReviewRequired;
        if let Some(prev) = existing_by_id.get(edge.id.as_str()) {
            let changed = prev.expression != edge.expression
                || prev.transform_type != edge.transform_type
                || prev.source_field_id != edge.source_field_id
                || prev.target_field_id != edge.target_field_id;
            if changed {
                verified_candidates.push(LineageAiRepairCandidate {
                    diff_summary: format!(
                        "{} -> {} (modified)",
                        edge.source_node_id, edge.target_node_id
                    ),
                    edge,
                    change_kind: "modified".to_string(),
                });
            }
        } else if is_ai_edge || existing_graph.is_some() {
            verified_candidates.push(LineageAiRepairCandidate {
                diff_summary: format!("{} -> {} (added)", edge.source_node_id, edge.target_node_id),
                edge,
                change_kind: "added".to_string(),
            });
        }
    }
    let _ = file_id;
    (verified_candidates, quarantined_count)
}

#[cfg(feature = "ai")]
#[tauri::command]
pub async fn lineage_ai_repair_script(
    input: LineageAiRepairInput,
) -> Result<LineageAiRepairResult, String> {
    if input.sql_text.trim().is_empty() {
        return Err("SQL 脚本内容为空，无法执行 AI 补全".to_string());
    }
    let stored = read_ai_config()?;
    if !stored.lineage_enabled {
        return Err("数据血缘 AI 分析未开启，请在「设置 → AI 协作」中开启后再试".to_string());
    }
    let existing_graph =
        if !input.project_root.trim().is_empty() && !input.graph_id.trim().is_empty() {
            dbcanon_core::lineage::load_graph(
                Path::new(input.project_root.trim()),
                input.graph_id.trim(),
            )
            .ok()
        } else {
            None
        };
    let file_name = existing_graph
        .as_ref()
        .and_then(|graph| {
            graph
                .files
                .iter()
                .find(|file| file.file_id == input.file_id || file.name == input.file_id)
                .map(|file| file.name.clone())
        })
        .unwrap_or_else(|| {
            if input.file_id.trim().is_empty() {
                "repair_script.sql".to_string()
            } else {
                input.file_id.clone()
            }
        });
    let inputs = vec![LineageInputFile::new(
        file_name.clone(),
        input.sql_text.clone(),
    )];
    let temp_graph = dbcanon_core::lineage::analyze_files(&inputs);
    let catalog_digest = if !input.project_root.trim().is_empty() {
        let paths = ProjectPaths::new(input.project_root.trim());
        match paths.annotated_snapshot() {
            Ok(snap) => {
                let gov = paths.load_governance().ok();
                let registry = paths.load_registry().ok();
                let grounding = dbcanon_core::lineage::scale::build_catalog_grounding_digest(
                    &inputs,
                    &temp_graph,
                    &snap,
                    gov.as_ref(),
                    registry.as_ref(),
                    6_000,
                );
                clipped_digest(grounding)
            }
            Err(_) => String::new(),
        }
    } else {
        String::new()
    };
    let client = ai_client(&stored)?;
    let model_name = client.identity().model.clone();
    let model = client.configured().model();
    let file_name_req = file_name.clone();
    let sql_text_req = input.sql_text.clone();
    let analysis = call_model(LINEAGE_DEADLINE_SECS, async move {
        dbcanon_ai::lineage::repair_single_script_lineage(
            model.as_ref(),
            &file_name_req,
            &sql_text_req,
            &catalog_digest,
        )
        .await
    })
    .await?;
    let raw_candidates: Vec<VerifyCandidateEdge> = analysis
        .edges
        .iter()
        .map(|edge| VerifyCandidateEdge {
            source: edge.source.clone(),
            target: edge.target.clone(),
            source_field: edge.source_field.clone(),
            target_field: edge.target_field.clone(),
            relation_type: edge.relation_type.clone(),
            transform_type: edge.transform_type.clone(),
            expression: edge.expression.clone(),
            evidence_file: if edge.evidence_file.trim().is_empty() {
                file_name.clone()
            } else {
                edge.evidence_file.clone()
            },
            evidence_quote: edge.evidence_quote.clone(),
            reason: edge.reason.clone(),
            confidence: edge.confidence,
        })
        .collect();
    let (candidates, quarantined_count) = build_verified_repair_candidates(
        &input.file_id,
        &file_name,
        &input.sql_text,
        existing_graph.as_ref(),
        &raw_candidates,
        &model_name,
    );
    Ok(LineageAiRepairResult {
        file_id: input.file_id,
        candidates,
        quarantined_count,
        summary: analysis.summary,
        prompt_version: Some(analysis.prompt_version),
    })
}

#[cfg(not(feature = "ai"))]
#[tauri::command]
pub async fn lineage_ai_repair_script(
    input: LineageAiRepairInput,
) -> Result<LineageAiRepairResult, String> {
    let _ = input;
    Err(AI_DISABLED_TEXT.to_string())
}

struct LineageAiOutcome {
    prompt_version: String,
}

#[tauri::command]
pub async fn lineage_analyze(input: LineageAnalyzeInput) -> Result<LineageAnalyzeView, String> {
    let _ = &input.dialect;
    let inputs: Vec<LineageInputFile> = input
        .files
        .iter()
        .map(|file| LineageInputFile::new(file.name.clone(), file.content.clone()))
        .collect();
    let mut graph = dbcanon_core::lineage::analyze_files(&inputs);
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
    })
}

fn is_view_kind(kind: &str) -> bool {
    let lower = kind.trim().to_ascii_lowercase();
    lower == "view" || lower == "materialized view"
}

fn routine_to_lineage_file(routine: &dbcanon_types::Routine) -> Option<LineageFileInput> {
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

#[tauri::command]
pub fn lineage_catalog_sql_count(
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

#[tauri::command]
pub async fn lineage_auto_from_catalog(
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
    lineage_analyze(LineageAnalyzeInput {
        project_root: input.project_root,
        files,
        dialect: input.dialect,
        use_ai: false,
    })
    .await
}

pub(crate) fn render_lineage_kb_markdown(graphs: &[LineageGraph]) -> String {
    let mut ordered_graphs: Vec<&LineageGraph> = graphs.iter().collect();
    ordered_graphs.sort_by(|left, right| left.id.cmp(&right.id));
    let mut md = String::from("# Data Lineage Knowledge Base\n\n");
    md.push_str(&format!(
        "- Saved lineage graphs: {}\n\n",
        ordered_graphs.len()
    ));
    for graph in ordered_graphs {
        let accepted = graph
            .edges
            .iter()
            .filter(|e| {
                matches!(
                    e.verification_status,
                    dbcanon_core::lineage::VerificationStatus::Accepted
                        | dbcanon_core::lineage::VerificationStatus::Parsed
                )
            })
            .count();
        md.push_str(&format!(
            "## {} (`{}`)\n\n- Nodes: {} · Edges: {} · Verified/Parsed: {} · Updated: {}\n\n",
            graph.name,
            graph.id,
            graph.nodes.len(),
            graph.edges.len(),
            accepted,
            graph.updated_at
        ));
        let node_names: std::collections::BTreeMap<&str, &str> = graph
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.name.as_str()))
            .collect();
        let mut sorted_edges: Vec<&dbcanon_core::lineage::LineageEdge> =
            graph.edges.iter().collect();
        sorted_edges.sort_by(|left, right| {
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
        md.push_str("| Upstream | Relation | Downstream | Status |\n| --- | --- | --- | --- |\n");
        for edge in sorted_edges.into_iter().take(200) {
            let src = node_names
                .get(edge.source_node_id.as_str())
                .copied()
                .unwrap_or(edge.source_node_id.as_str());
            let dst = node_names
                .get(edge.target_node_id.as_str())
                .copied()
                .unwrap_or(edge.target_node_id.as_str());
            md.push_str(&format!(
                "| `{}` | {:?} | `{}` | {:?} |\n",
                src, edge.relation_type, dst, edge.verification_status
            ));
        }
        if graph.edges.len() > 200 {
            md.push_str(&format!(
                "\n... ({} more edges in `.dbcanon/lineage/{}.json`)\n",
                graph.edges.len() - 200,
                graph.id
            ));
        }
        md.push('\n');
    }
    md
}

pub(crate) fn sync_lineage_kb_markdown(project_root: &Path) {
    let graphs = load_saved_graphs_for_scale(project_root);
    if graphs.is_empty() {
        return;
    }
    let dir = project_root.join("docs").join("lineage");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let md = render_lineage_kb_markdown(&graphs);
    let _ = dbcanon_export::write_text_atomic(&dir.join("README.md"), &md);
}

pub fn lineage_save(input: LineageSaveInput) -> Result<LineageIndexEntry, String> {
    let mut graph = input.graph;
    command_result(|| {
        let root = Path::new(&input.project_root);
        let entry = dbcanon_core::lineage::save_graph(root, &input.name, &mut graph)?;
        sync_lineage_kb_markdown(root);
        Ok(entry)
    })
}

#[tauri::command]
pub fn lineage_list(input: LineageProjectInput) -> Result<Vec<LineageIndexEntry>, String> {
    command_result(|| dbcanon_core::lineage::list_graphs(Path::new(&input.project_root)))
}

#[tauri::command]
pub fn lineage_get(input: LineageIdInput) -> Result<LineageGraph, String> {
    command_result(|| dbcanon_core::lineage::load_graph(Path::new(&input.project_root), &input.id))
}

pub fn lineage_delete(input: LineageIdInput) -> Result<bool, String> {
    command_result(|| {
        dbcanon_core::lineage::delete_graph(Path::new(&input.project_root), &input.id)
    })
}

pub fn lineage_review(input: LineageReviewInput) -> Result<LineageGraph, String> {
    let action = LineageReviewAction::parse(&input.action).ok_or_else(|| {
        format!(
            "未知的血缘审核动作：{}（可用 accept、reject、reopen）",
            input.action
        )
    })?;
    let review = LineageReview {
        edge_id: input.edge_id,
        action,
        actor: input.actor,
        note: input.note,
        source_field: input.source_field,
        target_field: input.target_field,
        expression: input.expression,
    };
    command_result(|| {
        let root = Path::new(&input.project_root);
        let updated = dbcanon_core::lineage::review_edge(root, &input.id, &review)?;
        sync_lineage_kb_markdown(root);
        Ok(updated)
    })
}

pub(crate) fn lineage_batch_review_sync(
    input: LineageBatchReviewInput,
) -> Result<LineageBatchReviewResult, String> {
    let action = LineageReviewAction::parse(&input.decision).ok_or_else(|| {
        format!(
            "未知的血缘批量审核动作：{}（可用 accept、reject）",
            input.decision
        )
    })?;
    if !matches!(
        action,
        LineageReviewAction::Accept | LineageReviewAction::Reject
    ) {
        return Err(format!(
            "批量审核仅支持 accept 或 reject，收到：{}",
            input.decision
        ));
    }
    command_result(|| {
        let root = Path::new(&input.project_root);
        let (graph, updated_count) = dbcanon_core::lineage::review_edges_batch(
            root,
            &input.graph_id,
            &input.edge_ids,
            action,
            "batch-review",
            input.note.as_deref(),
        )?;
        if updated_count > 0 {
            sync_lineage_kb_markdown(root);
        }
        Ok(LineageBatchReviewResult {
            graph,
            updated_count,
        })
    })
}

#[tauri::command]
pub fn lineage_search(input: LineageSearchInput) -> Result<Vec<LineageIndexEntry>, String> {
    command_result(|| {
        dbcanon_core::lineage::search_graphs(Path::new(&input.project_root), &input.query)
    })
}

#[tauri::command]
pub fn lineage_staleness(input: LineageProjectInput) -> Result<Vec<LineageStaleInfo>, String> {
    command_result(|| dbcanon_core::lineage::staleness(Path::new(&input.project_root)))
}

fn load_saved_graphs_for_scale(root: &Path) -> Vec<LineageGraph> {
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

#[tauri::command]
pub async fn lineage_column_impact(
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

fn matches_table_name(candidate: &str, filter: &str) -> bool {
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

#[tauri::command]
pub async fn lineage_feedback_preview(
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

#[tauri::command]
pub async fn lineage_feedback_apply(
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

pub(crate) fn table_quality_probe_plan_sync(
    input: TableQualityProbeInput,
) -> Result<TableProbeSqlPlan, String> {
    let target = input.table.trim().to_string();
    if target.is_empty() {
        return Err("表名不能为空".to_string());
    }
    command_result(|| {
        let paths = ProjectPaths::new(input.project_root.trim());
        let snapshot = paths.load_snapshot()?;
        let table_meta = snapshot
            .catalog
            .tables
            .iter()
            .find(|table| table.name.trim().eq_ignore_ascii_case(&target))
            .or_else(|| {
                snapshot
                    .catalog
                    .tables
                    .iter()
                    .find(|table| matches_table_name(&table.name, &target))
            })
            .ok_or_else(|| {
                dbcanon_types::DbCanonError::InvalidInput(format!("未在快照中找到表：{target}"))
            })?;
        let dialect = match input
            .dialect
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(raw) => ProbeDialect::parse(raw).ok_or_else(|| {
                dbcanon_types::DbCanonError::InvalidInput(format!("不支持的数据库方言：{raw}"))
            })?,
            None => paths
                .load_meta()
                .ok()
                .and_then(|meta| ProbeDialect::parse(meta.dialect_name()))
                .unwrap_or(ProbeDialect::Sqlite),
        };
        let defaults = ProbeOptions::default();
        let opts = ProbeOptions {
            sample_limit: input.sample_limit.unwrap_or(defaults.sample_limit),
            max_columns: input.max_columns.unwrap_or(defaults.max_columns),
        };
        Ok(generate_table_probe_sql(dialect, table_meta, opts))
    })
}

#[tauri::command]
pub async fn table_quality_probe_plan(
    input: TableQualityProbeInput,
) -> Result<TableProbeSqlPlan, String> {
    tauri::async_runtime::spawn_blocking(move || table_quality_probe_plan_sync(input))
        .await
        .map_err(|error| format!("table_quality_probe_plan task failed: {error}"))?
}

fn push_unique_probe_column(target: &mut Vec<String>, candidate: &str) {
    if !target
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(candidate))
    {
        target.push(candidate.to_string());
    }
}

fn select_probe_columns(
    table: &TableMeta,
    plan: &TableProbeSqlPlan,
    max_columns: usize,
) -> Vec<String> {
    let opts = ProbeOptions {
        sample_limit: plan.sample_limit,
        max_columns,
    }
    .normalized();
    let mut selected_columns: Vec<String> = Vec::new();
    for pk in &plan.pk_columns {
        if selected_columns.len() >= opts.max_columns {
            break;
        }
        push_unique_probe_column(&mut selected_columns, pk);
    }
    if let Some(ref fresh) = plan.freshness_column {
        if selected_columns.len() < opts.max_columns {
            push_unique_probe_column(&mut selected_columns, fresh);
        }
    }
    for col in &table.columns {
        if selected_columns.len() >= opts.max_columns {
            break;
        }
        push_unique_probe_column(&mut selected_columns, &col.name);
    }
    selected_columns
}

fn profile_to_query_target(profile: &ConnectionProfile) -> QueryConnectionTarget {
    QueryConnectionTarget {
        db_type: profile.type_key.clone(),
        connection_name: profile.name.clone(),
        connection_id: Some(profile.id.clone()),
        database: profile.database.clone(),
        sqlite_path: profile.sqlite_path.clone(),
        host: profile.host.clone(),
        port: profile.port,
        username: profile.username.clone(),
    }
}

fn parse_u64_cell(cell: &CellValue, column: &str) -> Result<u64, String> {
    match cell {
        CellValue::Null => Ok(0),
        CellValue::Number { value } | CellValue::Text { value } => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return Ok(0);
            }
            if let Ok(parsed) = trimmed.parse::<u64>() {
                return Ok(parsed);
            }
            if let Ok(parsed) = trimmed.parse::<i64>() {
                return Ok(parsed.max(0) as u64);
            }
            if let Ok(parsed) = trimmed.parse::<f64>() {
                if parsed.is_finite() && parsed >= 0.0 {
                    return Ok(parsed.round() as u64);
                }
            }
            Err(format!("探查列 {column} 的值无法解析为非负整数：{value}"))
        }
        CellValue::Boolean { value } => Ok(u64::from(*value)),
        CellValue::Binary { .. } => Err(format!("探查列 {column} 返回了不支持的二进制值")),
    }
}

fn parse_optional_text_cell(cell: &CellValue) -> Option<String> {
    match cell {
        CellValue::Null => None,
        other => {
            let text = other.to_plain_text();
            if text.is_empty() {
                None
            } else {
                Some(text)
            }
        }
    }
}

fn parse_probe_result_view(
    view: &QueryResultView,
    plan: &TableProbeSqlPlan,
    selected_columns: &[String],
) -> Result<TableQualityProbeReport, String> {
    let row = view
        .rows
        .first()
        .ok_or_else(|| "质量探查查询未返回聚合行".to_string())?;
    let mut index: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, col) in view.columns.iter().enumerate() {
        index.insert(col.name.trim().to_ascii_lowercase(), idx);
    }
    let cell_at = |alias: &str| -> Option<&CellValue> {
        index
            .get(&alias.to_ascii_lowercase())
            .and_then(|&idx| row.get(idx))
    };

    let sampled_rows = match cell_at("_sampled_rows") {
        Some(cell) => parse_u64_cell(cell, "_sampled_rows")?,
        None => return Err("质量探查结果缺少 _sampled_rows 列".to_string()),
    };
    let latest_freshness = if plan.freshness_column.is_some() {
        cell_at("_latest_freshness").and_then(parse_optional_text_cell)
    } else {
        None
    };
    let pk_duplicate_count = if !plan.pk_columns.is_empty() {
        match cell_at("_pk_dup_count") {
            Some(cell) => Some(parse_u64_cell(cell, "_pk_dup_count")?),
            None => return Err("质量探查结果缺少 _pk_dup_count 列".to_string()),
        }
    } else {
        None
    };

    let mut raw_columns = Vec::with_capacity(selected_columns.len());
    for (idx, col_name) in selected_columns.iter().enumerate() {
        let null_alias = format!("_null_{idx}");
        let distinct_alias = format!("_distinct_{idx}");
        let null_count = match cell_at(&null_alias) {
            Some(cell) => parse_u64_cell(cell, &null_alias)?,
            None => return Err(format!("质量探查结果缺少 {null_alias} 列")),
        };
        let distinct_count = match cell_at(&distinct_alias) {
            Some(cell) => parse_u64_cell(cell, &distinct_alias)?,
            None => return Err(format!("质量探查结果缺少 {distinct_alias} 列")),
        };
        raw_columns.push((col_name.clone(), null_count, distinct_count));
    }

    Ok(evaluate_probe_metrics(
        &plan.table,
        sampled_rows,
        plan.freshness_column.clone(),
        latest_freshness,
        pk_duplicate_count,
        raw_columns,
    ))
}

pub(crate) async fn run_table_probe_on_target(
    table_meta: &TableMeta,
    dialect: ProbeDialect,
    target: QueryConnectionTarget,
    sample_limit: Option<u64>,
    max_columns: Option<usize>,
) -> Result<TableQualityProbeReport, String> {
    let defaults = ProbeOptions::default();
    let opts = ProbeOptions {
        sample_limit: sample_limit.unwrap_or(defaults.sample_limit),
        max_columns: max_columns.unwrap_or(defaults.max_columns),
    }
    .normalized();
    let plan = generate_table_probe_sql(dialect, table_meta, opts);
    let selected_columns = select_probe_columns(table_meta, &plan, opts.max_columns);

    let service = QueryService::new(Arc::new(KeyringQueryExecutor::new(
        crate::registered_driver_factories(),
    )));
    let outcome = service
        .execute(QueryExecuteInput {
            execution_id: format!("quality-probe-{}", Uuid::new_v4()),
            target,
            sql: plan.sql.clone(),
            limits: QueryLimits {
                max_rows: 1,
                timeout_seconds: 10,
                ..QueryLimits::default()
            },
            source: QuerySource::Adhoc,
            project_root: None,
            sql_file: None,
        })
        .await;

    if outcome.status != QueryStatus::Succeeded {
        let message = outcome
            .error
            .map(|error| error.message)
            .unwrap_or_else(|| "质量探查查询执行失败".to_string());
        return Err(message);
    }

    let result = outcome
        .result
        .ok_or_else(|| "质量探查查询未返回结果集".to_string())?;
    parse_probe_result_view(&result, &plan, &selected_columns)
}

#[tauri::command]
pub async fn table_quality_probe_run(
    input: TableQualityProbeRunInput,
) -> Result<TableQualityProbeReport, String> {
    let target_table = input.table.trim().to_string();
    if target_table.is_empty() {
        return Err("表名不能为空".to_string());
    }
    let connection_id = input.connection_id.trim().to_string();
    if connection_id.is_empty() {
        return Err("连接 ID 不能为空".to_string());
    }
    let project_root = input.project_root.trim().to_string();

    let (table_meta, dialect, query_target) =
        tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
            command_result(|| {
                let paths = ProjectPaths::new(&project_root);
                let snapshot = paths.load_snapshot()?;
                let table_meta = snapshot
                    .catalog
                    .tables
                    .iter()
                    .find(|table| table.name.trim().eq_ignore_ascii_case(&target_table))
                    .or_else(|| {
                        snapshot
                            .catalog
                            .tables
                            .iter()
                            .find(|table| matches_table_name(&table.name, &target_table))
                    })
                    .cloned()
                    .ok_or_else(|| {
                        dbcanon_types::DbCanonError::InvalidInput(format!(
                            "未在快照中找到表：{target_table}"
                        ))
                    })?;
                let store = ConnectionStore::open_for_read(&app_data_dir())?;
                let profile = store.get(&connection_id)?.ok_or_else(|| {
                    dbcanon_types::DbCanonError::InvalidInput(format!(
                        "未找到连接配置：{connection_id}"
                    ))
                })?;
                let dialect = ProbeDialect::parse(&profile.type_key).ok_or_else(|| {
                    dbcanon_types::DbCanonError::InvalidInput(format!(
                        "不支持的数据库方言：{}",
                        profile.type_key
                    ))
                })?;
                Ok((table_meta, dialect, profile_to_query_target(&profile)))
            })
        })
        .await
        .map_err(|error| format!("table_quality_probe_run task failed: {error}"))??;

    run_table_probe_on_target(
        &table_meta,
        dialect,
        query_target,
        input.sample_limit,
        input.max_columns,
    )
    .await
}

#[tauri::command]
pub fn lineage_export_file(input: LineageExportFileInput) -> Result<String, String> {
    command_result(|| {
        let safe_name: String = input
            .file_name
            .chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.') {
                    ch
                } else {
                    '_'
                }
            })
            .collect();
        let clean_name = safe_name.trim_matches('.').trim();
        let file_name = if clean_name.is_empty() {
            "lineage.svg".to_string()
        } else {
            clean_name.to_string()
        };
        let base_dir = if input.project_root.trim().is_empty() {
            std::env::temp_dir().join("dbcanon-lineage")
        } else {
            Path::new(input.project_root.trim())
                .join("docs")
                .join("lineage")
        };
        std::fs::create_dir_all(&base_dir)
            .map_err(|err| dbcanon_types::DbCanonError::Io(err.to_string()))?;
        let target = base_dir.join(file_name);
        dbcanon_export::write_text_atomic(&target, &input.content)?;
        Ok(target.to_string_lossy().into_owned())
    })
}

#[cfg(feature = "ai")]
fn clipped_digest(digest: String) -> String {
    if digest.chars().count() <= AI_DIGEST_MAX_CHARS {
        return digest;
    }
    let mut clipped: String = digest.chars().take(AI_DIGEST_MAX_CHARS).collect();
    clipped.push_str("\n[digest truncated]\n");
    clipped
}

#[cfg(feature = "ai")]
fn read_ai_config() -> Result<AiStoredConfig, String> {
    let path = crate::connections::app_data_dir().join(crate::ai::AI_CONFIG_FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(_) => return Ok(AiStoredConfig::default()),
    };
    serde_json::from_str::<AiStoredConfig>(&text)
        .map_err(|error| format!("AI 配置解析失败：{error}"))
}

#[cfg(feature = "ai")]
#[derive(Debug, Clone, Deserialize)]
struct AiStoredConfig {
    #[serde(default)]
    kind: String,
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    lineage_enabled: bool,
}

#[cfg(feature = "ai")]
impl Default for AiStoredConfig {
    fn default() -> Self {
        Self {
            kind: "disabled".to_string(),
            base_url: None,
            model: None,
            lineage_enabled: false,
        }
    }
}

#[cfg(feature = "ai")]
fn ai_client(stored: &AiStoredConfig) -> Result<dbcanon_ai::client::AiClient, String> {
    use dbcanon_ai::provider::{ProviderConfig, ProviderKind};
    use dbcanon_ai::secret::{KeyringSecretStore, DEFAULT_KEYRING_SERVICE};

    let kind = ProviderKind::parse(&stored.kind)
        .ok_or_else(|| format!("未知的 AI 提供方：{}", stored.kind))?;
    let config = ProviderConfig {
        kind,
        base_url: stored.base_url.clone(),
        model: stored.model.clone(),
        api_key_account: Some(crate::ai::AI_KEY_ACCOUNT.to_string()),
    };
    config
        .validate()
        .map_err(|error| format!("AI 未配置或配置不完整：{error}"))?;
    let store = KeyringSecretStore::new(DEFAULT_KEYRING_SERVICE);
    dbcanon_ai::client::AiClient::from_config(&config, &store)
        .map_err(|error| format!("AI 客户端不可用：{error}"))
}

#[cfg(feature = "ai")]
async fn call_model<T: Send + 'static>(
    secs: u64,
    future: impl std::future::Future<Output = Result<T, dbcanon_ai::ModelError>> + Send + 'static,
) -> Result<T, String> {
    use std::sync::mpsc::{channel, RecvTimeoutError};
    use std::time::Duration;

    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let outcome = tauri::async_runtime::block_on(future);
        let _ = sender.send(outcome);
    });
    let waited = tauri::async_runtime::spawn_blocking(move || {
        receiver.recv_timeout(Duration::from_secs(secs))
    })
    .await;
    match waited {
        Ok(Ok(Ok(value))) => Ok(value),
        Ok(Ok(Err(error))) => Err(format!("AI 分析失败：{error}")),
        Ok(Err(RecvTimeoutError::Timeout)) => Err(format!("AI 分析超时（{secs} 秒）")),
        Ok(Err(RecvTimeoutError::Disconnected)) => Err("AI 分析已取消".to_string()),
        Err(_) => Err("AI 分析已取消".to_string()),
    }
}

#[cfg(feature = "ai")]
async fn analyze_with_ai(
    project_root: &str,
    inputs: &[LineageInputFile],
    graph: &mut LineageGraph,
) -> Result<LineageAiOutcome, String> {
    let stored = read_ai_config()?;
    if !stored.lineage_enabled {
        return Err("数据血缘 AI 分析未开启，请在「设置 → AI 协作」中开启后再试".to_string());
    }
    let client = ai_client(&stored)?;
    let model_name = client.identity().model.clone();
    let files: Vec<dbcanon_ai::lineage::LineageFile> = inputs
        .iter()
        .map(|file| dbcanon_ai::lineage::LineageFile {
            name: file.name.clone(),
            content: file.content.clone(),
        })
        .collect();
    let mut raw_digest = dbcanon_core::lineage::build_ai_digest(inputs, graph);
    let catalog_snapshot = if !project_root.trim().is_empty() {
        let paths = ProjectPaths::new(project_root.trim());
        let snapshot = paths.annotated_snapshot().ok();
        if let Some(ref snap) = snapshot {
            let gov = paths.load_governance().ok();
            let registry = paths.load_registry().ok();
            let grounding = dbcanon_core::lineage::scale::build_catalog_grounding_digest(
                inputs,
                graph,
                snap,
                gov.as_ref(),
                registry.as_ref(),
                6_000,
            );
            raw_digest.push_str(&grounding);
        }
        snapshot
    } else {
        None
    };
    let digest = clipped_digest(raw_digest);
    let model = client.configured().model();
    let analysis = call_model(LINEAGE_DEADLINE_SECS, async move {
        dbcanon_ai::lineage::analyze_lineage_with_evidence(model.as_ref(), &files, &digest).await
    })
    .await?;
    let candidates: Vec<VerifyCandidateEdge> = analysis
        .edges
        .iter()
        .map(|edge| VerifyCandidateEdge {
            source: edge.source.clone(),
            target: edge.target.clone(),
            source_field: edge.source_field.clone(),
            target_field: edge.target_field.clone(),
            relation_type: edge.relation_type.clone(),
            transform_type: edge.transform_type.clone(),
            expression: edge.expression.clone(),
            evidence_file: edge.evidence_file.clone(),
            evidence_quote: edge.evidence_quote.clone(),
            reason: edge.reason.clone(),
            confidence: edge.confidence,
        })
        .collect();
    dbcanon_core::lineage::apply_ai_candidates(inputs, graph, &candidates, &model_name, true);
    if let Some(ref snap) = catalog_snapshot {
        let _ = dbcanon_core::lineage::scale::verify_graph_against_catalog(graph, snap);
    }
    Ok(LineageAiOutcome {
        prompt_version: analysis.prompt_version,
    })
}

#[cfg(not(feature = "ai"))]
async fn analyze_with_ai(
    project_root: &str,
    inputs: &[LineageInputFile],
    graph: &mut LineageGraph,
) -> Result<LineageAiOutcome, String> {
    let _ = (project_root, inputs, graph);
    Err(AI_DISABLED_TEXT.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    const ETL: &str = "INSERT INTO dw.dwd_order (order_id, total)\nSELECT o.id, SUM(o.amount)\nFROM ods_order o\nGROUP BY o.id;\n";

    fn temp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "dbcanon-desktop-lineage-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn analyze_input(use_ai: bool) -> LineageAnalyzeInput {
        LineageAnalyzeInput {
            project_root: String::new(),
            files: vec![LineageFileInput {
                name: "etl_order.sql".to_string(),
                content: ETL.to_string(),
            }],
            dialect: None,
            use_ai,
        }
    }

    fn run_analyze(input: LineageAnalyzeInput) -> LineageAnalyzeView {
        tauri::async_runtime::block_on(lineage_analyze(input)).unwrap()
    }

    #[test]
    fn analyze_without_ai_returns_the_parsed_graph() {
        let view = run_analyze(analyze_input(false));
        assert!(!view.ai_used);
        assert!(view.ai_error.is_none());
        assert!(view.ai_prompt_version.is_none());
        assert_eq!(view.graph.files.len(), 1);
        assert!(view
            .graph
            .edges
            .iter()
            .any(|edge| edge.id == "t:ods_order|t:dw.dwd_order|amount|total|aggregate"));
    }

    #[cfg(not(feature = "ai"))]
    #[test]
    fn analyze_with_ai_keeps_the_deterministic_graph_when_ai_is_absent() {
        let deterministic = run_analyze(analyze_input(false));
        let view = run_analyze(analyze_input(true));
        assert!(!view.ai_used);
        assert_eq!(view.ai_error.as_deref(), Some(AI_DISABLED_TEXT));
        assert!(view.ai_prompt_version.is_none());
        assert_eq!(view.graph.edges, deterministic.graph.edges);
        assert_eq!(view.graph.nodes, deterministic.graph.nodes);
        assert_eq!(
            view.graph.quality.coverage_note,
            deterministic.graph.quality.coverage_note
        );
    }

    #[test]
    fn save_list_get_delete_round_trip() {
        let root = temp_root("store");
        let project_root = root.to_string_lossy().into_owned();
        let view = run_analyze(analyze_input(false));
        let entry = lineage_save(LineageSaveInput {
            project_root: project_root.clone(),
            name: "订单血缘".to_string(),
            graph: view.graph,
        })
        .unwrap();
        assert!(entry.id.starts_with("lg-"));
        assert!(entry.edge_count > 0);

        let listed = lineage_list(LineageProjectInput {
            project_root: project_root.clone(),
        })
        .unwrap();
        assert_eq!(listed.len(), 1);

        let loaded = lineage_get(LineageIdInput {
            project_root: project_root.clone(),
            id: entry.id.clone(),
        })
        .unwrap();
        assert_eq!(loaded.id, entry.id);
        assert_eq!(loaded.name, "订单血缘");

        let found = lineage_search(LineageSearchInput {
            project_root: project_root.clone(),
            query: "dwd_order".to_string(),
        })
        .unwrap();
        assert_eq!(found.len(), 1);

        let stale = lineage_staleness(LineageProjectInput {
            project_root: project_root.clone(),
        })
        .unwrap();
        assert_eq!(stale.len(), 1);
        assert!(stale[0].stale);

        assert!(lineage_delete(LineageIdInput {
            project_root: project_root.clone(),
            id: entry.id.clone(),
        })
        .unwrap());
        assert!(lineage_list(LineageProjectInput { project_root })
            .unwrap()
            .is_empty());
    }

    #[test]
    fn review_accepts_only_known_actions() {
        let root = temp_root("review");
        let project_root = root.to_string_lossy().into_owned();
        let view = run_analyze(analyze_input(false));
        let edge_id = view.graph.edges[0].id.clone();
        let entry = lineage_save(LineageSaveInput {
            project_root: project_root.clone(),
            name: "订单血缘".to_string(),
            graph: view.graph,
        })
        .unwrap();

        let error = lineage_review(LineageReviewInput {
            project_root: project_root.clone(),
            id: entry.id.clone(),
            edge_id: edge_id.clone(),
            action: "approve".to_string(),
            actor: "alice".to_string(),
            note: None,
            source_field: None,
            target_field: None,
            expression: None,
        })
        .unwrap_err();
        assert!(error.contains("approve"), "{error}");

        let reviewed = lineage_review(LineageReviewInput {
            project_root: project_root.clone(),
            id: entry.id.clone(),
            edge_id,
            action: "reject".to_string(),
            actor: "alice".to_string(),
            note: Some("口径待确认".to_string()),
            source_field: None,
            target_field: None,
            expression: None,
        })
        .unwrap();
        assert_eq!(
            reviewed.edges[0].verification_status,
            dbcanon_core::lineage::VerificationStatus::Rejected
        );
        assert_eq!(reviewed.edges[0].reviewed_by.as_deref(), Some("alice"));
        assert_eq!(reviewed.edges[0].review_note.as_deref(), Some("口径待确认"));
    }

    #[test]
    fn lineage_kb_markdown_is_deterministic() {
        let mut graph_a =
            dbcanon_core::lineage::analyze_files(&[dbcanon_core::lineage::LineageInputFile::new(
                "etl.sql",
                "INSERT INTO dwd_orders SELECT id, amount FROM ods_orders;\nINSERT INTO dws_orders SELECT id FROM dwd_orders;",
            )]);
        graph_a.id = "g-det".to_string();
        graph_a.name = "etl".to_string();
        graph_a.updated_at = "2026-12-23T00:00:00Z".to_string();
        let mut graph_b = graph_a.clone();
        graph_b.edges.reverse();
        let first = render_lineage_kb_markdown(&[graph_a]);
        let second = render_lineage_kb_markdown(&[graph_b]);
        assert_eq!(first, second);
    }

    #[test]
    fn lineage_batch_review_updates_multiple_edges_and_syncs_kb() {
        let root = temp_root("batch-review");
        let project_root = root.to_string_lossy().into_owned();
        let view = run_analyze(analyze_input(false));
        assert!(view.graph.edges.len() >= 2);
        let edge_ids: Vec<String> = view
            .graph
            .edges
            .iter()
            .take(2)
            .map(|edge| edge.id.clone())
            .collect();
        let entry = lineage_save(LineageSaveInput {
            project_root: project_root.clone(),
            name: "批量审核测试".to_string(),
            graph: view.graph,
        })
        .unwrap();

        let result = lineage_batch_review_sync(LineageBatchReviewInput {
            project_root: project_root.clone(),
            graph_id: entry.id.clone(),
            edge_ids: edge_ids.clone(),
            decision: "accept".to_string(),
            note: Some("批量确认无冲突边".to_string()),
        })
        .unwrap();
        assert_eq!(result.updated_count, edge_ids.len());
        for target_id in &edge_ids {
            let edge = result
                .graph
                .edges
                .iter()
                .find(|item| &item.id == target_id)
                .unwrap();
            assert_eq!(
                edge.verification_status,
                dbcanon_core::lineage::VerificationStatus::Accepted
            );
            assert_eq!(edge.review_note.as_deref(), Some("批量确认无冲突边"));
        }
        let kb_path = root.join("docs").join("lineage").join("README.md");
        assert!(kb_path.is_file());
        let kb_text = std::fs::read_to_string(&kb_path).unwrap();
        assert!(kb_text.contains("批量审核测试"));
    }

    #[test]
    fn ai_repair_candidates_pass_verifier() {
        let sql =
            "INSERT INTO dws_sales SELECT * FROM ods_order;\n-- derive gmv from ods_order.amount";
        let existing = dbcanon_core::lineage::analyze_files(&[LineageInputFile::new(
            "repair.sql",
            "INSERT INTO dws_sales SELECT id FROM ods_order;",
        )]);
        let raw_candidates = vec![
            VerifyCandidateEdge {
                source: "ods_order".to_string(),
                target: "dws_sales".to_string(),
                source_field: Some("amount".to_string()),
                target_field: Some("gmv".to_string()),
                relation_type: "field".to_string(),
                transform_type: Some("direct".to_string()),
                expression: None,
                evidence_file: "repair.sql".to_string(),
                evidence_quote: "SELECT * FROM ods_order;".to_string(),
                reason: "SELECT * 补全金额字段映射".to_string(),
                confidence: Some(0.85),
            },
            VerifyCandidateEdge {
                source: "ghost_src".to_string(),
                target: "dws_sales".to_string(),
                source_field: Some("fake_col".to_string()),
                target_field: Some("fake_out".to_string()),
                relation_type: "field".to_string(),
                transform_type: Some("direct".to_string()),
                expression: None,
                evidence_file: "repair.sql".to_string(),
                evidence_quote: "THIS QUOTE DOES NOT EXIST IN SQL".to_string(),
                reason: "hallucinated edge".to_string(),
                confidence: Some(0.5),
            },
        ];
        let (verified, quarantined) = build_verified_repair_candidates(
            "f1",
            "repair.sql",
            sql,
            Some(&existing),
            &raw_candidates,
            "test-model",
        );
        assert!(
            quarantined >= 1,
            "expected hallucinated edge to be quarantined"
        );
        assert!(
            verified.iter().any(|item| item.change_kind == "added"
                && item.edge.target_field_id.as_deref() == Some("gmv")),
            "expected verified added candidate: {verified:?}"
        );
        assert!(
            !verified
                .iter()
                .any(|item| item.edge.source_node_id.contains("ghost_src")),
            "hallucinated edge must not pass verifier"
        );
    }

    #[test]
    fn lineage_column_impact_aggregates_saved_graphs_and_sensitivity() {
        let root = temp_root("column-impact");
        let project_root = root.to_string_lossy().to_string();
        let paths = ProjectPaths::new(&root);
        let mut graph_one = dbcanon_core::lineage::analyze_files(&[LineageInputFile::new(
            "ods_to_dwd.sql",
            "INSERT INTO dwd_orders (buyer_phone) SELECT o.phone FROM ods_orders o;",
        )]);
        let mut graph_two = dbcanon_core::lineage::analyze_files(&[LineageInputFile::new(
            "dwd_to_ads.sql",
            "INSERT INTO ads_kpi (contact_phone) SELECT d.buyer_phone FROM dwd_orders d;",
        )]);
        lineage_save(LineageSaveInput {
            project_root: project_root.clone(),
            name: "图谱一".to_string(),
            graph: std::mem::take(&mut graph_one),
        })
        .unwrap();
        lineage_save(LineageSaveInput {
            project_root: project_root.clone(),
            name: "图谱二".to_string(),
            graph: std::mem::take(&mut graph_two),
        })
        .unwrap();
        dbcanon_core::governance::upsert_column_governance(
            &paths.governance_path(),
            "ods_orders",
            "phone",
            Some(SecurityLevel::L3),
            Some(PiiState::Confirmed),
            None,
            None,
            Some("steward"),
        )
        .unwrap();

        let cache = crate::cache::AppCache::default();
        let report = lineage_column_impact_cached(
            LineageColumnImpactInput {
                project_root,
                table: "ods_orders".to_string(),
                column: "phone".to_string(),
                max_depth: Some(4),
            },
            &cache,
        )
        .unwrap();

        assert_eq!(report.source_table, "ods_orders");
        assert_eq!(report.source_column, "phone");
        assert_eq!(report.impacted.len(), 2);
        assert_eq!(report.dws_ads_count, 1);
        assert_eq!(report.sensitive_count, 2);
        assert_eq!(report.impacted[0].table, "dwd_orders");
        assert_eq!(report.impacted[0].column, "buyer_phone");
        assert_eq!(report.impacted[0].hops, 1);
        assert!(report.impacted[0].sensitive_propagation);
        assert_eq!(report.impacted[1].table, "ads_kpi");
        assert_eq!(report.impacted[1].column, "contact_phone");
        assert_eq!(report.impacted[1].hops, 2);
        assert_eq!(report.impacted[1].layer, "ADS");
        assert!(report.impacted[1].sensitive_propagation);
    }

    #[test]
    fn lineage_feedback_preview_and_apply_roundtrip() {
        let root = temp_root("feedback-roundtrip");
        let project_root = root.to_string_lossy().to_string();
        let paths = ProjectPaths::new(&root);
        paths.ensure_layout().unwrap();

        let snapshot = dbcanon_types::ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                tables: vec![
                    dbcanon_types::TableMeta {
                        name: "ods_orders".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![dbcanon_types::ColumnMeta {
                            name: "phone".to_string(),
                            data_type: "VARCHAR".to_string(),
                            nullable: true,
                            comment: Some("买家手机号".to_string()),
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        }],
                    },
                    dbcanon_types::TableMeta {
                        name: "dwd_orders".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![dbcanon_types::ColumnMeta {
                            name: "buyer_phone".to_string(),
                            data_type: "VARCHAR".to_string(),
                            nullable: true,
                            comment: None,
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        }],
                    },
                ],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        std::fs::write(
            paths.snapshot_path(),
            serde_json::to_string_pretty(&snapshot).unwrap(),
        )
        .unwrap();

        let graph = dbcanon_core::lineage::analyze_files(&[LineageInputFile::new(
            "ods_to_dwd.sql",
            "INSERT INTO dwd_orders (buyer_phone) SELECT o.phone FROM ods_orders o;",
        )]);
        lineage_save(LineageSaveInput {
            project_root: project_root.clone(),
            name: "feedback".to_string(),
            graph,
        })
        .unwrap();
        dbcanon_core::governance::upsert_column_governance(
            &paths.governance_path(),
            "ods_orders",
            "phone",
            Some(SecurityLevel::L3),
            Some(PiiState::Confirmed),
            None,
            None,
            Some("steward"),
        )
        .unwrap();

        let cache = crate::cache::AppCache::default();
        let full_plan = lineage_feedback_preview_cached(
            LineageFeedbackPreviewInput {
                project_root: project_root.clone(),
                table: None,
            },
            &cache,
        )
        .unwrap();
        assert_eq!(full_plan.comment_suggestions.len(), 1);
        assert_eq!(full_plan.sensitivity_suggestions.len(), 1);
        assert_eq!(full_plan.table_profiles.len(), 2);

        let filtered_plan = lineage_feedback_preview_cached(
            LineageFeedbackPreviewInput {
                project_root: project_root.clone(),
                table: Some("DWD_ORDERS".to_string()),
            },
            &cache,
        )
        .unwrap();
        assert_eq!(filtered_plan.comment_suggestions.len(), 1);
        assert_eq!(filtered_plan.sensitivity_suggestions.len(), 1);
        assert_eq!(filtered_plan.table_profiles.len(), 1);
        assert_eq!(filtered_plan.table_profiles[0].table, "dwd_orders");

        let applied = lineage_feedback_apply_cached(
            LineageFeedbackApplyInput {
                project_root: project_root.clone(),
                apply_comments: true,
                apply_sensitivity: true,
                overwrite_comments: false,
                actor: Some("steward".to_string()),
            },
            &cache,
        )
        .unwrap();
        assert_eq!(applied.applied_comments, 1);
        assert_eq!(applied.applied_sensitivity, 1);

        let saved_annotations = paths.load_project_annotations().unwrap();
        assert!(saved_annotations.iter().any(|entry| {
            entry.table == "dwd_orders"
                && entry.column.as_deref() == Some("buyer_phone")
                && entry.comment.as_deref() == Some("买家手机号")
                && entry.updated_by.as_deref() == Some("steward")
        }));
        let saved_gov = paths.load_governance().unwrap();
        let resolved = dbcanon_types::governance::resolve_column_governance(
            "dwd_orders",
            "buyer_phone",
            Some(&saved_gov),
        );
        assert_eq!(resolved.security_level, Some(SecurityLevel::L3));
        assert_eq!(resolved.pii_state, Some(PiiState::Confirmed));

        let after_plan = lineage_feedback_preview_cached(
            LineageFeedbackPreviewInput {
                project_root,
                table: None,
            },
            &cache,
        )
        .unwrap();
        assert!(after_plan.comment_suggestions.is_empty());
        assert!(after_plan.sensitivity_suggestions.is_empty());
    }

    #[test]
    fn table_quality_probe_plan_matches_case_insensitive_and_dialects() {
        let root = temp_root("quality-probe");
        let project_root = root.to_string_lossy().to_string();
        let paths = ProjectPaths::new(&root);
        paths.ensure_layout().unwrap();

        let snapshot = dbcanon_types::ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                tables: vec![dbcanon_types::TableMeta {
                    name: "public.orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        dbcanon_types::ColumnMeta {
                            name: "id".to_string(),
                            data_type: "BIGINT".to_string(),
                            nullable: false,
                            comment: None,
                            primary_key: true,
                            unique: true,
                            comment_source: None,
                        },
                        dbcanon_types::ColumnMeta {
                            name: "updated_at".to_string(),
                            data_type: "TIMESTAMP".to_string(),
                            nullable: false,
                            comment: None,
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                        dbcanon_types::ColumnMeta {
                            name: "amount".to_string(),
                            data_type: "DECIMAL".to_string(),
                            nullable: true,
                            comment: None,
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                    ],
                }],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        std::fs::write(
            paths.snapshot_path(),
            serde_json::to_string_pretty(&snapshot).unwrap(),
        )
        .unwrap();

        let pg_plan = table_quality_probe_plan_sync(TableQualityProbeInput {
            project_root: project_root.clone(),
            table: "ORDERS".to_string(),
            dialect: Some("postgres".to_string()),
            sample_limit: Some(500),
            max_columns: Some(5),
        })
        .unwrap();
        assert_eq!(pg_plan.dialect, ProbeDialect::Postgres);
        assert_eq!(pg_plan.table, "public.orders");
        assert_eq!(pg_plan.sample_limit, 500);
        assert_eq!(pg_plan.freshness_column.as_deref(), Some("updated_at"));
        assert_eq!(pg_plan.pk_columns, vec!["id".to_string()]);
        assert!(pg_plan.sql.contains("\"public\".\"orders\""));

        let default_plan = table_quality_probe_plan_sync(TableQualityProbeInput {
            project_root: project_root.clone(),
            table: "PUBLIC.ORDERS".to_string(),
            dialect: None,
            sample_limit: None,
            max_columns: None,
        })
        .unwrap();
        assert_eq!(default_plan.dialect, ProbeDialect::Sqlite);
        assert!(default_plan.sql.contains("\"public\".\"orders\""));

        let mysql_plan = table_quality_probe_plan_sync(TableQualityProbeInput {
            project_root: project_root.clone(),
            table: "orders".to_string(),
            dialect: Some("mysql".to_string()),
            sample_limit: None,
            max_columns: None,
        })
        .unwrap();
        assert_eq!(mysql_plan.dialect, ProbeDialect::Mysql);
        assert!(mysql_plan.sql.contains("`public`.`orders`"));

        let missing = table_quality_probe_plan_sync(TableQualityProbeInput {
            project_root,
            table: "missing_table".to_string(),
            dialect: None,
            sample_limit: None,
            max_columns: None,
        });
        assert!(missing.is_err());
    }

    #[tokio::test]
    async fn run_table_probe_on_sqlite_evaluates_metrics_end_to_end() {
        use dbcanon_core::quality_probe::QualityHealthBadge;

        let root = temp_root("quality-probe-run");
        let db_path = root.join("probe.db");
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE orders (id INTEGER, updated_at TEXT, amount REAL, note TEXT);
             INSERT INTO orders VALUES (1, '2026-01-01 00:00:00', 100.0, 'a');
             INSERT INTO orders VALUES (2, '2026-01-02 00:00:00', 100.0, 'a');
             INSERT INTO orders VALUES (2, '2026-01-03 00:00:00', NULL,  'b');
             INSERT INTO orders VALUES (3, '2026-01-04 00:00:00', NULL,  NULL);",
        )
        .unwrap();
        drop(conn);

        let table_meta = dbcanon_types::TableMeta {
            name: "orders".to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![
                dbcanon_types::ColumnMeta {
                    name: "id".to_string(),
                    data_type: "INTEGER".to_string(),
                    nullable: false,
                    comment: None,
                    primary_key: true,
                    unique: true,
                    comment_source: None,
                },
                dbcanon_types::ColumnMeta {
                    name: "updated_at".to_string(),
                    data_type: "TEXT".to_string(),
                    nullable: false,
                    comment: None,
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                },
                dbcanon_types::ColumnMeta {
                    name: "amount".to_string(),
                    data_type: "REAL".to_string(),
                    nullable: true,
                    comment: None,
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                },
                dbcanon_types::ColumnMeta {
                    name: "note".to_string(),
                    data_type: "TEXT".to_string(),
                    nullable: true,
                    comment: None,
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                },
            ],
        };

        let target = QueryConnectionTarget {
            db_type: "sqlite".to_string(),
            connection_name: "probe-sqlite".to_string(),
            connection_id: None,
            database: None,
            sqlite_path: Some(db_path.to_string_lossy().into_owned()),
            host: None,
            port: None,
            username: None,
        };

        let report = run_table_probe_on_target(
            &table_meta,
            ProbeDialect::Sqlite,
            target,
            Some(100),
            Some(12),
        )
        .await
        .unwrap();

        assert_eq!(report.table, "orders");
        assert_eq!(report.sampled_rows, 4);
        assert_eq!(report.freshness_column.as_deref(), Some("updated_at"));
        assert_eq!(
            report.latest_freshness.as_deref(),
            Some("2026-01-04 00:00:00")
        );
        assert_eq!(report.pk_duplicate_count, Some(1));
        assert_eq!(report.health, QualityHealthBadge::Critical);
        assert_eq!(report.columns.len(), 4);

        let id_col = report.columns.iter().find(|c| c.column == "id").unwrap();
        assert_eq!(id_col.null_count, 0);
        assert!((id_col.null_rate - 0.0).abs() < f64::EPSILON);
        assert_eq!(id_col.distinct_count, 3);
        assert!((id_col.distinct_ratio - 0.75).abs() < f64::EPSILON);
        assert_eq!(id_col.health, QualityHealthBadge::Healthy);

        let fresh_col = report
            .columns
            .iter()
            .find(|c| c.column == "updated_at")
            .unwrap();
        assert_eq!(fresh_col.null_count, 0);
        assert!((fresh_col.null_rate - 0.0).abs() < f64::EPSILON);
        assert_eq!(fresh_col.distinct_count, 4);
        assert!((fresh_col.distinct_ratio - 1.0).abs() < f64::EPSILON);
        assert_eq!(fresh_col.health, QualityHealthBadge::Healthy);

        let amount_col = report
            .columns
            .iter()
            .find(|c| c.column == "amount")
            .unwrap();
        assert_eq!(amount_col.null_count, 2);
        assert!((amount_col.null_rate - 0.5).abs() < f64::EPSILON);
        assert_eq!(amount_col.distinct_count, 1);
        assert!((amount_col.distinct_ratio - 0.25).abs() < f64::EPSILON);
        assert_eq!(amount_col.health, QualityHealthBadge::Warning);

        let note_col = report.columns.iter().find(|c| c.column == "note").unwrap();
        assert_eq!(note_col.null_count, 1);
        assert!((note_col.null_rate - 0.25).abs() < f64::EPSILON);
        assert_eq!(note_col.distinct_count, 2);
        assert!((note_col.distinct_ratio - 0.5).abs() < f64::EPSILON);
        assert_eq!(note_col.health, QualityHealthBadge::Healthy);
    }

    #[test]
    fn lineage_catalog_sql_count_returns_zero_without_snapshot() {
        let root = std::env::temp_dir().join(format!(
            "dbcanon-lineage-empty-catalog-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let summary = lineage_catalog_sql_count(LineageProjectInput {
            project_root: root.to_string_lossy().to_string(),
        })
        .unwrap();
        assert_eq!(summary.view_count, 0);
        assert_eq!(summary.routine_count, 0);
        assert_eq!(summary.total, 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn routine_to_lineage_file_wraps_bare_select_view_ddl() {
        let view = dbcanon_types::Routine {
            name: "dw.v_orders".to_string(),
            kind: "view".to_string(),
            sql: Some("SELECT o.id, o.amount FROM ods_orders o;".to_string()),
            unavailable_reason: None,
        };
        let file = routine_to_lineage_file(&view).unwrap();
        assert_eq!(file.name, "view/dw.v_orders.sql");
        assert_eq!(
            file.content,
            "CREATE VIEW dw.v_orders AS\nSELECT o.id, o.amount FROM ods_orders o;"
        );

        let already_ddl = dbcanon_types::Routine {
            name: "v_existing".to_string(),
            kind: "VIEW".to_string(),
            sql: Some("create view v_existing as select id from orders;".to_string()),
            unavailable_reason: None,
        };
        let ddl_file = routine_to_lineage_file(&already_ddl).unwrap();
        assert_eq!(ddl_file.name, "view/v_existing.sql");
        assert_eq!(
            ddl_file.content,
            "create view v_existing as select id from orders;"
        );

        let proc_item = dbcanon_types::Routine {
            name: "sp_load".to_string(),
            kind: "procedure".to_string(),
            sql: Some("INSERT INTO dm_orders SELECT * FROM ods_orders;".to_string()),
            unavailable_reason: None,
        };
        let proc_file = routine_to_lineage_file(&proc_item).unwrap();
        assert_eq!(proc_file.name, "routine/sp_load.sql");
        assert_eq!(
            proc_file.content,
            "INSERT INTO dm_orders SELECT * FROM ods_orders;"
        );
    }

    #[test]
    fn lineage_catalog_sql_count_and_auto_extract_from_snapshot() {
        let root = std::env::temp_dir().join(format!(
            "dbcanon-lineage-auto-catalog-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let paths = ProjectPaths::new(&root);
        let snapshot = dbcanon_types::ScanSnapshot {
            catalog: dbcanon_types::Catalog::default(),
            routines: vec![
                dbcanon_types::Routine {
                    name: "v_order_summary".to_string(),
                    kind: "view".to_string(),
                    sql: Some("SELECT o.id, o.amount FROM orders o".to_string()),
                    unavailable_reason: None,
                },
                dbcanon_types::Routine {
                    name: "v_empty".to_string(),
                    kind: "view".to_string(),
                    sql: Some("   ".to_string()),
                    unavailable_reason: None,
                },
                dbcanon_types::Routine {
                    name: "p_refresh".to_string(),
                    kind: "procedure".to_string(),
                    sql: Some("INSERT INTO order_mart SELECT id FROM v_order_summary;".to_string()),
                    unavailable_reason: None,
                },
            ],
            profiles: Vec::new(),
        };
        fs::create_dir_all(paths.snapshot_path().parent().unwrap()).unwrap();
        fs::write(
            paths.snapshot_path(),
            serde_json::to_string_pretty(&snapshot).unwrap(),
        )
        .unwrap();

        let summary = lineage_catalog_sql_count(LineageProjectInput {
            project_root: root.to_string_lossy().to_string(),
        })
        .unwrap();
        assert_eq!(summary.view_count, 1);
        assert_eq!(summary.routine_count, 1);
        assert_eq!(summary.total, 2);

        let analyzed =
            tauri::async_runtime::block_on(lineage_auto_from_catalog(LineageAutoCatalogInput {
                project_root: root.to_string_lossy().to_string(),
                dialect: Some("sqlite".to_string()),
            }))
            .unwrap();
        assert!(!analyzed.ai_used);
        assert_eq!(analyzed.graph.files.len(), 2);
        let _ = fs::remove_dir_all(&root);
    }
}
