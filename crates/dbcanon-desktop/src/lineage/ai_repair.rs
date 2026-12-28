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
pub(super) async fn lineage_ai_repair_script_impl(
    input: LineageAiRepairInput,
) -> Result<LineageAiRepairResult, String> {
    let _ = input;
    Err(AI_DISABLED_TEXT.to_string())
}

pub(super) struct LineageAiOutcome {
    pub(super) prompt_version: String,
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
pub(super) async fn analyze_with_ai(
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
pub(super) async fn analyze_with_ai(
    project_root: &str,
    inputs: &[LineageInputFile],
    graph: &mut LineageGraph,
) -> Result<LineageAiOutcome, String> {
    let _ = (project_root, inputs, graph);
    Err(AI_DISABLED_TEXT.to_string())
}
