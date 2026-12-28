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
