use std::collections::{BTreeMap, BTreeSet, VecDeque};

use dbcanon_core::lineage::scale::{extract_ego_lineage, EgoDirection, EgoLineageOptions};
use dbcanon_core::lineage::LineageGraph;
use dbcanon_types::changeset::{ChangeSet, DownstreamImpact};
use dbcanon_types::governance::GovernanceDocument;
use dbcanon_types::{Issue, ScanSnapshot};

use crate::archive::ArchiveEntry;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PatrolDelta {
    pub new_keys: Vec<String>,
    pub resolved_keys: Vec<String>,
    pub unchanged_count: usize,
    pub summary: String,
}

pub fn compute_patrol_delta(
    prev_keys: &BTreeSet<String>,
    curr_keys: &BTreeSet<String>,
) -> PatrolDelta {
    let new_keys: Vec<String> = curr_keys.difference(prev_keys).cloned().collect();
    let resolved_keys: Vec<String> = prev_keys.difference(curr_keys).cloned().collect();
    let unchanged_count = curr_keys.intersection(prev_keys).count();
    let summary = if new_keys.is_empty() && resolved_keys.is_empty() {
        format!("no change ({unchanged_count} unchanged)")
    } else {
        format!(
            "+{} new, -{} resolved ({unchanged_count} unchanged)",
            new_keys.len(),
            resolved_keys.len()
        )
    };
    PatrolDelta {
        new_keys,
        resolved_keys,
        unchanged_count,
        summary,
    }
}

pub fn structural_changes(changes: &ChangeSet) -> usize {
    changes.tables_added.len()
        + changes.tables_removed.len()
        + changes.columns_added.len()
        + changes.columns_removed.len()
        + changes.type_changes.len()
        + changes.primary_key_changes.len()
        + changes.unique_key_changes.len()
}

pub fn new_issue_count(previous: Option<&ArchiveEntry>, issues: &[Issue]) -> usize {
    let Some(previous) = previous else {
        return issues.len();
    };
    if previous.issue_ids.is_empty() {
        return issues.len().saturating_sub(previous.issue_count);
    }
    let known: BTreeSet<&str> = previous.issue_ids.iter().map(String::as_str).collect();
    issues
        .iter()
        .filter(|issue| !known.contains(issue.id.as_str()))
        .count()
}

pub fn changed_source_tables(changes: &ChangeSet) -> Vec<String> {
    let mut tables = BTreeSet::new();
    for name in &changes.tables_removed {
        if !name.trim().is_empty() {
            tables.insert(name.trim().to_string());
        }
    }
    for change in &changes.columns_removed {
        if !change.table.trim().is_empty() {
            tables.insert(change.table.trim().to_string());
        }
    }
    for change in &changes.type_changes {
        if !change.table.trim().is_empty() {
            tables.insert(change.table.trim().to_string());
        }
    }
    for change in &changes.comment_changes {
        let cleared = change
            .after
            .as_deref()
            .is_none_or(|value| value.trim().is_empty());
        if cleared && !change.table.trim().is_empty() {
            tables.insert(change.table.trim().to_string());
        }
    }
    tables.into_iter().collect()
}

fn classify_warehouse_layer(table_name: &str) -> Option<&'static str> {
    let lower = table_name.trim().to_ascii_lowercase();
    let bare = lower.rsplit('.').next().unwrap_or(lower.as_str());
    let schema = if lower.contains('.') {
        lower.split('.').next().unwrap_or("")
    } else {
        ""
    };
    if bare.starts_with("ads_") || schema == "ads" {
        return Some("ADS");
    }
    if bare.starts_with("dws_") || schema == "dws" {
        return Some("DWS");
    }
    None
}

pub fn compute_downstream_impact(
    snapshot: &ScanSnapshot,
    changes: Option<&ChangeSet>,
    gov: Option<&GovernanceDocument>,
    saved_graphs: &[LineageGraph],
) -> Vec<DownstreamImpact> {
    let Some(changes) = changes else {
        return Vec::new();
    };
    let source_tables = changed_source_tables(changes);
    if source_tables.is_empty() || saved_graphs.is_empty() {
        return Vec::new();
    }
    let mut best: BTreeMap<(String, String), DownstreamImpact> = BTreeMap::new();
    for source in source_tables {
        let ego = extract_ego_lineage(
            snapshot,
            gov,
            None,
            saved_graphs,
            &EgoLineageOptions {
                focus_table: source.clone(),
                direction: EgoDirection::Downstream,
                max_depth: 5,
                max_nodes: 200,
            },
        );
        let node_names: BTreeMap<&str, &str> = ego
            .graph
            .nodes
            .iter()
            .map(|node| (node.id.as_str(), node.name.as_str()))
            .collect();
        let mut outbound: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for edge in &ego.graph.edges {
            let from = node_names
                .get(edge.source_node_id.as_str())
                .copied()
                .unwrap_or(edge.source_node_id.as_str())
                .to_string();
            let to = node_names
                .get(edge.target_node_id.as_str())
                .copied()
                .unwrap_or(edge.target_node_id.as_str())
                .to_string();
            if from != to {
                outbound.entry(from).or_default().push(to);
            }
        }
        let start = ego.focus_table.clone();
        let mut visited: BTreeSet<String> = BTreeSet::new();
        visited.insert(start.clone());
        let mut queue: VecDeque<Vec<String>> = VecDeque::new();
        queue.push_back(vec![start]);
        while let Some(path) = queue.pop_front() {
            let hops = path.len() - 1;
            if hops >= 5 {
                continue;
            }
            let current = path.last().cloned().unwrap_or_default();
            let Some(neighbors) = outbound.get(&current) else {
                continue;
            };
            for next in neighbors {
                if !visited.insert(next.clone()) {
                    continue;
                }
                let mut next_path = path.clone();
                next_path.push(next.clone());
                let next_hops = next_path.len() - 1;
                if let Some(layer) = classify_warehouse_layer(next) {
                    let key = (source.clone(), next.clone());
                    let replace = best
                        .get(&key)
                        .is_none_or(|existing| next_hops < existing.hops);
                    if replace {
                        best.insert(
                            key,
                            DownstreamImpact {
                                source_table: source.clone(),
                                affected_table: next.clone(),
                                layer: layer.to_string(),
                                hops: next_hops,
                                path: next_path.clone(),
                            },
                        );
                    }
                }
                queue.push_back(next_path);
            }
        }
    }
    let mut impacts: Vec<DownstreamImpact> = best.into_values().collect();
    impacts.sort_by(|left, right| {
        (
            left.hops,
            left.affected_table.as_str(),
            left.source_table.as_str(),
        )
            .cmp(&(
                right.hops,
                right.affected_table.as_str(),
                right.source_table.as_str(),
            ))
    });
    impacts
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{AssetStatus, Catalog, ScanSnapshot};

    fn entry(id: &str, issue_ids: &[&str], issue_count: usize) -> ArchiveEntry {
        ArchiveEntry {
            id: id.to_string(),
            created_at: "2026-12-11T14:15:00Z".to_string(),
            starred: false,
            table_count: 0,
            column_count: 0,
            issue_count,
            issue_ids: issue_ids.iter().map(|value| (*value).to_string()).collect(),
            change_total: 0,
            metrics: None,
            downstream_impact: Vec::new(),
            delta_new_issues: 0,
            delta_resolved_issues: 0,
            delta_summary: None,
        }
    }

    fn issue(id: &str) -> Issue {
        Issue {
            id: id.to_string(),
            kind: "kind".to_string(),
            severity: "low".to_string(),
            evidence: Vec::new(),
            status: AssetStatus::Pending,
            source: None,
        }
    }

    fn changes() -> ChangeSet {
        let snapshot = |columns: &[&str]| ScanSnapshot {
            catalog: Catalog {
                foreign_keys: Default::default(),
                tables: vec![dbcanon_types::TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: columns
                        .iter()
                        .map(|name| dbcanon_types::ColumnMeta {
                            name: (*name).to_string(),
                            data_type: "TEXT".to_string(),
                            nullable: true,
                            comment: None,
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        })
                        .collect(),
                }],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        dbcanon_core::changeset::compare_snapshots(
            &snapshot(&["id"]),
            &snapshot(&["id", "amount"]),
            "a",
            "b",
        )
    }

    #[test]
    fn new_issues_only_count_ids_absent_from_the_previous_entry() {
        let previous = entry("prev", &["a", "b"], 2);
        let current = vec![issue("b"), issue("c"), issue("d")];
        assert_eq!(new_issue_count(Some(&previous), &current), 2);
        assert_eq!(new_issue_count(None, &current), 3);
    }

    #[test]
    fn entries_without_recorded_ids_fall_back_to_the_count_delta() {
        let previous = entry("prev", &[], 5);
        let current = vec![
            issue("a"),
            issue("b"),
            issue("c"),
            issue("d"),
            issue("e"),
            issue("f"),
        ];
        assert_eq!(new_issue_count(Some(&previous), &current), 1);
    }

    #[test]
    fn structural_changes_ignore_comment_only_churn() {
        let set = changes();
        assert_eq!(set.summary.total, 1);
        assert_eq!(structural_changes(&set), 1);
        let empty = ChangeSet::empty("a", "b");
        assert_eq!(structural_changes(&empty), 0);
    }

    #[test]
    fn patrol_drift_calculates_downstream_ads_impact() {
        let make_table =
            |name: &str, cols: &[(&str, &str, Option<&str>)]| dbcanon_types::TableMeta {
                name: name.to_string(),
                kind: "table".to_string(),
                comment: Some("ok".to_string()),
                columns: cols
                    .iter()
                    .map(|(col, dtype, comment)| dbcanon_types::ColumnMeta {
                        name: (*col).to_string(),
                        data_type: (*dtype).to_string(),
                        nullable: true,
                        comment: comment.map(str::to_string),
                        primary_key: false,
                        unique: false,
                        comment_source: None,
                    })
                    .collect(),
            };
        let before = ScanSnapshot {
            catalog: Catalog {
                foreign_keys: Default::default(),
                tables: vec![
                    make_table(
                        "ods_orders",
                        &[
                            ("id", "BIGINT", Some("订单ID")),
                            ("amount", "DECIMAL", Some("金额")),
                        ],
                    ),
                    make_table("dwd_orders", &[("id", "BIGINT", Some("订单ID"))]),
                    make_table("dws_sales_day", &[("amt", "DECIMAL", Some("日销售额"))]),
                    make_table("ads_exec_kpi", &[("gmv", "DECIMAL", Some("GMV"))]),
                ],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let after = ScanSnapshot {
            catalog: Catalog {
                foreign_keys: Default::default(),
                tables: vec![
                    make_table("ods_orders", &[("id", "BIGINT", None)]),
                    make_table("dwd_orders", &[("id", "BIGINT", Some("订单ID"))]),
                    make_table("dws_sales_day", &[("amt", "DECIMAL", Some("日销售额"))]),
                    make_table("ads_exec_kpi", &[("gmv", "DECIMAL", Some("GMV"))]),
                ],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let diff = dbcanon_core::changeset::compare_snapshots(&before, &after, "prev", "curr");
        let sql = "\
INSERT INTO dwd_orders SELECT id, amount FROM ods_orders;
INSERT INTO dws_sales_day SELECT amount FROM dwd_orders;
INSERT INTO ads_exec_kpi SELECT amt FROM dws_sales_day;";
        let graph =
            dbcanon_core::lineage::analyze_files(&[dbcanon_core::lineage::LineageInputFile::new(
                "etl.sql", sql,
            )]);
        let impacts = compute_downstream_impact(&after, Some(&diff), None, &[graph]);
        assert!(
            impacts.iter().any(|item| item.source_table == "ods_orders"
                && item.affected_table == "dws_sales_day"
                && item.layer == "DWS"
                && item.hops == 2),
            "{impacts:?}"
        );
        assert!(
            impacts.iter().any(|item| item.source_table == "ods_orders"
                && item.affected_table == "ads_exec_kpi"
                && item.layer == "ADS"
                && item.hops == 3),
            "{impacts:?}"
        );
        let legacy_json = r#"{
            "id": "20261211T141500Z",
            "created_at": "2026-12-11T14:15:00Z",
            "table_count": 1,
            "column_count": 1,
            "issue_count": 0,
            "change_total": 0
        }"#;
        let parsed: ArchiveEntry = serde_json::from_str(legacy_json).unwrap();
        assert!(parsed.downstream_impact.is_empty());
        assert_eq!(parsed.delta_new_issues, 0);
        assert_eq!(parsed.delta_resolved_issues, 0);
        assert!(parsed.delta_summary.is_none());
    }

    #[test]
    fn patrol_delta_reports_new_and_resolved_counts() {
        let prev: BTreeSet<String> = ["a", "b", "c"].into_iter().map(str::to_string).collect();
        let curr: BTreeSet<String> = ["b", "c", "d", "e"]
            .into_iter()
            .map(str::to_string)
            .collect();
        let delta = compute_patrol_delta(&prev, &curr);
        assert_eq!(delta.new_keys, vec!["d", "e"]);
        assert_eq!(delta.resolved_keys, vec!["a"]);
        assert_eq!(delta.unchanged_count, 2);
        assert_eq!(delta.summary, "+2 new, -1 resolved (2 unchanged)");

        let unchanged = compute_patrol_delta(&curr, &curr);
        assert!(unchanged.new_keys.is_empty());
        assert!(unchanged.resolved_keys.is_empty());
        assert_eq!(unchanged.unchanged_count, 4);
        assert_eq!(unchanged.summary, "no change (4 unchanged)");
    }
}
