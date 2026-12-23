//! Bounded column-level blast-radius analysis over a lineage graph.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::lineage::model::{LineageGraph, LineageNode, VerificationStatus};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnImpactNode {
    pub table: String,
    pub column: String,
    pub layer: String,
    pub hops: usize,
    pub path: Vec<String>,
    pub file_name: Option<String>,
    pub line: Option<usize>,
    pub sensitive_propagation: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnImpactReport {
    pub source_table: String,
    pub source_column: String,
    pub max_depth: usize,
    pub impacted: Vec<ColumnImpactNode>,
    pub dws_ads_count: usize,
    pub sensitive_count: usize,
}

#[derive(Debug, Clone)]
struct OutEdge {
    target_table: String,
    target_column: String,
    target_table_lower: String,
    target_column_lower: String,
    file_name: Option<String>,
    line: Option<usize>,
}

struct QueueState {
    table_key: String,
    column_key: String,
    path: Vec<String>,
    sensitive: bool,
}

pub fn trace_column_impact(
    graph: &LineageGraph,
    table: &str,
    column: &str,
    max_depth: usize,
    sensitive_columns: &BTreeSet<(String, String)>,
) -> ColumnImpactReport {
    let source_table = table.trim().to_string();
    let source_column = column.trim().to_string();
    let start_key = (
        source_table.to_ascii_lowercase(),
        source_column.to_ascii_lowercase(),
    );

    let sensitive_lookup: BTreeSet<(String, String)> = sensitive_columns
        .iter()
        .map(|(tbl, col)| {
            (
                tbl.trim().to_ascii_lowercase(),
                col.trim().to_ascii_lowercase(),
            )
        })
        .collect();

    let file_names: BTreeMap<&str, &str> = graph
        .files
        .iter()
        .map(|file| (file.file_id.as_str(), file.name.as_str()))
        .collect();
    let nodes: BTreeMap<&str, &LineageNode> = graph
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();

    let mut adjacency: BTreeMap<(String, String), Vec<OutEdge>> = BTreeMap::new();
    let mut canonical_source = (source_table.clone(), source_column.clone());
    let mut found_canonical_source = false;

    for edge in &graph.edges {
        if matches!(
            edge.verification_status,
            VerificationStatus::Rejected | VerificationStatus::Superseded
        ) {
            continue;
        }
        let (Some(src_field_id), Some(dst_field_id)) = (
            edge.source_field_id.as_deref(),
            edge.target_field_id.as_deref(),
        ) else {
            continue;
        };
        let (Some(src_node), Some(dst_node)) = (
            nodes.get(edge.source_node_id.as_str()),
            nodes.get(edge.target_node_id.as_str()),
        ) else {
            continue;
        };
        let from_table = src_node.name.trim();
        let to_table = dst_node.name.trim();
        let from_col = resolve_field_name(src_node, src_field_id).trim();
        let to_col = resolve_field_name(dst_node, dst_field_id).trim();
        if from_table.is_empty() || from_col.is_empty() || to_table.is_empty() || to_col.is_empty()
        {
            continue;
        }
        let from_key = (
            from_table.to_ascii_lowercase(),
            from_col.to_ascii_lowercase(),
        );
        let to_key = (to_table.to_ascii_lowercase(), to_col.to_ascii_lowercase());
        if !found_canonical_source && from_key == start_key {
            canonical_source = (from_table.to_string(), from_col.to_string());
            found_canonical_source = true;
        }
        let (file_name, line) = edge
            .evidence_refs
            .first()
            .map(|ev| {
                let name = file_names
                    .get(ev.file_id.as_str())
                    .copied()
                    .map(str::to_string);
                let line = (ev.start_line > 0).then_some(ev.start_line);
                (name, line)
            })
            .unwrap_or((None, None));
        adjacency.entry(from_key).or_default().push(OutEdge {
            target_table: to_table.to_string(),
            target_column: to_col.to_string(),
            target_table_lower: to_key.0,
            target_column_lower: to_key.1,
            file_name,
            line,
        });
    }

    for edges in adjacency.values_mut() {
        edges.sort_by(|left, right| {
            (
                left.target_table_lower.as_str(),
                left.target_column_lower.as_str(),
                left.file_name.as_deref(),
                left.line,
            )
                .cmp(&(
                    right.target_table_lower.as_str(),
                    right.target_column_lower.as_str(),
                    right.file_name.as_deref(),
                    right.line,
                ))
        });
    }

    let source_sensitive = sensitive_lookup.contains(&start_key);
    let mut visited: BTreeSet<(String, String)> = BTreeSet::new();
    visited.insert(start_key.clone());

    let mut queue: VecDeque<QueueState> = VecDeque::new();
    queue.push_back(QueueState {
        table_key: start_key.0,
        column_key: start_key.1,
        path: vec![format!("{}.{}", canonical_source.0, canonical_source.1)],
        sensitive: source_sensitive,
    });

    let mut impacted: Vec<ColumnImpactNode> = Vec::new();
    while let Some(state) = queue.pop_front() {
        let current_hops = state.path.len().saturating_sub(1);
        if current_hops >= max_depth {
            continue;
        }
        let Some(neighbors) = adjacency.get(&(state.table_key, state.column_key)) else {
            continue;
        };
        for edge in neighbors {
            let next_key = (
                edge.target_table_lower.clone(),
                edge.target_column_lower.clone(),
            );
            if !visited.insert(next_key.clone()) {
                continue;
            }
            let mut next_path = state.path.clone();
            next_path.push(format!("{}.{}", edge.target_table, edge.target_column));
            let next_hops = next_path.len().saturating_sub(1);
            let next_sensitive = state.sensitive || sensitive_lookup.contains(&next_key);
            let layer = classify_warehouse_layer(&edge.target_table);
            impacted.push(ColumnImpactNode {
                table: edge.target_table.clone(),
                column: edge.target_column.clone(),
                layer,
                hops: next_hops,
                path: next_path.clone(),
                file_name: edge.file_name.clone(),
                line: edge.line,
                sensitive_propagation: next_sensitive,
            });
            queue.push_back(QueueState {
                table_key: next_key.0,
                column_key: next_key.1,
                path: next_path,
                sensitive: next_sensitive,
            });
        }
    }

    impacted.sort_by(|left, right| {
        (left.hops, left.table.as_str(), left.column.as_str()).cmp(&(
            right.hops,
            right.table.as_str(),
            right.column.as_str(),
        ))
    });

    let dws_ads_count = impacted
        .iter()
        .filter(|node| node.layer == "DWS" || node.layer == "ADS")
        .count();
    let sensitive_count = impacted
        .iter()
        .filter(|node| node.sensitive_propagation)
        .count();

    ColumnImpactReport {
        source_table: canonical_source.0,
        source_column: canonical_source.1,
        max_depth,
        impacted,
        dws_ads_count,
        sensitive_count,
    }
}

fn resolve_field_name<'a>(node: &'a LineageNode, field_id: &'a str) -> &'a str {
    node.fields
        .iter()
        .find(|field| field.id == field_id)
        .map(|field| field.name.as_str())
        .unwrap_or(field_id)
}

fn classify_warehouse_layer(table_name: &str) -> String {
    let lower = table_name.trim().to_ascii_lowercase();
    let bare = lower.rsplit('.').next().unwrap_or(lower.as_str());
    let schema = if lower.contains('.') {
        lower.split('.').next().unwrap_or("")
    } else {
        ""
    };
    if bare.starts_with("ads_") || schema == "ads" {
        "ADS".to_string()
    } else if bare.starts_with("dws_") || schema == "dws" {
        "DWS".to_string()
    } else if bare.starts_with("dwd_") || schema == "dwd" {
        "DWD".to_string()
    } else if bare.starts_with("dim_") || schema == "dim" {
        "DIM".to_string()
    } else if bare.starts_with("ods_") || schema == "ods" {
        "ODS".to_string()
    } else if bare.starts_with("stg_") || schema == "stg" {
        "STG".to_string()
    } else {
        "OTHER".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lineage::model::{EvidenceRef, FileKind, LineageEdge, LineageFileRef};

    fn node(id: &str, name: &str) -> LineageNode {
        LineageNode {
            id: id.to_string(),
            name: name.to_string(),
            ..LineageNode::default()
        }
    }

    fn edge(
        id: &str,
        src_node: &str,
        src_col: &str,
        dst_node: &str,
        dst_col: &str,
        file_id: &str,
        line: usize,
    ) -> LineageEdge {
        LineageEdge {
            id: id.to_string(),
            source_node_id: src_node.to_string(),
            target_node_id: dst_node.to_string(),
            source_field_id: Some(src_col.to_string()),
            target_field_id: Some(dst_col.to_string()),
            evidence_refs: vec![EvidenceRef {
                file_id: file_id.to_string(),
                start_line: line,
                end_line: line,
                ..EvidenceRef::default()
            }],
            verification_status: VerificationStatus::Parsed,
            ..LineageEdge::default()
        }
    }

    #[test]
    fn trace_column_impact_tracks_hops_and_sensitive_propagation() {
        let graph = LineageGraph {
            files: vec![LineageFileRef {
                file_id: "f1".to_string(),
                name: "etl.sql".to_string(),
                sha256: "abc".to_string(),
                chars: 100,
                kind: FileKind::Sql,
                parser: "sql".to_string(),
            }],
            nodes: vec![
                node("n1", "ods_orders"),
                node("n2", "dwd_orders"),
                node("n3", "dws_sales_day"),
                node("n4", "ads_exec_kpi"),
            ],
            edges: vec![
                edge("e1", "n1", "phone", "n2", "buyer_phone", "f1", 12),
                edge("e2", "n2", "buyer_phone", "n3", "contact_phone", "f1", 24),
                edge("e3", "n3", "contact_phone", "n4", "user_phone", "f1", 36),
                edge("e4", "n3", "contact_phone", "n1", "phone", "f1", 40),
            ],
            ..LineageGraph::default()
        };

        let mut sensitive = BTreeSet::new();
        sensitive.insert(("ODS_ORDERS".to_string(), "PHONE".to_string()));

        let report = trace_column_impact(&graph, "ods_orders", "PHONE", 3, &sensitive);
        assert_eq!(report.source_table, "ods_orders");
        assert_eq!(report.source_column, "phone");
        assert_eq!(report.impacted.len(), 3);
        assert_eq!(report.dws_ads_count, 2);
        assert_eq!(report.sensitive_count, 3);

        assert_eq!(report.impacted[0].table, "dwd_orders");
        assert_eq!(report.impacted[0].column, "buyer_phone");
        assert_eq!(report.impacted[0].layer, "DWD");
        assert_eq!(report.impacted[0].hops, 1);
        assert_eq!(report.impacted[0].file_name.as_deref(), Some("etl.sql"));
        assert_eq!(report.impacted[0].line, Some(12));
        assert!(report.impacted[0].sensitive_propagation);
        assert_eq!(
            report.impacted[0].path,
            vec!["ods_orders.phone", "dwd_orders.buyer_phone"]
        );

        assert_eq!(report.impacted[1].table, "dws_sales_day");
        assert_eq!(report.impacted[1].hops, 2);
        assert_eq!(report.impacted[1].layer, "DWS");

        assert_eq!(report.impacted[2].table, "ads_exec_kpi");
        assert_eq!(report.impacted[2].hops, 3);
        assert_eq!(report.impacted[2].layer, "ADS");

        let limited = trace_column_impact(&graph, "ods_orders", "phone", 1, &BTreeSet::new());
        assert_eq!(limited.impacted.len(), 1);
        assert_eq!(limited.dws_ads_count, 0);
        assert_eq!(limited.sensitive_count, 0);
        assert!(!limited.impacted[0].sensitive_propagation);
    }
}
