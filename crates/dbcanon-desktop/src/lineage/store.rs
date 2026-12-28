use std::path::Path;

use dbcanon_core::lineage::{
    LineageGraph, LineageIndexEntry, LineageReview, LineageReviewAction, LineageStaleInfo,
};

use crate::command_result;

use super::scale::load_saved_graphs_for_scale;
use super::types::*;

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

pub(super) fn lineage_list_impl(
    input: LineageProjectInput,
) -> Result<Vec<LineageIndexEntry>, String> {
    command_result(|| dbcanon_core::lineage::list_graphs(Path::new(&input.project_root)))
}

pub(super) fn lineage_get_impl(input: LineageIdInput) -> Result<LineageGraph, String> {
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

pub(super) fn lineage_search_impl(
    input: LineageSearchInput,
) -> Result<Vec<LineageIndexEntry>, String> {
    command_result(|| {
        dbcanon_core::lineage::search_graphs(Path::new(&input.project_root), &input.query)
    })
}

pub(super) fn lineage_staleness_impl(
    input: LineageProjectInput,
) -> Result<Vec<LineageStaleInfo>, String> {
    command_result(|| dbcanon_core::lineage::staleness(Path::new(&input.project_root)))
}

const MAX_CLEANING_RULES: usize = 50;

fn cleaning_rules_path(project_root: &str) -> std::path::PathBuf {
    Path::new(project_root)
        .join(".dbcanon")
        .join("lineage-cleaning-rules.json")
}

pub(super) fn lineage_cleaning_rules_get_impl(
    input: LineageProjectInput,
) -> Result<LineageCleaningRulesStore, String> {
    let root = input.project_root.trim();
    if root.is_empty() {
        return Ok(LineageCleaningRulesStore::default());
    }
    let path = cleaning_rules_path(root);
    let content = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(LineageCleaningRulesStore::default());
        }
        Err(err) => return Err(format!("读取清洗规则配置失败：{err}")),
    };
    serde_json::from_str::<LineageCleaningRulesStore>(&content)
        .map_err(|err| format!("解析清洗规则配置失败：{err}"))
}

pub(super) fn lineage_cleaning_rules_save_impl(
    input: LineageCleaningRulesSaveInput,
) -> Result<LineageCleaningRulesStore, String> {
    let root = input.project_root.trim();
    if root.is_empty() {
        return Err("project_root 不能为空".to_string());
    }
    let mut seen_ids = std::collections::HashSet::new();
    let mut sanitized_rules = Vec::new();
    for item in input.rules {
        let id = item.id.trim().to_string();
        let name = item.name.trim().to_string();
        let hint = item.hint.trim().to_string();
        let updated_at = item.updated_at.trim().to_string();
        if id.is_empty() || name.is_empty() || hint.is_empty() {
            continue;
        }
        if !seen_ids.insert(id.clone()) {
            continue;
        }
        sanitized_rules.push(LineageCleaningRuleItem {
            id,
            name,
            hint,
            updated_at,
        });
        if sanitized_rules.len() >= MAX_CLEANING_RULES {
            break;
        }
    }
    let active_rule_id = input
        .active_rule_id
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty() && sanitized_rules.iter().any(|rule| rule.id == *id));
    let store = LineageCleaningRulesStore {
        active_rule_id,
        last_hint: input.last_hint.trim().to_string(),
        rules: sanitized_rules,
    };
    command_result(|| {
        let target = cleaning_rules_path(root);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| dbcanon_types::DbCanonError::Io(err.to_string()))?;
        }
        let payload = serde_json::to_string_pretty(&store)
            .map_err(|err| dbcanon_types::DbCanonError::Parse(err.to_string()))?;
        dbcanon_export::write_text_atomic(&target, &payload)?;
        Ok(store)
    })
}

pub(super) fn lineage_export_file_impl(input: LineageExportFileInput) -> Result<String, String> {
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
