//! Warehouse layering governance, lineage architecture audit, scorecard, CODEOWNERS, and semantic governance diffs.

use std::collections::{BTreeMap, BTreeSet};

use dbcanon_types::governance::GovernanceDocument;
use dbcanon_types::standards::{
    BusMatrixCell, GovernanceScorecard, GovernanceSemanticChange, GovernanceSemanticDiff,
    LayerHealthRow, LayerSpec, LayersDocument, ModelCheckReport, ModelFinding, OwnersDocument,
    ScoreDimension, StandardLintReport, StandardsBundle, TableModelRole, WarehouseAuditReport,
    STANDARDS_SCHEMA_VERSION,
};
use dbcanon_types::Catalog;

use crate::modeling::classify_table_role;

pub const RULE_NAMING_TEMPLATE_MISMATCH: &str = "naming_template_mismatch";
const MAX_SAFE_HOP_DEPTH: usize = 6;

/// Returns the default 5-layer warehouse architecture (`ODS` -> `DWD`/`DIM` -> `DWS` -> `ADS`).
pub fn default_layers_document() -> LayersDocument {
    LayersDocument {
        schema_version: STANDARDS_SCHEMA_VERSION.to_string(),
        naming_template: Some("{layer}_{domain}_{entity}_{freq}".to_string()),
        layers: vec![
            LayerSpec {
                code: "ODS".to_string(),
                name: "操作数据层".to_string(),
                prefixes: vec!["ods_".to_string(), "raw_".to_string(), "stg_".to_string()],
                order: 1,
                allowed_upstream: vec![],
                ttl_days: Some(365),
            },
            LayerSpec {
                code: "DWD".to_string(),
                name: "明细数据层".to_string(),
                prefixes: vec!["dwd_".to_string(), "fact_".to_string()],
                order: 2,
                allowed_upstream: vec!["ODS".to_string(), "DIM".to_string()],
                ttl_days: Some(730),
            },
            LayerSpec {
                code: "DIM".to_string(),
                name: "维度数据层".to_string(),
                prefixes: vec!["dim_".to_string()],
                order: 2,
                allowed_upstream: vec!["ODS".to_string(), "DWD".to_string()],
                ttl_days: None,
            },
            LayerSpec {
                code: "DWS".to_string(),
                name: "汇总数据层".to_string(),
                prefixes: vec!["dws_".to_string()],
                order: 3,
                allowed_upstream: vec!["DWD".to_string(), "DIM".to_string()],
                ttl_days: Some(730),
            },
            LayerSpec {
                code: "ADS".to_string(),
                name: "应用数据层".to_string(),
                prefixes: vec!["ads_".to_string(), "rpt_".to_string(), "dm_".to_string()],
                order: 4,
                allowed_upstream: vec!["DWS".to_string(), "DWD".to_string(), "DIM".to_string()],
                ttl_days: Some(365),
            },
        ],
        domains: vec![],
    }
}

/// Resolves the warehouse layer code for `table_name` using configured prefix rules.
pub fn resolve_layer(table_name: &str, layers: &LayersDocument) -> Option<String> {
    let bare = bare_lower(table_name);
    let mut best: Option<(usize, &str)> = None;
    for layer in &layers.layers {
        for prefix in &layer.prefixes {
            let p = prefix.trim().to_ascii_lowercase();
            if !p.is_empty()
                && bare.starts_with(&p)
                && best.map(|(len, _)| p.len() > len).unwrap_or(true)
            {
                best = Some((p.len(), layer.code.as_str()));
            }
        }
    }
    best.map(|(_, code)| code.to_string())
}

/// Resolves the subject domain code for `table_name`, stripping a recognized layer prefix first.
pub fn resolve_domain(table_name: &str, layers: &LayersDocument) -> Option<String> {
    let bare = bare_lower(table_name);
    let stripped = strip_layer_prefix(&bare, layers);
    let mut best: Option<(usize, &str)> = None;
    for domain in &layers.domains {
        for prefix in &domain.prefixes {
            let p = prefix.trim().to_ascii_lowercase();
            if !p.is_empty()
                && (stripped.starts_with(&p) || bare.starts_with(&p))
                && best.map(|(len, _)| p.len() > len).unwrap_or(true)
            {
                best = Some((p.len(), domain.code.as_str()));
            }
        }
    }
    best.map(|(_, code)| code.to_string())
}

/// Validates `table_name` against the `{layer}_{domain}_{entity}_{freq}` naming template.
pub fn check_naming_template(table_name: &str, layers: &LayersDocument) -> Option<ModelFinding> {
    let template = layers.naming_template.as_deref()?.trim();
    if template.is_empty() {
        return None;
    }
    let bare = bare_lower(table_name);
    let parts: Vec<&str> = bare.split('_').filter(|p| !p.is_empty()).collect();
    let expected_parts = template.split('_').count().max(3);
    let has_layer = resolve_layer(&bare, layers).is_some();
    let known_freqs = [
        "di", "df", "hi", "hf", "mi", "mf", "inc", "full", "rt", "snap",
    ];
    let has_freq = parts.last().is_some_and(|last| known_freqs.contains(last));

    if has_layer && parts.len() >= expected_parts && (has_freq || !template.contains("{freq}")) {
        return None;
    }
    let suggested_layer = resolve_layer(&bare, layers)
        .unwrap_or_else(|| "dwd".to_string())
        .to_ascii_lowercase();
    let suggested_domain = resolve_domain(&bare, layers)
        .unwrap_or_else(|| "common".to_string())
        .to_ascii_lowercase();
    let entity = strip_layer_prefix(&bare, layers);
    let suggestion = if has_freq {
        format!("{suggested_layer}_{suggested_domain}_{entity}")
    } else {
        format!("{suggested_layer}_{suggested_domain}_{entity}_di")
    };
    Some(ModelFinding {
        severity: "info".to_string(),
        rule_code: RULE_NAMING_TEMPLATE_MISMATCH.to_string(),
        table: table_name.to_string(),
        column: None,
        message: format!("Table '{table_name}' does not match naming template '{template}'"),
        suggestion: Some(suggestion),
    })
}

/// Audits warehouse layers, cross-layer/cycle dependencies, orphan tables, hop depth, and bus matrix.
pub fn audit_warehouse(
    catalog: &Catalog,
    lineage_edges: &[(String, String)],
    bundle: &StandardsBundle,
    _governance: &GovernanceDocument,
    annotations: Option<&BTreeMap<(String, String), String>>,
) -> WarehouseAuditReport {
    let default_layers = default_layers_document();
    let layers = if bundle.layers.layers.is_empty() {
        &default_layers
    } else {
        &bundle.layers
    };
    let layer_spec_map: BTreeMap<String, &LayerSpec> = layers
        .layers
        .iter()
        .map(|l| (l.code.to_ascii_uppercase(), l))
        .collect();

    let mut table_layer: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut layer_tables: BTreeMap<String, usize> = BTreeMap::new();
    let mut layer_cols: BTreeMap<String, usize> = BTreeMap::new();
    let mut layer_commented_cols: BTreeMap<String, usize> = BTreeMap::new();
    let mut layer_violations_count: BTreeMap<String, usize> = BTreeMap::new();
    let mut unlayered_tables = Vec::new();
    let mut naming_issues = Vec::new();

    for spec in &layers.layers {
        layer_tables
            .entry(spec.code.to_ascii_uppercase())
            .or_insert(0);
    }

    for table in &catalog.tables {
        let resolved = resolve_layer(&table.name, layers).map(|l| l.to_ascii_uppercase());
        table_layer.insert(table.name.to_ascii_lowercase(), resolved.clone());
        match resolved {
            Some(ref code) => {
                *layer_tables.entry(code.clone()).or_insert(0) += 1;
                *layer_cols.entry(code.clone()).or_insert(0) += table.columns.len();
                let commented = table
                    .columns
                    .iter()
                    .filter(|c| {
                        has_comment(&table.name, &c.name, c.comment.as_deref(), annotations)
                    })
                    .count();
                *layer_commented_cols.entry(code.clone()).or_insert(0) += commented;
            }
            None => unlayered_tables.push(table.name.clone()),
        }
        if let Some(issue) = check_naming_template(&table.name, layers) {
            naming_issues.push(issue);
        }
    }

    let mut layer_violations = Vec::new();
    let mut outgoing: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut incoming: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for (raw_from, raw_to) in lineage_edges {
        let from_low = raw_from.trim().to_ascii_lowercase();
        let to_low = raw_to.trim().to_ascii_lowercase();
        if from_low.is_empty() || to_low.is_empty() || from_low == to_low {
            continue;
        }
        outgoing
            .entry(from_low.clone())
            .or_default()
            .insert(to_low.clone());
        incoming
            .entry(to_low.clone())
            .or_default()
            .insert(from_low.clone());

        let up_layer = table_layer
            .get(&from_low)
            .cloned()
            .flatten()
            .or_else(|| resolve_layer(&from_low, layers).map(|l| l.to_ascii_uppercase()));
        let down_layer = table_layer
            .get(&to_low)
            .cloned()
            .flatten()
            .or_else(|| resolve_layer(&to_low, layers).map(|l| l.to_ascii_uppercase()));

        if let (Some(up), Some(down)) = (up_layer, down_layer) {
            if up != down {
                if let (Some(up_spec), Some(down_spec)) =
                    (layer_spec_map.get(&up), layer_spec_map.get(&down))
                {
                    let allowed_set: BTreeSet<String> = down_spec
                        .allowed_upstream
                        .iter()
                        .map(|s| s.to_ascii_uppercase())
                        .collect();
                    let violates_order = up_spec.order > down_spec.order;
                    let violates_allowlist = !allowed_set.is_empty() && !allowed_set.contains(&up);
                    if violates_order || violates_allowlist {
                        let reason = if violates_order {
                            "reverse layer dependency"
                        } else {
                            "disallowed skip/cross-layer dependency"
                        };
                        layer_violations
                            .push(format!("{raw_from} ({up}) -> {raw_to} ({down}): {reason}"));
                        *layer_violations_count.entry(down).or_insert(0) += 1;
                    }
                }
            }
        }
    }

    let cycle_paths = detect_cycles(&outgoing);
    let max_hop_depth = compute_max_hop_depth(&outgoing);
    let hop_depth_risk = max_hop_depth > MAX_SAFE_HOP_DEPTH;

    let mut orphan_tables = Vec::new();
    for table in &catalog.tables {
        let low = table.name.to_ascii_lowercase();
        let layer = table_layer.get(&low).cloned().flatten();
        let is_ads = layer.as_deref() == Some("ADS");
        let has_downstream = outgoing.get(&low).is_some_and(|s| !s.is_empty());
        let has_upstream = incoming.get(&low).is_some_and(|s| !s.is_empty());
        if !is_ads && layer.is_some() && has_upstream && !has_downstream {
            orphan_tables.push(table.name.clone());
        }
    }

    let mut layer_health: Vec<LayerHealthRow> = layers
        .layers
        .iter()
        .map(|spec| {
            let code = spec.code.to_ascii_uppercase();
            let col_count = layer_cols.get(&code).copied().unwrap_or(0);
            let commented = layer_commented_cols.get(&code).copied().unwrap_or(0);
            let comment_rate_pct = if col_count == 0 {
                100.0
            } else {
                round_pct((commented as f64 / col_count as f64) * 100.0)
            };
            LayerHealthRow {
                layer: code.clone(),
                table_count: layer_tables.get(&code).copied().unwrap_or(0),
                column_count: col_count,
                comment_rate_pct,
                violation_count: layer_violations_count.get(&code).copied().unwrap_or(0),
            }
        })
        .collect();
    layer_health.sort_by_key(|row| {
        layer_spec_map
            .get(&row.layer)
            .map(|s| s.order)
            .unwrap_or(u32::MAX)
    });

    let bus_matrix = build_bus_matrix(catalog, bundle);

    WarehouseAuditReport {
        layer_health,
        layer_violations,
        cycle_paths,
        orphan_tables,
        naming_issues,
        max_hop_depth,
        hop_depth_risk,
        bus_matrix,
        unlayered_tables,
    }
}

fn build_bus_matrix(catalog: &Catalog, bundle: &StandardsBundle) -> Vec<BusMatrixCell> {
    let mut facts = Vec::new();
    let mut dims = Vec::new();
    for table in &catalog.tables {
        match classify_table_role(table, &bundle.relations).role {
            TableModelRole::FactTxn | TableModelRole::FactSnapshot => facts.push(table),
            TableModelRole::Dim | TableModelRole::DimScd2 => dims.push(table),
            _ => {}
        }
    }
    let mut cells = Vec::new();
    for fact in &facts {
        let fact_cols: BTreeMap<String, &str> = fact
            .columns
            .iter()
            .map(|c| (c.name.to_ascii_lowercase(), c.name.as_str()))
            .collect();
        for dim in &dims {
            let dim_pks: Vec<String> = dim
                .columns
                .iter()
                .filter(|c| c.primary_key)
                .map(|c| c.name.to_ascii_lowercase())
                .collect();
            let bare_dim = bare_lower(&dim.name);
            let stem = bare_dim.strip_prefix("dim_").unwrap_or(&bare_dim);
            let expected_fk = format!("{stem}_id");
            let via = dim_pks
                .iter()
                .find(|pk| *pk != "id" && fact_cols.contains_key(*pk))
                .and_then(|pk| fact_cols.get(pk).copied())
                .or_else(|| fact_cols.get(&expected_fk).copied())
                .map(str::to_string);
            cells.push(BusMatrixCell {
                process_or_fact: fact.name.clone(),
                dimension: dim.name.clone(),
                linked: via.is_some(),
                via_column: via,
            });
        }
    }
    cells
}

fn detect_cycles(outgoing: &BTreeMap<String, BTreeSet<String>>) -> Vec<Vec<String>> {
    let mut visited = BTreeSet::new();
    let mut stack = Vec::new();
    let mut in_stack = BTreeSet::new();
    let mut cycles = Vec::new();

    for node in outgoing.keys() {
        if !visited.contains(node) {
            dfs_cycle(
                node,
                outgoing,
                &mut visited,
                &mut stack,
                &mut in_stack,
                &mut cycles,
            );
        }
    }
    cycles
}

fn dfs_cycle(
    node: &str,
    outgoing: &BTreeMap<String, BTreeSet<String>>,
    visited: &mut BTreeSet<String>,
    stack: &mut Vec<String>,
    in_stack: &mut BTreeSet<String>,
    cycles: &mut Vec<Vec<String>>,
) {
    visited.insert(node.to_string());
    stack.push(node.to_string());
    in_stack.insert(node.to_string());
    if let Some(neighbors) = outgoing.get(node) {
        for next in neighbors {
            if in_stack.contains(next) {
                if let Some(pos) = stack.iter().position(|n| n == next) {
                    let mut cycle = stack[pos..].to_vec();
                    cycle.push(next.clone());
                    if cycles.len() < 20 {
                        cycles.push(cycle);
                    }
                }
            } else if !visited.contains(next) {
                dfs_cycle(next, outgoing, visited, stack, in_stack, cycles);
            }
        }
    }
    stack.pop();
    in_stack.remove(node);
}

fn compute_max_hop_depth(outgoing: &BTreeMap<String, BTreeSet<String>>) -> usize {
    let mut memo: BTreeMap<String, usize> = BTreeMap::new();
    let mut active = BTreeSet::new();
    let mut max_depth = 0usize;
    for node in outgoing.keys() {
        let d = dfs_depth(node, outgoing, &mut memo, &mut active);
        if d > max_depth {
            max_depth = d;
        }
    }
    max_depth
}

fn dfs_depth(
    node: &str,
    outgoing: &BTreeMap<String, BTreeSet<String>>,
    memo: &mut BTreeMap<String, usize>,
    active: &mut BTreeSet<String>,
) -> usize {
    if let Some(&cached) = memo.get(node) {
        return cached;
    }
    if !active.insert(node.to_string()) {
        return 0;
    }
    let mut best = 0usize;
    if let Some(neighbors) = outgoing.get(node) {
        for next in neighbors {
            let d = 1 + dfs_depth(next, outgoing, memo, active);
            if d > best {
                best = d;
            }
        }
    }
    active.remove(node);
    memo.insert(node.to_string(), best);
    best
}

/// Computes a 6-dimension weighted governance scorecard (0-100 each plus total).
pub fn compute_governance_scorecard(
    catalog: &Catalog,
    lint_report: &StandardLintReport,
    model_report: &ModelCheckReport,
    warehouse_report: &WarehouseAuditReport,
    governance: &GovernanceDocument,
    lineage_edges: &[(String, String)],
    annotations: Option<&BTreeMap<(String, String), String>>,
) -> GovernanceScorecard {
    let total_tables = catalog.tables.len();
    let total_cols: usize = catalog.tables.iter().map(|t| t.columns.len()).sum();
    let commented_cols: usize = catalog
        .tables
        .iter()
        .flat_map(|t| t.columns.iter().map(move |c| (t, c)))
        .filter(|(t, c)| has_comment(&t.name, &c.name, c.comment.as_deref(), annotations))
        .count();
    let doc_score = if total_cols == 0 {
        100.0
    } else {
        round_pct((commented_cols as f64 / total_cols as f64) * 100.0)
    };

    let standard_score = round_pct(
        (lint_report.field_score_pct * 0.4)
            + (lint_report.root_compliance_pct * 0.2)
            + (lint_report.codeset_match_pct * 0.2)
            + (lint_report.metric_valid_pct * 0.2),
    );

    let security_reviewed = catalog
        .tables
        .iter()
        .filter(|t| {
            governance
                .tables
                .get(&t.name)
                .is_some_and(|g| g.security_level.is_some())
        })
        .count();
    let security_score = if total_tables == 0 {
        100.0
    } else {
        round_pct((security_reviewed as f64 / total_tables as f64) * 100.0)
    };

    let violation_penalty = (warehouse_report.layer_violations.len() * 5
        + warehouse_report.cycle_paths.len() * 10) as f64;
    let model_score = round_pct((model_report.health_score_pct - violation_penalty).max(0.0));

    let mut lineage_nodes: BTreeSet<String> = BTreeSet::new();
    for (from, to) in lineage_edges {
        lineage_nodes.insert(from.trim().to_ascii_lowercase());
        lineage_nodes.insert(to.trim().to_ascii_lowercase());
    }
    let covered_tables = catalog
        .tables
        .iter()
        .filter(|t| lineage_nodes.contains(&t.name.to_ascii_lowercase()))
        .count();
    let lineage_score = if total_tables == 0 {
        100.0
    } else {
        round_pct((covered_tables as f64 / total_tables as f64) * 100.0)
    };

    let owned_tables = catalog
        .tables
        .iter()
        .filter(|t| {
            governance
                .tables
                .get(&t.name)
                .and_then(|g| g.owner.as_deref())
                .is_some_and(|o| !o.trim().is_empty())
        })
        .count();
    let owner_score = if total_tables == 0 {
        100.0
    } else {
        round_pct((owned_tables as f64 / total_tables as f64) * 100.0)
    };

    let dimensions = vec![
        ScoreDimension {
            key: "documentation".to_string(),
            label: "文档完整性".to_string(),
            score: doc_score,
            weight: 0.2,
            detail: format!("{commented_cols}/{total_cols} columns documented"),
        },
        ScoreDimension {
            key: "standards".to_string(),
            label: "标准合规率".to_string(),
            score: standard_score,
            weight: 0.2,
            detail: format!(
                "field {:.1}%, root {:.1}%, codeset {:.1}%, metric {:.1}%",
                lint_report.field_score_pct,
                lint_report.root_compliance_pct,
                lint_report.codeset_match_pct,
                lint_report.metric_valid_pct
            ),
        },
        ScoreDimension {
            key: "security".to_string(),
            label: "安全审阅率".to_string(),
            score: security_score,
            weight: 0.2,
            detail: format!("{security_reviewed}/{total_tables} tables classified"),
        },
        ScoreDimension {
            key: "modeling".to_string(),
            label: "建模健康度".to_string(),
            score: model_score,
            weight: 0.15,
            detail: format!(
                "model {:.1}%, {} layer violations, {} cycles",
                model_report.health_score_pct,
                warehouse_report.layer_violations.len(),
                warehouse_report.cycle_paths.len()
            ),
        },
        ScoreDimension {
            key: "lineage".to_string(),
            label: "血缘覆盖率".to_string(),
            score: lineage_score,
            weight: 0.1,
            detail: format!("{covered_tables}/{total_tables} tables in lineage graph"),
        },
        ScoreDimension {
            key: "ownership".to_string(),
            label: "责任人明确率".to_string(),
            score: owner_score,
            weight: 0.15,
            detail: format!("{owned_tables}/{total_tables} tables with owner"),
        },
    ];
    let total = round_pct(dimensions.iter().map(|d| d.score * d.weight).sum::<f64>());
    GovernanceScorecard { dimensions, total }
}

/// Renders a GitHub/GitLab CODEOWNERS file mapping governance contracts to responsible groups.
pub fn render_codeowners(
    owners: &OwnersDocument,
    layers: &LayersDocument,
    split_mode: bool,
) -> String {
    let group_handles: BTreeMap<String, Vec<String>> = owners
        .groups
        .iter()
        .map(|g| (g.id.to_ascii_lowercase(), g.handles.clone()))
        .collect();
    let mut lines = vec!["# Generated by dbcanon".to_string(), String::new()];
    if let Some(first_group) = owners.groups.first() {
        if !first_group.handles.is_empty() {
            lines.push(format!(".dbcanon/ {}", first_group.handles.join(" ")));
        }
    }
    if split_mode {
        for domain in &layers.domains {
            let handles = domain
                .owner
                .as_deref()
                .and_then(|o| group_handles.get(&o.to_ascii_lowercase()))
                .filter(|h| !h.is_empty())
                .map(|h| h.join(" "))
                .or_else(|| {
                    owners
                        .groups
                        .iter()
                        .find(|g| {
                            g.domains
                                .iter()
                                .any(|d| d.eq_ignore_ascii_case(&domain.code))
                        })
                        .filter(|g| !g.handles.is_empty())
                        .map(|g| g.handles.join(" "))
                });
            if let Some(h) = handles {
                lines.push(format!(".dbcanon/governance/{}/ {h}", domain.code));
                lines.push(format!(".dbcanon/governance/*_{}_*.yaml {h}", domain.code));
            }
        }
    } else {
        for group in &owners.groups {
            if !group.handles.is_empty() {
                lines.push(format!("# {}: {}", group.name, group.domains.join(", ")));
                lines.push(format!(
                    ".dbcanon/governance.yaml {}",
                    group.handles.join(" ")
                ));
            }
        }
    }
    lines.push(String::new());
    lines.join("\n")
}

/// Computes a business-semantic diff between two `GovernanceDocument` versions.
pub fn diff_governance_semantic(
    base: &GovernanceDocument,
    head: &GovernanceDocument,
) -> GovernanceSemanticDiff {
    let mut changes = Vec::new();
    let all_tables: BTreeSet<String> = base
        .tables
        .keys()
        .chain(head.tables.keys())
        .cloned()
        .collect();

    for table in all_tables {
        match (base.tables.get(&table), head.tables.get(&table)) {
            (None, Some(h)) => {
                changes.push(GovernanceSemanticChange {
                    kind: "table_added".to_string(),
                    table: table.clone(),
                    column: None,
                    before: None,
                    after: h.security_level.map(|s| s.as_str().to_string()),
                    summary: format!("新增表治理条目 '{table}'"),
                });
            }
            (Some(b), None) => {
                changes.push(GovernanceSemanticChange {
                    kind: "table_removed".to_string(),
                    table: table.clone(),
                    column: None,
                    before: b.security_level.map(|s| s.as_str().to_string()),
                    after: None,
                    summary: format!("移除表治理条目 '{table}'"),
                });
            }
            (Some(b), Some(h)) => {
                if b.security_level != h.security_level {
                    let kind = match (b.security_level, h.security_level) {
                        (Some(old), Some(new)) if new > old => "security_upgraded",
                        (Some(old), Some(new)) if new < old => "security_downgraded",
                        _ => "security_changed",
                    };
                    let before = b.security_level.map(|s| s.as_str().to_string());
                    let after = h.security_level.map(|s| s.as_str().to_string());
                    changes.push(GovernanceSemanticChange {
                        kind: kind.to_string(),
                        table: table.clone(),
                        column: None,
                        before: before.clone(),
                        after: after.clone(),
                        summary: format!(
                            "表 '{table}' 密级变更: {} -> {}",
                            before.as_deref().unwrap_or("未分级"),
                            after.as_deref().unwrap_or("未分级")
                        ),
                    });
                }
                if b.owner != h.owner {
                    changes.push(GovernanceSemanticChange {
                        kind: "owner_changed".to_string(),
                        table: table.clone(),
                        column: None,
                        before: b.owner.clone(),
                        after: h.owner.clone(),
                        summary: format!(
                            "表 '{table}' 责任人变更: {} -> {}",
                            b.owner.as_deref().unwrap_or("无"),
                            h.owner.as_deref().unwrap_or("无")
                        ),
                    });
                }
                if b.domain != h.domain {
                    changes.push(GovernanceSemanticChange {
                        kind: "domain_changed".to_string(),
                        table: table.clone(),
                        column: None,
                        before: b.domain.clone(),
                        after: h.domain.clone(),
                        summary: format!(
                            "表 '{table}' 主题域变更: {} -> {}",
                            b.domain.as_deref().unwrap_or("无"),
                            h.domain.as_deref().unwrap_or("无")
                        ),
                    });
                }
                let all_cols: BTreeSet<String> =
                    b.columns.keys().chain(h.columns.keys()).cloned().collect();
                for col in all_cols {
                    let bc = b.columns.get(&col);
                    let hc = h.columns.get(&col);
                    let b_lvl = bc.and_then(|c| c.security_level);
                    let h_lvl = hc.and_then(|c| c.security_level);
                    if b_lvl != h_lvl {
                        let kind = match (b_lvl, h_lvl) {
                            (Some(old), Some(new)) if new > old => "column_security_upgraded",
                            (Some(old), Some(new)) if new < old => "column_security_downgraded",
                            _ => "column_security_changed",
                        };
                        changes.push(GovernanceSemanticChange {
                            kind: kind.to_string(),
                            table: table.clone(),
                            column: Some(col.clone()),
                            before: b_lvl.map(|s| s.as_str().to_string()),
                            after: h_lvl.map(|s| s.as_str().to_string()),
                            summary: format!(
                                "列 '{table}.{col}' 密级变更: {} -> {}",
                                b_lvl.map(|s| s.as_str()).unwrap_or("未分级"),
                                h_lvl.map(|s| s.as_str()).unwrap_or("未分级")
                            ),
                        });
                    }
                    let b_pii = bc.and_then(|c| c.pii_state);
                    let h_pii = hc.and_then(|c| c.pii_state);
                    if b_pii != h_pii {
                        changes.push(GovernanceSemanticChange {
                            kind: "pii_state_changed".to_string(),
                            table: table.clone(),
                            column: Some(col.clone()),
                            before: b_pii.map(|s| s.as_str().to_string()),
                            after: h_pii.map(|s| s.as_str().to_string()),
                            summary: format!(
                                "列 '{table}.{col}' PII 状态变更: {} -> {}",
                                b_pii.map(|s| s.as_str()).unwrap_or("未标记"),
                                h_pii.map(|s| s.as_str()).unwrap_or("未标记")
                            ),
                        });
                    }
                }
            }
            (None, None) => {}
        }
    }

    let has_changes = !changes.is_empty();
    GovernanceSemanticDiff {
        changes,
        has_changes,
    }
}

/// Renders a `GovernanceSemanticDiff` into a PR-ready Markdown report.
pub fn render_governance_semantic_diff_markdown(diff: &GovernanceSemanticDiff) -> String {
    if !diff.has_changes {
        return "## 治理契约变更摘要\n\n无业务语义变更。\n".to_string();
    }
    let mut lines = vec![
        "## 治理契约变更摘要".to_string(),
        String::new(),
        "| 类型 | 表 | 字段 | 变更前 | 变更后 | 说明 |".to_string(),
        "| --- | --- | --- | --- | --- | --- |".to_string(),
    ];
    for c in &diff.changes {
        lines.push(format!(
            "| {} | {} | {} | {} | {} | {} |",
            c.kind,
            c.table,
            c.column.as_deref().unwrap_or("-"),
            c.before.as_deref().unwrap_or("-"),
            c.after.as_deref().unwrap_or("-"),
            c.summary
        ));
    }
    lines.push(String::new());
    lines.join("\n")
}

fn bare_lower(name: &str) -> String {
    name.trim()
        .to_ascii_lowercase()
        .rsplit('.')
        .next()
        .unwrap_or(name)
        .to_string()
}

fn strip_layer_prefix<'a>(bare: &'a str, layers: &LayersDocument) -> &'a str {
    for layer in &layers.layers {
        for prefix in &layer.prefixes {
            let p = prefix.trim().to_ascii_lowercase();
            if !p.is_empty() && bare.starts_with(&p) {
                return &bare[p.len()..];
            }
        }
    }
    bare
}

fn has_comment(
    table: &str,
    col: &str,
    comment: Option<&str>,
    annotations: Option<&BTreeMap<(String, String), String>>,
) -> bool {
    if comment.is_some_and(|c| !c.trim().is_empty()) {
        return true;
    }
    annotations.is_some_and(|map| {
        map.get(&(table.to_string(), col.to_string()))
            .or_else(|| map.get(&(table.to_ascii_lowercase(), col.to_ascii_lowercase())))
            .is_some_and(|v| !v.trim().is_empty())
    })
}

fn round_pct(value: f64) -> f64 {
    (value.clamp(0.0, 100.0) * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::governance::{ColumnGovernance, PiiState, SecurityLevel, TableGovernance};
    use dbcanon_types::standards::{OwnerGroup, SubjectDomain};
    use dbcanon_types::{ColumnMeta, ForeignKeys, TableMeta};

    fn make_table(name: &str, cols: Vec<(&str, &str, bool, Option<&str>)>) -> TableMeta {
        TableMeta {
            name: name.to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: cols
                .into_iter()
                .map(|(n, dt, pk, c)| ColumnMeta {
                    name: n.to_string(),
                    data_type: dt.to_string(),
                    nullable: !pk,
                    comment: c.map(str::to_string),
                    primary_key: pk,
                    unique: pk,
                    comment_source: None,
                })
                .collect(),
        }
    }

    #[test]
    fn audits_layers_violations_cycles_orphans_and_bus_matrix() {
        let bundle = StandardsBundle {
            layers: default_layers_document(),
            ..Default::default()
        };
        let catalog = Catalog {
            tables: vec![
                make_table(
                    "ods_trd_order_di",
                    vec![("order_id", "bigint", true, Some("订单ID"))],
                ),
                make_table(
                    "dim_user",
                    vec![("user_id", "bigint", true, Some("用户ID"))],
                ),
                make_table(
                    "dwd_trd_order_di",
                    vec![
                        ("order_id", "bigint", true, Some("订单ID")),
                        ("user_id", "bigint", false, Some("用户ID")),
                    ],
                ),
                make_table("dws_trd_order_df", vec![("user_id", "bigint", true, None)]),
                make_table(
                    "ads_trd_kpi_df",
                    vec![("kpi", "decimal(18,2)", false, None)],
                ),
            ],
            foreign_keys: ForeignKeys::default(),
        };
        let edges = vec![
            (
                "ods_trd_order_di".to_string(),
                "dwd_trd_order_di".to_string(),
            ),
            ("ads_trd_kpi_df".to_string(), "dwd_trd_order_di".to_string()),
            (
                "dwd_trd_order_di".to_string(),
                "dws_trd_order_df".to_string(),
            ),
            ("dws_trd_order_df".to_string(), "ads_trd_kpi_df".to_string()),
        ];
        let report = audit_warehouse(
            &catalog,
            &edges,
            &bundle,
            &GovernanceDocument::default(),
            None,
        );
        assert!(!report.layer_violations.is_empty());
        assert!(!report.cycle_paths.is_empty());
        assert!(report
            .bus_matrix
            .iter()
            .any(|c| c.linked && c.dimension == "dim_user"));
    }

    #[test]
    fn computes_scorecard_codeowners_and_semantic_diff() {
        let mut base = GovernanceDocument::default();
        let mut head = GovernanceDocument::default();
        let mut bt = TableGovernance {
            security_level: Some(SecurityLevel::L2),
            owner: Some("team_a".to_string()),
            ..Default::default()
        };
        bt.columns.insert(
            "phone".to_string(),
            ColumnGovernance {
                pii_state: Some(PiiState::Suspected),
                security_level: Some(SecurityLevel::L2),
                ..Default::default()
            },
        );
        let mut ht = TableGovernance {
            security_level: Some(SecurityLevel::L4),
            owner: Some("team_b".to_string()),
            ..Default::default()
        };
        ht.columns.insert(
            "phone".to_string(),
            ColumnGovernance {
                pii_state: Some(PiiState::Confirmed),
                security_level: Some(SecurityLevel::L4),
                ..Default::default()
            },
        );
        base.tables.insert("users".to_string(), bt);
        head.tables.insert("users".to_string(), ht);

        let diff = diff_governance_semantic(&base, &head);
        assert!(diff.has_changes);
        assert!(diff.changes.iter().any(|c| c.kind == "security_upgraded"));
        assert!(diff.changes.iter().any(|c| c.kind == "owner_changed"));
        assert!(diff.changes.iter().any(|c| c.kind == "pii_state_changed"));
        let md = render_governance_semantic_diff_markdown(&diff);
        assert!(md.contains("治理契约变更摘要"));

        let owners = OwnersDocument {
            groups: vec![OwnerGroup {
                id: "data_team".to_string(),
                name: "Data Team".to_string(),
                handles: vec!["@data-team".to_string()],
                domains: vec!["trd".to_string()],
            }],
            ..Default::default()
        };
        let mut layers = default_layers_document();
        layers.domains.push(SubjectDomain {
            code: "trd".to_string(),
            name: "交易域".to_string(),
            prefixes: vec!["trd_".to_string()],
            owner: Some("data_team".to_string()),
        });
        let co = render_codeowners(&owners, &layers, true);
        assert!(co.contains("@data-team"));
        assert!(co.contains(".dbcanon/governance/trd/"));
    }
}
