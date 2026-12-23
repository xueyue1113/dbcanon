use std::collections::{BTreeMap, BTreeSet};

use dbcanon_core::annotations::load_annotations_if_present;
use dbcanon_core::lineage::feedback::{compute_lineage_feedback, TableLineageRole};
use dbcanon_core::lineage::impact::trace_column_impact;
use dbcanon_core::lineage::model::{IssueSeverity, LineageGraph, LineageNode};
use dbcanon_core::project::ANNOTATIONS_FILE;
use dbcanon_types::governance::{GovernanceDocument, PiiState, SecurityLevel};
use serde_json::{json, Map, Value};

use crate::lineage_cmd::{
    collect_lineage_issues, load_project_lineage_graphs, matches_table, query_table_lineage,
    resolve_project_file,
};

use super::handlers::{optional_positive_int_arg, optional_string_arg, required_string_arg};
use super::protocol::{jsonrpc_error, tool_result_ok, ERR_INVALID_PARAMS};
use super::*;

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
    gov: &GovernanceDocument,
    graph: &LineageGraph,
) -> BTreeSet<(String, String)> {
    let mut sensitive = BTreeSet::new();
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
        let node_map: BTreeMap<&str, &LineageNode> = graph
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

impl<'a> McpServer<'a> {
    pub(super) fn call_get_table_lineage(&self, req_id: Value, args: &Map<String, Value>) -> Value {
        let table = match required_string_arg(args, "table") {
            Ok(value) => value,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let direction = match optional_string_arg(args, "direction") {
            Ok(Some(raw)) => {
                let lower = raw.to_ascii_lowercase();
                if !matches!(lower.as_str(), "upstream" | "downstream" | "both") {
                    return jsonrpc_error(
                        req_id,
                        ERR_INVALID_PARAMS,
                        "Invalid params: 'direction' must be upstream, downstream, or both"
                            .to_string(),
                    );
                }
                lower
            }
            Ok(None) => "both".to_string(),
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let depth = match optional_positive_int_arg(args, "depth", 6) {
            Ok(Some(value)) => value as usize,
            Ok(None) => 2,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let graphs = match load_project_lineage_graphs(&self.context.root_dir) {
            Ok(list) => list,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let result = query_table_lineage(
            &graphs,
            &table,
            &direction,
            depth,
            Some(&self.context.governance),
        );
        tool_result_ok(req_id, &result)
    }

    pub(super) fn call_list_lineage_issues(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let severity = match optional_string_arg(args, "severity") {
            Ok(Some(raw)) => match raw.to_ascii_lowercase().as_str() {
                "error" => Some(IssueSeverity::Error),
                "warning" => Some(IssueSeverity::Warning),
                "info" => Some(IssueSeverity::Info),
                _ => {
                    return jsonrpc_error(
                        req_id,
                        ERR_INVALID_PARAMS,
                        "Invalid params: 'severity' must be error, warning, or info".to_string(),
                    );
                }
            },
            Ok(None) => None,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let limit = match optional_positive_int_arg(args, "limit", 500) {
            Ok(Some(value)) => value as usize,
            Ok(None) => 50,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let graphs = match load_project_lineage_graphs(&self.context.root_dir) {
            Ok(list) => list,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let result =
            collect_lineage_issues(&graphs, severity, limit, Some(&self.context.governance));
        tool_result_ok(req_id, &result)
    }

    pub(super) fn call_get_column_impact(&self, req_id: Value, args: &Map<String, Value>) -> Value {
        let table = match required_string_arg(args, "table") {
            Ok(value) => value,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let column = match required_string_arg(args, "column") {
            Ok(value) => value,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let max_depth = match optional_positive_int_arg(args, "max_depth", 6) {
            Ok(Some(value)) => value as usize,
            Ok(None) => 4,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let graphs = match load_project_lineage_graphs(&self.context.root_dir) {
            Ok(list) => list,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let merged = merge_lineage_graphs(&graphs);
        let sensitive_columns = collect_sensitive_columns(&self.context.governance, &merged);
        let report = trace_column_impact(&merged, &table, &column, max_depth, &sensitive_columns);
        let summary = if report.impacted.is_empty() {
            format!(
                "No downstream column impact found for {}.{} within {} hops.",
                report.source_table, report.source_column, report.max_depth
            )
        } else {
            format!(
                "{}.{} impacts {} downstream column(s) within {} hops ({} in DWS/ADS, {} with sensitive propagation).",
                report.source_table,
                report.source_column,
                report.impacted.len(),
                report.max_depth,
                report.dws_ads_count,
                report.sensitive_count
            )
        };
        let mut payload = serde_json::to_value(&report).unwrap_or_else(|_| json!({}));
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("summary".to_string(), Value::String(summary));
        }
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_get_lineage_feedback(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let table_filter = match optional_string_arg(args, "table") {
            Ok(value) => value.map(|s| s.to_ascii_lowercase()),
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let Some(snapshot) = self.context.snapshot.as_ref() else {
            return tool_result_ok(
                req_id,
                &json!({
                    "mode": "unavailable",
                    "reason": "snapshot.json is not present in this MCP context directory",
                }),
            );
        };
        let graphs = match load_project_lineage_graphs(&self.context.root_dir) {
            Ok(list) => list,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let annotations_path = resolve_project_file(&self.context.root_dir, ANNOTATIONS_FILE);
        let annotations = match load_annotations_if_present(&annotations_path) {
            Ok(entries) => entries,
            Err(err) => {
                return jsonrpc_error(
                    req_id,
                    ERR_INVALID_PARAMS,
                    format!("failed to load annotations: {err}"),
                );
            }
        };
        let mut plan = compute_lineage_feedback(
            &graphs,
            snapshot,
            Some(&self.context.governance),
            if annotations.is_empty() {
                None
            } else {
                Some(&annotations)
            },
        );
        if let Some(ref wanted) = table_filter {
            plan.comment_suggestions
                .retain(|item| matches_table(&item.target_table, &item.target_table, wanted));
            plan.sensitivity_suggestions
                .retain(|item| matches_table(&item.target_table, &item.target_table, wanted));
            plan.table_profiles
                .retain(|item| matches_table(&item.table, &item.table, wanted));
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
        tool_result_ok(req_id, &plan)
    }
}
