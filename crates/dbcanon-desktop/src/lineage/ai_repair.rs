#[cfg(feature = "ai")]
use std::path::Path;

#[cfg(any(feature = "ai", test))]
use dbcanon_core::lineage::{AiCandidateEdge as VerifyCandidateEdge, LineageEdge};
use dbcanon_core::lineage::{LineageGraph, LineageInputFile};
#[cfg(feature = "ai")]
use dbcanon_core::project::ProjectPaths;
#[cfg(feature = "ai")]
use serde::Deserialize;

#[cfg(feature = "ai")]
const LINEAGE_DEADLINE_SECS: u64 = 120;

#[cfg(feature = "ai")]
const AI_DIGEST_MAX_CHARS: usize = 24_000;

#[cfg(feature = "ai")]
const AI_FILES_MAX_COUNT: usize = 16;

#[cfg(feature = "ai")]
const AI_FILES_TOTAL_MAX_CHARS: usize = 24_000;

#[cfg(feature = "ai")]
const AI_SINGLE_FILE_MAX_CHARS: usize = 6_000;

#[cfg(any(feature = "ai", test))]
const MAX_NORMALIZE_BATCHES: usize = 40;

#[cfg(any(feature = "ai", test))]
const NORMALIZE_BATCH_MAX_CHARS: usize = 16_000;

#[cfg(feature = "ai")]
const NORMALIZE_CATALOG_DIGEST_MAX_CHARS: usize = 6_000;

#[cfg(not(feature = "ai"))]
pub(super) const AI_DISABLED_TEXT: &str = "当前版本未包含 AI 协作";

use super::types::*;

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

pub(super) async fn lineage_ai_repair_script_impl(
    input: LineageAiRepairInput,
) -> Result<LineageAiRepairResult, String> {
    if input.sql_text.trim().is_empty() {
        return Err("SQL 脚本内容为空，无法执行 AI 补全".to_string());
    }
    let stored = read_ai_config()?;
    ensure_ai_configured(&stored)?;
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
pub(super) async fn lineage_ai_repair_script_impl(
    input: LineageAiRepairInput,
) -> Result<LineageAiRepairResult, String> {
    let _ = input;
    Err(AI_DISABLED_TEXT.to_string())
}

pub(super) struct LineageAiOutcome {
    pub(super) prompt_version: String,
}

pub(super) struct AiFirstOutcome {
    pub(super) graph: LineageGraph,
    pub(super) prompt_version: String,
    pub(super) detected_format: Option<String>,
    pub(super) cleaning_summary: Option<String>,
    pub(super) normalized_tasks: Vec<NormalizedLineageTaskView>,
    pub(super) ai_batch_total: usize,
    pub(super) ai_batch_succeeded: usize,
    pub(super) ai_batch_fallback: usize,
    pub(super) ai_dropped_segments: usize,
}

#[cfg(any(feature = "ai", test))]
fn sanitize_task_slug(raw: &str) -> String {
    let slug: String = raw
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' {
                ch.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = slug.trim_matches('_');
    if trimmed.is_empty() {
        "task".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(any(feature = "ai", test))]
fn strip_leading_sql_comments(sql: &str) -> &str {
    let mut rest = sql;
    loop {
        let trimmed = rest.trim_start();
        if let Some(after_dash) = trimmed.strip_prefix("--") {
            match after_dash.find('\n') {
                Some(idx) => rest = &after_dash[idx + 1..],
                None => return "",
            }
            continue;
        }
        if let Some(after_open) = trimmed.strip_prefix("/*") {
            match after_open.find("*/") {
                Some(idx) => rest = &after_open[idx + 2..],
                None => return "",
            }
            continue;
        }
        return trimmed;
    }
}

#[cfg(any(feature = "ai", test))]
fn sql_needs_insert_wrapper(sql: &str) -> bool {
    let body = strip_leading_sql_comments(sql);
    let first_word = body
        .split(|ch: char| ch.is_whitespace() || ch == '(')
        .find(|token| !token.is_empty());
    let Some(word) = first_word else {
        return false;
    };
    word.eq_ignore_ascii_case("SELECT") || word.eq_ignore_ascii_case("WITH")
}

#[cfg(any(feature = "ai", test))]
fn parse_target_kind(raw: &str) -> dbcanon_core::lineage::NodeKind {
    use dbcanon_core::lineage::NodeKind;
    match raw.trim().to_ascii_lowercase().as_str() {
        "view" | "materialized view" | "materialized_view" => NodeKind::View,
        "dataset" => NodeKind::Dataset,
        "report" => NodeKind::Report,
        "file" => NodeKind::File,
        "job" => NodeKind::Job,
        "custom" => NodeKind::Custom,
        _ => NodeKind::Table,
    }
}

#[cfg(any(feature = "ai", test))]
fn parse_normalized_transform_type(raw: &str) -> Option<dbcanon_core::lineage::TransformType> {
    use dbcanon_core::lineage::TransformType;
    match raw.trim().to_ascii_lowercase().as_str() {
        "passthrough" | "direct" => Some(TransformType::Passthrough),
        "rename" => Some(TransformType::Rename),
        "aggregate" => Some(TransformType::Aggregate),
        "transform" | "cast" | "expression" | "case" | "lookup" => Some(TransformType::Transform),
        "unknown" => Some(TransformType::Unknown),
        _ => TransformType::parse(raw),
    }
}

#[cfg(any(feature = "ai", test))]
fn is_forbidden_csv_node_ref(raw: &str) -> bool {
    raw.trim().to_ascii_lowercase().contains("csv::")
}

#[cfg(any(feature = "ai", test))]
fn non_empty_trimmed(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[cfg(any(feature = "ai", test))]
fn edge_match_key(
    source_node_id: &str,
    target_node_id: &str,
    source_field_id: Option<&str>,
    target_field_id: Option<&str>,
) -> (String, String, Option<String>, Option<String>) {
    (
        source_node_id.to_ascii_lowercase(),
        target_node_id.to_ascii_lowercase(),
        source_field_id.map(|s| s.to_ascii_lowercase()),
        target_field_id.map(|s| s.to_ascii_lowercase()),
    )
}

#[cfg(any(feature = "ai", test))]
fn resolve_evidence_file_ref(graph: &LineageGraph, evidence_file: &str) -> (String, String) {
    let needle = evidence_file.trim();
    if !needle.is_empty() {
        if let Some(found) = graph
            .files
            .iter()
            .find(|f| f.name.eq_ignore_ascii_case(needle))
        {
            return (found.file_id.clone(), found.sha256.clone());
        }
        if let Some(found) = graph
            .files
            .iter()
            .find(|f| f.name.ends_with(needle) || needle.ends_with(&f.name))
        {
            return (found.file_id.clone(), found.sha256.clone());
        }
    }
    if let Some(first) = graph.files.first() {
        (first.file_id.clone(), first.sha256.clone())
    } else {
        ("f1".to_string(), String::new())
    }
}

#[cfg(any(feature = "ai", test))]
fn append_missing_file_refs(
    graph: &mut LineageGraph,
    det_files: &[dbcanon_core::lineage::LineageFileRef],
) {
    if graph.files.is_empty() {
        graph.files = det_files.to_vec();
        return;
    }
    let mut existing_ids: std::collections::HashSet<String> =
        graph.files.iter().map(|f| f.file_id.clone()).collect();
    let existing_names: std::collections::HashSet<String> = graph
        .files
        .iter()
        .map(|f| f.name.to_ascii_lowercase())
        .collect();
    let mut next_idx = 1usize;
    for file in det_files {
        if existing_names.contains(&file.name.to_ascii_lowercase()) {
            continue;
        }
        let mut file_id = format!("orig-{next_idx}");
        while existing_ids.contains(&file_id) {
            next_idx += 1;
            file_id = format!("orig-{next_idx}");
        }
        next_idx += 1;
        existing_ids.insert(file_id.clone());
        let mut cloned = file.clone();
        cloned.file_id = file_id;
        graph.files.push(cloned);
    }
}

#[cfg(any(feature = "ai", test))]
fn recompute_quality_report(graph: &mut LineageGraph, model_name: &str, task_count: usize) {
    use dbcanon_core::lineage::VerificationStatus;
    let mut parsed = 0usize;
    let mut inferred = 0usize;
    let mut review_required = 0usize;
    let mut rejected = 0usize;
    for edge in &graph.edges {
        match edge.verification_status {
            VerificationStatus::Parsed | VerificationStatus::Accepted => parsed += 1,
            VerificationStatus::Inferred => inferred += 1,
            VerificationStatus::ReviewRequired => review_required += 1,
            VerificationStatus::Rejected => rejected += 1,
            VerificationStatus::Superseded => {}
        }
    }
    graph.quality.files_total = graph.files.len();
    graph.quality.files_parsed = graph.files.len();
    graph.quality.files_unparsed = 0;
    graph.quality.edges_parsed = parsed;
    graph.quality.edges_inferred = inferred;
    graph.quality.edges_review_required = review_required;
    graph.quality.edges_rejected = rejected;
    graph.quality.issues_count = graph.issues.len();
    graph.quality.coverage_note =
        format!("AI-First 清洗归一化：识别 {task_count} 个任务（模型：{model_name}）");
}

#[cfg(any(feature = "ai", test))]
pub(super) fn build_graph_from_normalized_tasks(
    inputs: &[LineageInputFile],
    tasks: &[NormalizedLineageTaskView],
    model_name: &str,
) -> LineageGraph {
    use dbcanon_core::lineage::builder::GraphBuilder;
    use dbcanon_core::lineage::{
        ConfidenceLevel, EvidenceRef, EvidenceType, FieldOrigin, LineageEdge as CoreLineageEdge,
        NodeKind, RelationType, TransformType, VerificationStatus,
    };
    use std::collections::HashSet;

    let mut virtual_sql_inputs = Vec::new();
    for (idx, task) in tasks.iter().enumerate() {
        let Some(raw_sql) = task.cleaned_sql.as_deref() else {
            continue;
        };
        let trimmed = raw_sql.trim();
        if trimmed.is_empty() {
            continue;
        }
        let target_table = task.target_table.trim();
        let sql = if !target_table.is_empty()
            && !is_forbidden_csv_node_ref(target_table)
            && sql_needs_insert_wrapper(trimmed)
        {
            let body = trimmed.trim_end_matches(';');
            format!("INSERT INTO {target_table}\n{body};")
        } else {
            trimmed.to_string()
        };
        let slug_source = if !target_table.is_empty() {
            target_table
        } else if !task.task_name.trim().is_empty() {
            task.task_name.trim()
        } else {
            "task"
        };
        let safe_target = sanitize_task_slug(slug_source);
        virtual_sql_inputs.push(LineageInputFile::new(
            format!("ai-cleaned::{idx}_{safe_target}.sql"),
            sql,
        ));
    }

    let mut graph = if !virtual_sql_inputs.is_empty() {
        dbcanon_core::lineage::analyze_files(&virtual_sql_inputs)
    } else {
        let seed_name = inputs
            .first()
            .map(|f| f.name.as_str())
            .unwrap_or("ai_lineage");
        dbcanon_core::lineage::new_draft(seed_name)
    };
    let det_graph = dbcanon_core::lineage::analyze_files(inputs);
    append_missing_file_refs(&mut graph, &det_graph.files);

    let run_id = graph.analysis_run_id.clone();
    let created_at = graph.created_at.clone();

    let mut existing_edge_keys: HashSet<(String, String, Option<String>, Option<String>)> = graph
        .edges
        .iter()
        .map(|edge| {
            edge_match_key(
                &edge.source_node_id,
                &edge.target_node_id,
                edge.source_field_id.as_deref(),
                edge.target_field_id.as_deref(),
            )
        })
        .collect();
    let mut existing_table_pairs: HashSet<(String, String)> = graph
        .edges
        .iter()
        .map(|edge| {
            (
                edge.source_node_id.to_ascii_lowercase(),
                edge.target_node_id.to_ascii_lowercase(),
            )
        })
        .collect();

    let task_evidence_refs: Vec<EvidenceRef> = tasks
        .iter()
        .map(|task| {
            let (file_id, file_version) = resolve_evidence_file_ref(&graph, &task.evidence_file);
            EvidenceRef {
                file_id,
                file_version,
                start_line: 1,
                end_line: 1,
                quote: task.evidence_quote.trim().to_string(),
            }
        })
        .collect();

    let mut builder = GraphBuilder::new(&mut graph, &run_id, &created_at);
    for (task, ev) in tasks.iter().zip(task_evidence_refs.into_iter()) {
        let target_raw = task.target_table.trim();
        if target_raw.is_empty() || is_forbidden_csv_node_ref(target_raw) {
            continue;
        }
        let target_id = builder.ensure_node(
            target_raw,
            parse_target_kind(&task.target_kind),
            Some(ev.clone()),
        );
        let confidence_level = ConfidenceLevel::from_score(task.confidence);
        let inference_reason = non_empty_trimmed(&task.notes);
        let ai_model = Some(model_name.to_string());

        for src_raw in &task.source_tables {
            let src = src_raw.trim();
            if src.is_empty() || is_forbidden_csv_node_ref(src) {
                continue;
            }
            let src_id = builder.ensure_node(src, NodeKind::Table, Some(ev.clone()));
            if src_id == target_id {
                continue;
            }
            let key = edge_match_key(&src_id, &target_id, None, None);
            if !existing_edge_keys.contains(&key) {
                existing_edge_keys.insert(key);
                existing_table_pairs
                    .insert((src_id.to_ascii_lowercase(), target_id.to_ascii_lowercase()));
                builder.push_edge(CoreLineageEdge {
                    source_node_id: src_id,
                    target_node_id: target_id.clone(),
                    source_field_id: None,
                    target_field_id: None,
                    relation_type: RelationType::Read,
                    transform_type: None,
                    expression: None,
                    evidence_type: EvidenceType::AiInference,
                    evidence_refs: vec![ev.clone()],
                    ai_model: ai_model.clone(),
                    verification_status: VerificationStatus::Inferred,
                    inference_reason: inference_reason.clone(),
                    confidence_level,
                    ..CoreLineageEdge::default()
                });
            }
        }

        for mapping in &task.column_mappings {
            let src_raw = mapping.source_table.trim();
            if src_raw.is_empty() || is_forbidden_csv_node_ref(src_raw) {
                continue;
            }
            let src_id = builder.ensure_node(src_raw, NodeKind::Table, Some(ev.clone()));
            let src_col = mapping.source_column.as_deref().and_then(non_empty_trimmed);
            let tgt_col = mapping.target_column.as_deref().and_then(non_empty_trimmed);
            if let Some(ref sc) = src_col {
                builder.add_field(&src_id, sc, None, FieldOrigin::Declared);
            }
            if let Some(ref tc) = tgt_col {
                builder.add_field(&target_id, tc, None, FieldOrigin::Declared);
            }

            if src_id != target_id {
                let table_key = edge_match_key(&src_id, &target_id, None, None);
                if !existing_edge_keys.contains(&table_key) {
                    existing_edge_keys.insert(table_key);
                    existing_table_pairs
                        .insert((src_id.to_ascii_lowercase(), target_id.to_ascii_lowercase()));
                    builder.push_edge(CoreLineageEdge {
                        source_node_id: src_id.clone(),
                        target_node_id: target_id.clone(),
                        relation_type: RelationType::Read,
                        evidence_type: EvidenceType::AiInference,
                        evidence_refs: vec![ev.clone()],
                        ai_model: ai_model.clone(),
                        verification_status: VerificationStatus::Inferred,
                        inference_reason: inference_reason.clone(),
                        confidence_level,
                        ..CoreLineageEdge::default()
                    });
                }
            }

            if src_col.is_none() && tgt_col.is_none() {
                continue;
            }
            let field_key =
                edge_match_key(&src_id, &target_id, src_col.as_deref(), tgt_col.as_deref());
            if existing_edge_keys.contains(&field_key) {
                continue;
            }
            existing_edge_keys.insert(field_key);
            let transform_type = mapping
                .transform_type
                .as_deref()
                .and_then(parse_normalized_transform_type);
            let relation_type = match transform_type {
                Some(TransformType::Aggregate) => RelationType::Aggregate,
                Some(TransformType::Transform) => RelationType::Transform,
                Some(TransformType::Rename) => RelationType::Rename,
                _ => RelationType::FieldMapping,
            };
            builder.push_edge(CoreLineageEdge {
                source_node_id: src_id,
                target_node_id: target_id.clone(),
                source_field_id: src_col,
                target_field_id: tgt_col,
                relation_type,
                transform_type,
                expression: mapping.expression.as_deref().and_then(non_empty_trimmed),
                evidence_type: EvidenceType::AiInference,
                evidence_refs: vec![ev.clone()],
                ai_model: ai_model.clone(),
                verification_status: VerificationStatus::Inferred,
                inference_reason: inference_reason.clone(),
                confidence_level,
                ..CoreLineageEdge::default()
            });
        }
    }

    let kept_det_edges: Vec<&CoreLineageEdge> = det_graph
        .edges
        .iter()
        .filter(|edge| {
            if is_forbidden_csv_node_ref(&edge.source_node_id)
                || is_forbidden_csv_node_ref(&edge.target_node_id)
            {
                return false;
            }
            if edge.source_field_id.is_none() && edge.target_field_id.is_none() {
                let pair = (
                    edge.source_node_id.to_ascii_lowercase(),
                    edge.target_node_id.to_ascii_lowercase(),
                );
                if existing_table_pairs.contains(&pair) {
                    return false;
                }
            }
            let key = edge_match_key(
                &edge.source_node_id,
                &edge.target_node_id,
                edge.source_field_id.as_deref(),
                edge.target_field_id.as_deref(),
            );
            !existing_edge_keys.contains(&key)
        })
        .collect();
    let referenced_det_nodes: HashSet<&str> = kept_det_edges
        .iter()
        .flat_map(|edge| [edge.source_node_id.as_str(), edge.target_node_id.as_str()])
        .collect();
    for node in &det_graph.nodes {
        if is_forbidden_csv_node_ref(&node.id) || is_forbidden_csv_node_ref(&node.name) {
            continue;
        }
        let include_node = if tasks.is_empty() {
            true
        } else {
            referenced_det_nodes.contains(node.id.as_str())
        };
        if !include_node {
            continue;
        }
        let exists = builder.graph().node(&node.id).is_some();
        if exists {
            if let Some(existing_node) = builder.graph_mut().node_mut(&node.id) {
                if existing_node.schema.is_none() {
                    existing_node.schema = node.schema.clone();
                }
                if existing_node.display_name.is_none() {
                    existing_node.display_name = node.display_name.clone();
                }
                if existing_node.description.is_none() {
                    existing_node.description = node.description.clone();
                }
            }
            for field in &node.fields {
                builder.add_field(&node.id, &field.name, field.data_type.clone(), field.origin);
            }
        } else {
            builder.graph_mut().nodes.push(node.clone());
        }
    }
    for edge in kept_det_edges {
        let key = edge_match_key(
            &edge.source_node_id,
            &edge.target_node_id,
            edge.source_field_id.as_deref(),
            edge.target_field_id.as_deref(),
        );
        if existing_edge_keys.insert(key) {
            builder.push_edge(edge.clone());
        }
    }

    graph.nodes.retain(|node| {
        !is_forbidden_csv_node_ref(&node.id) && !is_forbidden_csv_node_ref(&node.name)
    });
    graph.edges.retain(|edge| {
        !is_forbidden_csv_node_ref(&edge.source_node_id)
            && !is_forbidden_csv_node_ref(&edge.target_node_id)
    });

    recompute_quality_report(&mut graph, model_name, tasks.len());
    graph
}

#[cfg(feature = "ai")]
fn clipped_digest_with_limit(digest: String, limit: usize) -> String {
    if digest.chars().count() <= limit {
        return digest;
    }
    let mut clipped: String = digest.chars().take(limit).collect();
    clipped.push_str("\n[digest truncated]\n");
    clipped
}

#[cfg(feature = "ai")]
fn clipped_digest(digest: String) -> String {
    clipped_digest_with_limit(digest, AI_DIGEST_MAX_CHARS)
}

#[cfg(any(feature = "ai", test))]
fn split_text_by_lines(text: &str, max_chars: usize) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut current_len = 0usize;
    for line in text.lines() {
        let line_len = line.chars().count() + 1;
        if !current.is_empty() && current_len + line_len > max_chars {
            chunks.push(current);
            current = String::new();
            current_len = 0;
        }
        if line_len > max_chars {
            let clipped: String = line.chars().take(max_chars).collect();
            chunks.push(clipped);
            continue;
        }
        current.push_str(line);
        current.push('\n');
        current_len += line_len;
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

#[cfg(any(feature = "ai", test))]
fn is_decorative_separator_line(trimmed: &str) -> bool {
    let body = if let Some(rest) = trimmed.strip_prefix("--") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("/*") {
        rest.strip_suffix("*/").unwrap_or(rest)
    } else if let Some(rest) = trimmed.strip_prefix('#') {
        rest
    } else if let Some(rest) = trimmed.strip_prefix('*') {
        rest.strip_suffix("*/").unwrap_or(rest)
    } else {
        return false;
    };
    let mut decor_count = 0usize;
    for ch in body.chars() {
        match ch {
            '-' | '*' | '=' | '_' | '#' => decor_count += 1,
            ' ' | '\t' => {}
            _ => return false,
        }
    }
    decor_count >= 3
}

#[cfg(any(feature = "ai", test))]
pub(crate) fn compact_script_for_ai_batch(text: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut blank_run = 0usize;
    for line in text.lines() {
        let trimmed_end = line.trim_end();
        let trimmed = trimmed_end.trim();
        if trimmed.is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !out.is_empty() {
                out.push("");
            }
            continue;
        }
        if is_decorative_separator_line(trimmed) {
            continue;
        }
        blank_run = 0;
        out.push(trimmed_end);
    }
    while out.last().is_some_and(|line| line.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

#[cfg(any(feature = "ai", test))]
fn strip_part_suffix(name: &str) -> &str {
    let trimmed = name.trim();
    let Some(without_end) = trimmed.strip_suffix(']') else {
        return trimmed;
    };
    let Some((prefix, tail)) = without_end.rsplit_once(" [part ") else {
        return trimmed;
    };
    let Some((a, b)) = tail.split_once('/') else {
        return trimmed;
    };
    if !a.is_empty()
        && !b.is_empty()
        && a.chars().all(|c| c.is_ascii_digit())
        && b.chars().all(|c| c.is_ascii_digit())
    {
        prefix.trim()
    } else {
        trimmed
    }
}

#[cfg(any(feature = "ai", test))]
pub(crate) fn merge_normalized_tasks(
    tasks: Vec<NormalizedLineageTaskView>,
) -> Vec<NormalizedLineageTaskView> {
    let mut merged: Vec<NormalizedLineageTaskView> = Vec::new();
    let mut index_by_key: std::collections::HashMap<(String, String), usize> =
        std::collections::HashMap::new();

    for task in tasks {
        let target_norm = task.target_table.trim().to_ascii_lowercase();
        let name_norm = strip_part_suffix(&task.task_name).to_ascii_lowercase();
        if target_norm.is_empty() && name_norm.is_empty() {
            merged.push(task);
            continue;
        }
        let key = (target_norm, name_norm);
        if let Some(&idx) = index_by_key.get(&key) {
            let slot = &mut merged[idx];
            if slot.target_kind.trim().is_empty() && !task.target_kind.trim().is_empty() {
                slot.target_kind = task.target_kind;
            }
            if slot.evidence_file.trim().is_empty() && !task.evidence_file.trim().is_empty() {
                slot.evidence_file = task.evidence_file;
            }
            if slot.evidence_quote.trim().is_empty() && !task.evidence_quote.trim().is_empty() {
                slot.evidence_quote = task.evidence_quote;
            }
            let incoming_sql = task
                .cleaned_sql
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if let Some(inc) = incoming_sql {
                let replace = slot
                    .cleaned_sql
                    .as_deref()
                    .map(str::trim)
                    .is_none_or(|cur| inc.chars().count() > cur.chars().count());
                if replace {
                    slot.cleaned_sql = Some(inc.to_string());
                }
            }
            for src in task.source_tables {
                let s = src.trim();
                if s.is_empty() {
                    continue;
                }
                if !slot
                    .source_tables
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(s))
                {
                    slot.source_tables.push(s.to_string());
                }
            }
            for cm in task.column_mappings {
                let cm_key = (
                    cm.source_table.trim().to_ascii_lowercase(),
                    cm.source_column
                        .as_deref()
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase(),
                    cm.target_column
                        .as_deref()
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase(),
                    cm.transform_type
                        .as_deref()
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase(),
                    cm.expression
                        .as_deref()
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase(),
                );
                let exists = slot.column_mappings.iter().any(|existing| {
                    (
                        existing.source_table.trim().to_ascii_lowercase(),
                        existing
                            .source_column
                            .as_deref()
                            .unwrap_or("")
                            .trim()
                            .to_ascii_lowercase(),
                        existing
                            .target_column
                            .as_deref()
                            .unwrap_or("")
                            .trim()
                            .to_ascii_lowercase(),
                        existing
                            .transform_type
                            .as_deref()
                            .unwrap_or("")
                            .trim()
                            .to_ascii_lowercase(),
                        existing
                            .expression
                            .as_deref()
                            .unwrap_or("")
                            .trim()
                            .to_ascii_lowercase(),
                    ) == cm_key
                });
                if !exists {
                    slot.column_mappings.push(cm);
                }
            }
            match (slot.confidence, task.confidence) {
                (Some(a), Some(b)) => slot.confidence = Some(a.max(b)),
                (None, Some(b)) => slot.confidence = Some(b),
                _ => {}
            }
            let new_note = task.notes.trim();
            if !new_note.is_empty() {
                let mut note_parts: Vec<String> = slot
                    .notes
                    .split('；')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
                for piece in new_note
                    .split('；')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if !note_parts.iter().any(|existing| existing == piece) {
                        note_parts.push(piece.to_string());
                    }
                }
                slot.notes = note_parts.join("；");
            }
        } else {
            let mut normalized = task;
            normalized.task_name = strip_part_suffix(&normalized.task_name).to_string();
            index_by_key.insert(key, merged.len());
            merged.push(normalized);
        }
    }

    merged
}

#[cfg(any(feature = "ai", test))]
pub(crate) fn build_normalize_batches(
    inputs: &[LineageInputFile],
) -> (Vec<Vec<LineageInputFile>>, usize) {
    let mut segments: Vec<LineageInputFile> = Vec::new();
    for input in inputs {
        let compacted = compact_script_for_ai_batch(&input.content);
        if compacted.trim().is_empty() {
            continue;
        }
        if compacted.chars().count() <= NORMALIZE_BATCH_MAX_CHARS {
            segments.push(LineageInputFile::new(input.name.clone(), compacted));
            continue;
        }
        let expanded = dbcanon_core::lineage::expand_input_files(std::slice::from_ref(input));
        let expanded_changed = expanded.len() > 1
            || expanded.first().is_some_and(|item| {
                item.name != input.name || item.content.len() != input.content.len()
            });
        let candidates = if expanded_changed {
            expanded
        } else {
            vec![LineageInputFile::new(input.name.clone(), compacted)]
        };
        for candidate in candidates {
            let candidate_compact = compact_script_for_ai_batch(&candidate.content);
            if candidate_compact.trim().is_empty() {
                continue;
            }
            if candidate_compact.chars().count() <= NORMALIZE_BATCH_MAX_CHARS {
                segments.push(LineageInputFile::new(candidate.name, candidate_compact));
            } else {
                let parts = split_text_by_lines(&candidate_compact, NORMALIZE_BATCH_MAX_CHARS);
                let total = parts.len();
                for (idx, part) in parts.into_iter().enumerate() {
                    segments.push(LineageInputFile::new(
                        format!("{} [part {}/{}]", candidate.name, idx + 1, total),
                        part,
                    ));
                }
            }
        }
    }

    let mut batches: Vec<Vec<LineageInputFile>> = Vec::new();
    let mut current: Vec<LineageInputFile> = Vec::new();
    let mut current_chars = 0usize;
    let total_segments = segments.len();
    let mut packed_segments = 0usize;
    for seg in segments {
        let seg_chars = seg.content.chars().count();
        if !current.is_empty() && current_chars + seg_chars > NORMALIZE_BATCH_MAX_CHARS {
            batches.push(current);
            if batches.len() >= MAX_NORMALIZE_BATCHES {
                return (batches, total_segments.saturating_sub(packed_segments));
            }
            current = Vec::new();
            current_chars = 0;
        }
        current_chars += seg_chars;
        packed_segments += 1;
        current.push(seg);
    }
    if !current.is_empty() && batches.len() < MAX_NORMALIZE_BATCHES {
        batches.push(current);
    }
    (batches, total_segments.saturating_sub(packed_segments))
}

#[cfg(feature = "ai")]
fn dedup_preserve_order(items: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        if seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    out
}

#[cfg(feature = "ai")]
fn fallback_tasks_from_batch(batch_inputs: &[LineageInputFile]) -> Vec<NormalizedLineageTaskView> {
    let expanded = dbcanon_core::lineage::expand_input_files(batch_inputs);
    let parse_inputs = if expanded.is_empty() {
        batch_inputs
    } else {
        expanded.as_slice()
    };
    let graph = dbcanon_core::lineage::analyze_files(parse_inputs);
    let node_names: std::collections::BTreeMap<&str, &str> = graph
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n.name.as_str()))
        .collect();
    let file_names: std::collections::BTreeMap<&str, &str> = graph
        .files
        .iter()
        .map(|f| (f.file_id.as_str(), f.name.as_str()))
        .collect();
    let mut grouped: std::collections::BTreeMap<String, NormalizedLineageTaskView> =
        std::collections::BTreeMap::new();
    for edge in &graph.edges {
        let src_table = node_names
            .get(edge.source_node_id.as_str())
            .copied()
            .unwrap_or(edge.source_node_id.as_str())
            .to_string();
        let dst_table = node_names
            .get(edge.target_node_id.as_str())
            .copied()
            .unwrap_or(edge.target_node_id.as_str())
            .to_string();
        let evidence_file = edge
            .evidence_refs
            .first()
            .and_then(|ev| file_names.get(ev.file_id.as_str()).copied())
            .unwrap_or_default()
            .to_string();
        let evidence_quote = edge
            .evidence_refs
            .first()
            .map(|ev| ev.quote.clone())
            .unwrap_or_default();
        let entry = grouped
            .entry(dst_table.clone())
            .or_insert_with(|| NormalizedLineageTaskView {
                task_name: dst_table.clone(),
                target_table: dst_table.clone(),
                target_kind: "table".to_string(),
                cleaned_sql: None,
                source_tables: Vec::new(),
                column_mappings: Vec::new(),
                evidence_file: evidence_file.clone(),
                evidence_quote: evidence_quote.clone(),
                notes: "静态 AST 回退提取".to_string(),
                confidence: Some(0.6),
            });
        if !entry
            .source_tables
            .iter()
            .any(|s| s.eq_ignore_ascii_case(&src_table))
        {
            entry.source_tables.push(src_table.clone());
        }
        let source_column = edge
            .source_field_id
            .as_deref()
            .and_then(|id| id.rsplit('.').next())
            .map(str::to_string);
        let target_column = edge
            .target_field_id
            .as_deref()
            .and_then(|id| id.rsplit('.').next())
            .map(str::to_string);
        if source_column.is_some() || target_column.is_some() {
            entry.column_mappings.push(NormalizedColumnMappingView {
                source_table: src_table,
                source_column,
                target_column,
                transform_type: edge.transform_type.as_ref().map(|t| format!("{t:?}")),
                expression: edge.expression.clone(),
            });
        }
    }
    grouped.into_values().collect()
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
    #[allow(dead_code)]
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
fn ensure_ai_configured(stored: &AiStoredConfig) -> Result<(), String> {
    let kind = stored.kind.trim();
    if kind.is_empty() || kind.eq_ignore_ascii_case("disabled") {
        return Err("AI 尚未配置，请在「设置 → AI 协作」中连接模型后再试".to_string());
    }
    Ok(())
}

#[cfg(feature = "ai")]
fn truncate_prompt_text(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let marker = "\n[truncated]\n";
    let body_limit = max_chars.saturating_sub(marker.chars().count());
    let mut clipped: String = text.chars().take(body_limit).collect();
    clipped.push_str(marker);
    clipped
}

#[cfg(feature = "ai")]
fn select_ai_files(expanded: &[LineageInputFile], graph: &LineageGraph) -> Vec<LineageInputFile> {
    use std::collections::{HashMap, HashSet};

    let id_to_name: HashMap<&str, &str> = graph
        .files
        .iter()
        .map(|file| (file.file_id.as_str(), file.name.as_str()))
        .collect();
    let name_to_kind: HashMap<&str, dbcanon_core::lineage::FileKind> = graph
        .files
        .iter()
        .map(|file| (file.name.as_str(), file.kind))
        .collect();

    let mut issue_files: HashSet<&str> = HashSet::new();
    let mut priority_issue_files: HashSet<&str> = HashSet::new();
    for issue in &graph.issues {
        if let Some(file_id) = issue.file_id.as_deref() {
            if let Some(name) = id_to_name.get(file_id) {
                issue_files.insert(*name);
                let code = issue.code.to_ascii_lowercase();
                if code.contains("unparsed") || code.contains("dynamic") {
                    priority_issue_files.insert(*name);
                }
            }
        }
    }

    let mut file_ids_with_edges: HashSet<&str> = HashSet::new();
    for edge in &graph.edges {
        for evidence in &edge.evidence_refs {
            file_ids_with_edges.insert(evidence.file_id.as_str());
        }
    }
    let files_with_edges: HashSet<&str> = file_ids_with_edges
        .into_iter()
        .filter_map(|id| id_to_name.get(id).copied())
        .collect();

    let mut ranked: Vec<(u8, usize, &LineageInputFile)> = expanded
        .iter()
        .enumerate()
        .filter(|(_, file)| !file.content.trim().is_empty())
        .map(|(idx, file)| {
            let name = file.name.as_str();
            let is_sql = name_to_kind
                .get(name)
                .copied()
                .is_some_and(|kind| kind == dbcanon_core::lineage::FileKind::Sql)
                || name.to_ascii_lowercase().ends_with(".sql");
            let has_edges = files_with_edges.contains(name);
            let tier = if priority_issue_files.contains(name) {
                0
            } else if issue_files.contains(name) {
                1
            } else if is_sql && !has_edges {
                2
            } else if is_sql {
                3
            } else {
                4
            };
            (tier, idx, file)
        })
        .collect();
    ranked.sort_by_key(|(tier, idx, _)| (*tier, *idx));

    let mut selected = Vec::new();
    let mut used_chars = 0usize;
    for (_, _, file) in ranked {
        if selected.len() >= AI_FILES_MAX_COUNT || used_chars >= AI_FILES_TOTAL_MAX_CHARS {
            break;
        }
        let remaining = AI_FILES_TOTAL_MAX_CHARS - used_chars;
        let limit = AI_SINGLE_FILE_MAX_CHARS.min(remaining);
        if limit < 400 && !selected.is_empty() {
            break;
        }
        let content = truncate_prompt_text(&file.content, limit);
        used_chars += content.chars().count();
        selected.push(LineageInputFile::new(file.name.clone(), content));
    }
    selected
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
pub(super) async fn analyze_with_ai(
    project_root: &str,
    inputs: &[LineageInputFile],
    graph: &mut LineageGraph,
) -> Result<LineageAiOutcome, String> {
    let stored = read_ai_config()?;
    ensure_ai_configured(&stored)?;
    let client = ai_client(&stored)?;
    let model_name = client.identity().model.clone();
    let expanded = dbcanon_core::lineage::expand_input_files(inputs);
    let selected_inputs = select_ai_files(&expanded, graph);
    let files: Vec<dbcanon_ai::lineage::LineageFile> = selected_inputs
        .iter()
        .map(|file| dbcanon_ai::lineage::LineageFile {
            name: file.name.clone(),
            content: file.content.clone(),
        })
        .collect();
    let mut raw_digest = dbcanon_core::lineage::build_ai_digest(&expanded, graph);
    let catalog_snapshot = if !project_root.trim().is_empty() {
        let paths = ProjectPaths::new(project_root.trim());
        let snapshot = paths.annotated_snapshot().ok();
        if let Some(ref snap) = snapshot {
            let gov = paths.load_governance().ok();
            let registry = paths.load_registry().ok();
            let grounding = dbcanon_core::lineage::scale::build_catalog_grounding_digest(
                &expanded,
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
    dbcanon_core::lineage::apply_ai_candidates(&expanded, graph, &candidates, &model_name, true);
    if let Some(ref snap) = catalog_snapshot {
        let _ = dbcanon_core::lineage::scale::verify_graph_against_catalog(graph, snap);
    }
    Ok(LineageAiOutcome {
        prompt_version: analysis.prompt_version,
    })
}

#[cfg(not(feature = "ai"))]
pub(super) async fn analyze_with_ai(
    project_root: &str,
    inputs: &[LineageInputFile],
    graph: &mut LineageGraph,
) -> Result<LineageAiOutcome, String> {
    let _ = (project_root, inputs, graph);
    Err(AI_DISABLED_TEXT.to_string())
}

#[cfg(feature = "ai")]
pub(super) async fn analyze_ai_first<F>(
    project_root: &str,
    inputs: &[LineageInputFile],
    custom_format_hint: &str,
    on_progress: &mut F,
) -> Result<AiFirstOutcome, String>
where
    F: FnMut(LineageProgressEvent) + Send,
{
    let started = std::time::Instant::now();
    let total_files = inputs.len();
    let stored = read_ai_config()?;
    ensure_ai_configured(&stored)?;
    let client = ai_client(&stored)?;
    let model_name = client.identity().model.clone();
    let (batches, dropped_segments) = build_normalize_batches(inputs);
    if batches.is_empty() {
        return Err("输入文件内容为空，无法执行 AI 清洗".to_string());
    }
    let total_batches = batches.len();
    on_progress(LineageProgressEvent {
        phase: "preparing".to_string(),
        current_batch: 0,
        total_batches,
        total_files,
        processed_files: 0,
        cleaned_tasks: 0,
        percent: 5,
        elapsed_ms: started.elapsed().as_millis() as u64,
        message: format!("已准备 {total_files} 个输入文件，共 {total_batches} 批待 AI 清洗"),
    });
    let catalog_snapshot = if !project_root.trim().is_empty() {
        let paths = ProjectPaths::new(project_root.trim());
        paths.annotated_snapshot().ok()
    } else {
        None
    };
    let catalog_digest = if let Some(ref snap) = catalog_snapshot {
        let paths = ProjectPaths::new(project_root.trim());
        let gov = paths.load_governance().ok();
        let registry = paths.load_registry().ok();
        let seed_graph = dbcanon_core::lineage::new_draft("seed");
        let grounding = dbcanon_core::lineage::scale::build_catalog_grounding_digest(
            inputs,
            &seed_graph,
            snap,
            gov.as_ref(),
            registry.as_ref(),
            NORMALIZE_CATALOG_DIGEST_MAX_CHARS,
        );
        clipped_digest_with_limit(grounding, NORMALIZE_CATALOG_DIGEST_MAX_CHARS)
    } else {
        String::new()
    };

    let mut detected_format: Option<String> = None;
    let mut prompt_version = String::new();
    let mut summaries: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut normalized_tasks: Vec<NormalizedLineageTaskView> = Vec::new();
    let mut processed_files = 0usize;
    let mut ai_batch_succeeded = 0usize;
    let mut ai_batch_fallback = 0usize;
    let mut last_error: Option<String> = None;

    for (idx, raw_batch) in batches.into_iter().enumerate() {
        let batch_num = idx + 1;
        let batch_files = raw_batch.len();
        let start_percent = 10 + ((idx * 68) / total_batches) as u8;
        on_progress(LineageProgressEvent {
            phase: "ai_cleaning".to_string(),
            current_batch: batch_num,
            total_batches,
            total_files,
            processed_files,
            cleaned_tasks: normalized_tasks.len(),
            percent: start_percent,
            elapsed_ms: started.elapsed().as_millis() as u64,
            message: format!(
                "AI 清洗第 {batch_num}/{total_batches} 批（已提取 {} 条标准任务）",
                normalized_tasks.len()
            ),
        });
        let ai_batch: Vec<dbcanon_ai::lineage::LineageFile> = raw_batch
            .iter()
            .map(|seg| dbcanon_ai::lineage::LineageFile {
                name: seg.name.clone(),
                content: seg.content.clone(),
            })
            .collect();
        let mut batch_result = None;
        let mut batch_err: Option<String> = None;
        for _attempt in 0..2 {
            let model = client.configured().model();
            let digest_req = catalog_digest.clone();
            let hint_req = custom_format_hint.to_string();
            let req_batch = ai_batch.clone();
            match call_model(LINEAGE_DEADLINE_SECS, async move {
                dbcanon_ai::lineage::normalize_lineage_with_ai(
                    model.as_ref(),
                    &req_batch,
                    &digest_req,
                    &hint_req,
                )
                .await
            })
            .await
            {
                Ok(res) => {
                    batch_result = Some(res);
                    break;
                }
                Err(err) => {
                    batch_err = Some(err);
                }
            }
        }
        if let Some(result) = batch_result {
            ai_batch_succeeded += 1;
            if detected_format.is_none() && !result.detected_format.trim().is_empty() {
                detected_format = Some(result.detected_format.trim().to_string());
            }
            if prompt_version.is_empty() && !result.prompt_version.trim().is_empty() {
                prompt_version = result.prompt_version.trim().to_string();
            }
            if !result.summary.trim().is_empty() {
                summaries.push(result.summary.trim().to_string());
            }
            for w in result.warnings {
                if !w.trim().is_empty() {
                    warnings.push(w.trim().to_string());
                }
            }
            for task in result.tasks {
                normalized_tasks.push(NormalizedLineageTaskView {
                    task_name: task.task_name,
                    target_table: task.target_table,
                    target_kind: task.target_kind,
                    cleaned_sql: task.cleaned_sql,
                    source_tables: task.source_tables,
                    column_mappings: task
                        .column_mappings
                        .into_iter()
                        .map(|m| NormalizedColumnMappingView {
                            source_table: m.source_table,
                            source_column: m.source_column,
                            target_column: m.target_column,
                            transform_type: m.transform_type,
                            expression: m.expression,
                        })
                        .collect(),
                    evidence_file: task.evidence_file,
                    evidence_quote: task.evidence_quote,
                    notes: task.notes,
                    confidence: task.confidence,
                });
            }
        } else {
            ai_batch_fallback += 1;
            let err_text = batch_err.unwrap_or_else(|| "未知错误".to_string());
            last_error = Some(err_text.clone());
            warnings.push(format!(
                "第 {batch_num} 批 AI 清洗失败，已回退静态 AST 解析：{err_text}"
            ));
            normalized_tasks.extend(fallback_tasks_from_batch(&raw_batch));
        }
        processed_files = (processed_files + batch_files).min(total_files);
        let done_percent = 10 + ((batch_num * 68) / total_batches) as u8;
        on_progress(LineageProgressEvent {
            phase: "ai_cleaning".to_string(),
            current_batch: batch_num,
            total_batches,
            total_files,
            processed_files,
            cleaned_tasks: normalized_tasks.len(),
            percent: done_percent,
            elapsed_ms: started.elapsed().as_millis() as u64,
            message: format!(
                "已完成第 {batch_num}/{total_batches} 批（累计提取 {} 条标准任务）",
                normalized_tasks.len()
            ),
        });
    }

    let normalized_tasks = merge_normalized_tasks(normalized_tasks);
    if ai_batch_succeeded == 0 && normalized_tasks.is_empty() {
        return Err(last_error.unwrap_or_else(|| "全部 AI 清洗批次均失败".to_string()));
    }
    if dropped_segments > 0 {
        warnings.push(format!(
            "超出单次 AI 清洗批次上限（{MAX_NORMALIZE_BATCHES} 批），已跳过 {dropped_segments} 个分段，建议分批上传"
        ));
    }
    let summaries = dedup_preserve_order(summaries);
    let warnings = dedup_preserve_order(warnings);

    on_progress(LineageProgressEvent {
        phase: "ast_merging".to_string(),
        current_batch: total_batches,
        total_batches,
        total_files,
        processed_files,
        cleaned_tasks: normalized_tasks.len(),
        percent: 84,
        elapsed_ms: started.elapsed().as_millis() as u64,
        message: "正在基于 AI 清洗结果构建字段级血缘图".to_string(),
    });
    let mut graph = build_graph_from_normalized_tasks(inputs, &normalized_tasks, &model_name);
    if let Some(ref snap) = catalog_snapshot {
        on_progress(LineageProgressEvent {
            phase: "catalog_align".to_string(),
            current_batch: total_batches,
            total_batches,
            total_files,
            processed_files,
            cleaned_tasks: normalized_tasks.len(),
            percent: 93,
            elapsed_ms: started.elapsed().as_millis() as u64,
            message: "正在与库表目录对齐真实表名".to_string(),
        });
        let _ = dbcanon_core::lineage::scale::verify_graph_against_catalog(&mut graph, snap);
    }
    let cleaning_summary = if summaries.is_empty() && warnings.is_empty() {
        None
    } else {
        let mut parts = summaries;
        if !warnings.is_empty() {
            parts.push(format!("提示：{}", warnings.join("；")));
        }
        Some(parts.join("\n"))
    };

    on_progress(LineageProgressEvent {
        phase: "done".to_string(),
        current_batch: total_batches,
        total_batches,
        total_files,
        processed_files: total_files,
        cleaned_tasks: normalized_tasks.len(),
        percent: 100,
        elapsed_ms: started.elapsed().as_millis() as u64,
        message: "血缘清洗与建图完成".to_string(),
    });

    Ok(AiFirstOutcome {
        graph,
        prompt_version,
        detected_format,
        cleaning_summary,
        normalized_tasks,
        ai_batch_total: total_batches,
        ai_batch_succeeded,
        ai_batch_fallback,
        ai_dropped_segments: dropped_segments,
    })
}

#[cfg(not(feature = "ai"))]
pub(super) async fn analyze_ai_first<F>(
    project_root: &str,
    inputs: &[LineageInputFile],
    custom_format_hint: &str,
    on_progress: &mut F,
) -> Result<AiFirstOutcome, String>
where
    F: FnMut(LineageProgressEvent) + Send,
{
    let _ = (project_root, inputs, custom_format_hint, on_progress);
    Err(AI_DISABLED_TEXT.to_string())
}

#[cfg(all(test, feature = "ai"))]
mod tests {
    use super::*;

    #[test]
    fn ensure_ai_configured_does_not_require_lineage_enabled() {
        let configured = AiStoredConfig {
            kind: "openai_compatible".to_string(),
            base_url: Some("http://127.0.0.1:11434/v1".to_string()),
            model: Some("deepseek-r1".to_string()),
            lineage_enabled: false,
        };
        assert!(ensure_ai_configured(&configured).is_ok());

        let disabled = AiStoredConfig::default();
        assert!(ensure_ai_configured(&disabled).is_err());
    }

    #[test]
    fn select_ai_files_prioritizes_issues_and_unparsed_and_bounds_budget() {
        let mut inputs = Vec::new();
        for i in 0..24 {
            inputs.push(LineageInputFile::new(
                format!("batch.csv::task_{i}.sql"),
                format!("SELECT {i} FROM ods_t_{i};"),
            ));
        }
        inputs.push(LineageInputFile::new(
            "batch.csv::huge_issue.sql",
            "SELECT * FROM dynamic_tbl;\n".repeat(400),
        ));
        let mut graph = dbcanon_core::lineage::analyze_files(&inputs);
        let huge_id = graph
            .files
            .iter()
            .find(|f| f.name == "batch.csv::huge_issue.sql")
            .unwrap()
            .file_id
            .clone();
        graph.issues.push(dbcanon_core::lineage::LineageIssue {
            id: "i1".to_string(),
            severity: dbcanon_core::lineage::IssueSeverity::Warning,
            code: "unparsed_statement".to_string(),
            message: "dynamic".to_string(),
            file_id: Some(huge_id),
            line: Some(1),
            edge_id: None,
        });

        let selected = select_ai_files(&inputs, &graph);
        assert!(selected.len() <= AI_FILES_MAX_COUNT);
        assert_eq!(selected[0].name, "batch.csv::huge_issue.sql");
        assert!(selected[0].content.chars().count() <= AI_SINGLE_FILE_MAX_CHARS);
        let total: usize = selected.iter().map(|f| f.content.chars().count()).sum();
        assert!(total <= AI_FILES_TOTAL_MAX_CHARS);
    }
}
