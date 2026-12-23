//! Governance split utilities, conflict marker checks, SQL metadata hints, and dbt manifest reading.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Extracted header metadata tags from SQL comment blocks.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SqlMetadataHints {
    pub owner: Option<String>,
    pub domain: Option<String>,
    pub layer: Option<String>,
}

/// Minimal read-only graph extracted from a dbt manifest.json file.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DbtManifestGraph {
    pub models: Vec<DbtModelNode>,
    pub edges: Vec<(String, String)>,
}

/// A single dbt model entry with description and upstream dependencies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbtModelNode {
    pub unique_id: String,
    pub name: String,
    pub description: Option<String>,
    pub depends_on: Vec<String>,
}

/// Detects Git conflict marker line numbers (1-indexed) before YAML/JSON parsing.
pub fn detect_conflict_markers(content: &str) -> Vec<usize> {
    let mut lines = Vec::new();
    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("<<<<<<<")
            || trimmed.starts_with("=======")
            || trimmed.starts_with(">>>>>>>")
        {
            lines.push(idx + 1);
        }
    }
    lines
}

/// Validates that a security level token is one of L1, L2, L3, or L4.
pub fn validate_security_level(level: &str) -> bool {
    matches!(
        level.trim().to_ascii_uppercase().as_str(),
        "L1" | "L2" | "L3" | "L4"
    )
}

/// Extracts `@owner`, `@domain`, and `@layer` tags from leading SQL comments.
pub fn extract_sql_metadata_hints(sql: &str) -> SqlMetadataHints {
    let mut hints = SqlMetadataHints::default();
    for line in sql.lines().take(60) {
        let t = line.trim();
        let body = if let Some(rest) = t.strip_prefix("--") {
            rest.trim()
        } else if let Some(rest) = t.strip_prefix('*') {
            rest.trim()
        } else if let Some(rest) = t.strip_prefix("/*") {
            rest.trim_end_matches("*/").trim()
        } else {
            continue;
        };
        if let Some(val) = body.strip_prefix("@owner:") {
            let v = val.trim();
            if !v.is_empty() && hints.owner.is_none() {
                hints.owner = Some(v.to_string());
            }
        } else if let Some(val) = body.strip_prefix("@domain:") {
            let v = val.trim();
            if !v.is_empty() && hints.domain.is_none() {
                hints.domain = Some(v.to_string());
            }
        } else if let Some(val) = body.strip_prefix("@layer:") {
            let v = val.trim();
            if !v.is_empty() && hints.layer.is_none() {
                hints.layer = Some(v.to_ascii_uppercase());
            }
        }
    }
    hints
}

#[derive(Debug, Deserialize)]
struct RawDbtManifest {
    #[serde(default)]
    nodes: BTreeMap<String, RawDbtNode>,
}

#[derive(Debug, Deserialize)]
struct RawDbtNode {
    #[serde(default)]
    resource_type: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    depends_on: RawDbtDependsOn,
}

#[derive(Debug, Default, Deserialize)]
struct RawDbtDependsOn {
    #[serde(default)]
    nodes: Vec<String>,
}

/// Parses a dbt `manifest.json` string into read-only model nodes and dependency edges.
pub fn parse_dbt_manifest_json(content: &str) -> Result<DbtManifestGraph, String> {
    let raw: RawDbtManifest =
        serde_json::from_str(content).map_err(|err| format!("Invalid dbt manifest JSON: {err}"))?;
    let mut models = Vec::new();
    let mut edges = Vec::new();
    for (uid, node) in raw.nodes {
        if node.resource_type != "model" && node.resource_type != "seed" {
            continue;
        }
        let desc = node.description.filter(|s| !s.trim().is_empty());
        for upstream in &node.depends_on.nodes {
            edges.push((upstream.clone(), uid.clone()));
        }
        models.push(DbtModelNode {
            unique_id: uid,
            name: node.name,
            description: desc,
            depends_on: node.depends_on.nodes,
        });
    }
    models.sort_by(|a, b| a.unique_id.cmp(&b.unique_id));
    edges.sort();
    Ok(DbtManifestGraph { models, edges })
}

/// A single actor's claim for a table column used for semantic conflict detection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldClaim {
    pub target: String,
    pub actor: String,
    pub field: String,
    pub value: String,
}

/// Detected semantic conflict where multiple actors disagree on the same column attribute.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticConflict {
    pub target: String,
    pub field: String,
    pub values: Vec<(String, String)>,
}

/// Downstream blast radius computed from directed lineage edges.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BlastRadiusReport {
    pub root: String,
    pub impacted_nodes: Vec<String>,
    pub max_depth: usize,
}

/// Summary metrics rendered into a PR comment Markdown table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GatePrSummary {
    pub source_comment_pct: f64,
    pub effective_meaning_pct: f64,
    pub unconfirmed_masking: usize,
    pub conflicts: usize,
    pub stale_rules: usize,
}

/// Plans deterministic per-table YAML split paths sorted lexicographically.
pub fn plan_governance_split_paths(tables: &[&str]) -> BTreeMap<String, String> {
    let mut plan = BTreeMap::new();
    for raw in tables {
        let cleaned = raw.trim().to_ascii_lowercase();
        if cleaned.is_empty() {
            continue;
        }
        let file_name = cleaned.replace('.', "__").replace(['/', '\\', ' '], "_");
        plan.insert(cleaned, format!("governance/tables/{file_name}.yaml"));
    }
    plan
}

/// Detects contradictory claims across actors for identical `(target, field)` pairs.
pub fn detect_semantic_conflicts(claims: &[FieldClaim]) -> Vec<SemanticConflict> {
    let mut grouped: BTreeMap<(String, String), BTreeMap<String, String>> = BTreeMap::new();
    for claim in claims {
        let key = (
            claim.target.trim().to_ascii_lowercase(),
            claim.field.trim().to_ascii_lowercase(),
        );
        grouped.entry(key).or_default().insert(
            claim.actor.trim().to_string(),
            claim.value.trim().to_string(),
        );
    }
    let mut conflicts = Vec::new();
    for ((target, field), by_actor) in grouped {
        let mut distinct: Vec<String> = by_actor.values().cloned().collect();
        distinct.sort();
        distinct.dedup();
        if distinct.len() > 1 {
            let values = by_actor.into_iter().collect();
            conflicts.push(SemanticConflict {
                target,
                field,
                values,
            });
        }
    }
    conflicts
}

/// Computes reachable downstream nodes and max hop depth from a changed source node.
pub fn compute_blast_radius(edges: &[(String, String)], changed_node: &str) -> BlastRadiusReport {
    use std::collections::{BTreeSet, VecDeque};
    let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (src, dst) in edges {
        adj.entry(src.to_ascii_lowercase())
            .or_default()
            .push(dst.to_ascii_lowercase());
    }
    let root = changed_node.to_ascii_lowercase();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    seen.insert(root.clone());
    let mut queue: VecDeque<(String, usize)> = VecDeque::new();
    queue.push_back((root.clone(), 0));
    let mut impacted: Vec<String> = Vec::new();
    let mut max_depth = 0usize;
    while let Some((cur, depth)) = queue.pop_front() {
        if let Some(nexts) = adj.get(&cur) {
            for nxt in nexts {
                if seen.insert(nxt.clone()) {
                    let next_depth = depth + 1;
                    if next_depth > max_depth {
                        max_depth = next_depth;
                    }
                    impacted.push(nxt.clone());
                    queue.push_back((nxt.clone(), next_depth));
                }
            }
        }
    }
    impacted.sort();
    BlastRadiusReport {
        root,
        impacted_nodes: impacted,
        max_depth,
    }
}

/// Renders a compact Markdown table suitable for automated PR comments.
pub fn format_pr_gate_markdown(summary: &GatePrSummary) -> String {
    format!(
        "| Metric | Value |\n| --- | ---: |\n| Source DB Comment Coverage | {:.1}% |\n| Effective Meaning Coverage | {:.1}% |\n| Unconfirmed Masking Fields | {} |\n| Semantic Conflicts | {} |\n| Stale Rules | {} |\n",
        summary.source_comment_pct,
        summary.effective_meaning_pct,
        summary.unconfirmed_masking,
        summary.conflicts,
        summary.stale_rules,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conflict_markers_are_detected_with_line_numbers() {
        let yaml = "tables:\n<<<<<<< HEAD\n  a: 1\n=======\n  a: 2\n>>>>>>> feature\n";
        assert_eq!(detect_conflict_markers(yaml), vec![2, 4, 6]);
    }

    #[test]
    fn security_level_validation_accepts_l1_to_l4_only() {
        assert!(validate_security_level("L1"));
        assert!(validate_security_level("l3"));
        assert!(!validate_security_level("L5"));
        assert!(!validate_security_level(""));
    }

    #[test]
    fn sql_metadata_hints_extract_owner_domain_layer() {
        let sql = "-- @owner: alice\n-- @domain: trade\n-- @layer: dwd\nSELECT * FROM ods_ord;";
        let hints = extract_sql_metadata_hints(sql);
        assert_eq!(hints.owner.as_deref(), Some("alice"));
        assert_eq!(hints.domain.as_deref(), Some("trade"));
        assert_eq!(hints.layer.as_deref(), Some("DWD"));
    }

    #[test]
    fn dbt_manifest_extracts_models_and_edges() {
        let raw = r#"{
          "nodes": {
            "model.shop.stg_orders": {
              "resource_type": "model",
              "name": "stg_orders",
              "description": "Staged orders",
              "depends_on": { "nodes": ["source.shop.raw_orders"] }
            },
            "test.shop.not_null": {
              "resource_type": "test",
              "name": "not_null",
              "depends_on": { "nodes": [] }
            }
          }
        }"#;
        let parsed = parse_dbt_manifest_json(raw).unwrap();
        assert_eq!(parsed.models.len(), 1);
        assert_eq!(parsed.models[0].name, "stg_orders");
        assert_eq!(
            parsed.edges,
            vec![(
                "source.shop.raw_orders".to_string(),
                "model.shop.stg_orders".to_string()
            )]
        );
    }

    #[test]
    fn split_paths_are_deterministic() {
        let plan = plan_governance_split_paths(&["public.orders", "dwd.user_ext"]);
        assert_eq!(
            plan.get("public.orders").map(String::as_str),
            Some("governance/tables/public__orders.yaml")
        );
        assert_eq!(
            plan.get("dwd.user_ext").map(String::as_str),
            Some("governance/tables/dwd__user_ext.yaml")
        );
    }

    #[test]
    fn semantic_conflicts_flag_disagreements_across_actors() {
        let claims = vec![
            FieldClaim {
                target: "orders.status".into(),
                actor: "alice".into(),
                field: "meaning".into(),
                value: "支付状态".into(),
            },
            FieldClaim {
                target: "orders.status".into(),
                actor: "bob".into(),
                field: "meaning".into(),
                value: "履约状态".into(),
            },
        ];
        let conflicts = detect_semantic_conflicts(&claims);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].field, "meaning");
    }

    #[test]
    fn blast_radius_walks_downstream_hops() {
        let edges = vec![
            ("ods_ord".into(), "dwd_ord".into()),
            ("dwd_ord".into(), "dws_ord".into()),
        ];
        let report = compute_blast_radius(&edges, "ods_ord");
        assert_eq!(report.impacted_nodes, vec!["dwd_ord", "dws_ord"]);
        assert_eq!(report.max_depth, 2);
    }

    #[test]
    fn pr_gate_markdown_formats_one_decimal_percentages() {
        let md = format_pr_gate_markdown(&GatePrSummary {
            source_comment_pct: 87.6,
            effective_meaning_pct: 92.1,
            unconfirmed_masking: 4,
            conflicts: 1,
            stale_rules: 0,
        });
        assert!(md.contains("87.6%"));
        assert!(md.contains("92.1%"));
    }

    #[test]
    fn blast_radius_handles_cycles_without_looping() {
        let edges = vec![
            ("a".into(), "b".into()),
            ("b".into(), "c".into()),
            ("c".into(), "a".into()),
        ];
        let report = compute_blast_radius(&edges, "a");
        assert_eq!(report.impacted_nodes, vec!["b", "c"]);
        assert_eq!(report.max_depth, 2);
    }

    #[test]
    fn crlf_conflict_markers_and_sql_hints_work() {
        let yaml = "tables:\r\n<<<<<<< HEAD\r\n  x: 1\r\n>>>>>>> branch\r\n";
        assert_eq!(detect_conflict_markers(yaml), vec![2, 4]);
        let sql = "-- @owner: bob\r\n-- @layer: dws\r\nSELECT 1;\r\n";
        let hints = extract_sql_metadata_hints(sql);
        assert_eq!(hints.owner.as_deref(), Some("bob"));
        assert_eq!(hints.layer.as_deref(), Some("DWS"));
    }

    #[test]
    fn same_actor_updating_claim_is_not_a_conflict() {
        let claims = vec![
            FieldClaim {
                target: "t.c".into(),
                actor: "alice".into(),
                field: "owner".into(),
                value: "a".into(),
            },
            FieldClaim {
                target: "t.c".into(),
                actor: "alice".into(),
                field: "owner".into(),
                value: "b".into(),
            },
        ];
        assert!(detect_semantic_conflicts(&claims).is_empty());
    }
}
