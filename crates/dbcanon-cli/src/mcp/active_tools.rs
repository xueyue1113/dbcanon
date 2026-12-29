use dbcanon_core::active_security::propagate_taint;
use dbcanon_core::lineage::model::LineageGraph;
use dbcanon_core::quality_loop::{
    analyze_column_impact, detect_bloat_tables, detect_shadow_copies, load_quality_spec,
    load_retention_spec, recommend_quality_rules,
};
use dbcanon_core::standards::load_standards_bundle;
use dbcanon_sql::column_lineage::{extract_column_lineage, lint_sql_security, ColumnEdge};
use dbcanon_sql::dialect::SqlDialect;
use serde_json::{json, Map, Value};

use crate::active_cmd::{collect_sensitive_seeds, trace_edges_for_column, TraceDirection};

use super::handlers::{optional_positive_int_arg, optional_string_arg, required_string_arg};
use super::protocol::{jsonrpc_error, tool_result_ok, ERR_INVALID_PARAMS};
use super::*;

fn parse_optional_dialect(raw: Option<String>) -> SqlDialect {
    raw.as_deref()
        .and_then(|s| SqlDialect::from_name(s).ok())
        .unwrap_or(SqlDialect::Generic)
}

fn parse_trace_direction(raw: Option<String>) -> TraceDirection {
    match raw
        .as_deref()
        .map(str::trim)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("up") | Some("upstream") => TraceDirection::Up,
        Some("down") | Some("downstream") => TraceDirection::Down,
        _ => TraceDirection::Both,
    }
}

fn lineage_graphs_to_column_edges(graphs: &[LineageGraph]) -> Vec<ColumnEdge> {
    let mut edges = Vec::new();
    for graph in graphs {
        let node_names: std::collections::BTreeMap<&str, &str> = graph
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.name.as_str()))
            .collect();
        let field_names: std::collections::BTreeMap<(&str, &str), &str> = graph
            .nodes
            .iter()
            .flat_map(|n| {
                n.fields
                    .iter()
                    .map(move |f| ((n.id.as_str(), f.id.as_str()), f.name.as_str()))
            })
            .collect();
        for edge in &graph.edges {
            let (Some(src_fid), Some(dst_fid)) = (
                edge.source_field_id.as_deref(),
                edge.target_field_id.as_deref(),
            ) else {
                continue;
            };
            let source_table = node_names
                .get(edge.source_node_id.as_str())
                .copied()
                .unwrap_or(edge.source_node_id.as_str())
                .to_string();
            let target_table = node_names
                .get(edge.target_node_id.as_str())
                .copied()
                .unwrap_or(edge.target_node_id.as_str())
                .to_string();
            let source_column = field_names
                .get(&(edge.source_node_id.as_str(), src_fid))
                .copied()
                .unwrap_or(src_fid)
                .to_string();
            let target_column = field_names
                .get(&(edge.target_node_id.as_str(), dst_fid))
                .copied()
                .unwrap_or(dst_fid)
                .to_string();
            edges.push(ColumnEdge {
                source_table,
                source_column,
                target_table,
                target_column,
                expression: edge
                    .expression
                    .clone()
                    .or_else(|| edge.source_expression.clone())
                    .unwrap_or_default(),
                is_sanitized: false,
                sanitizer: None,
            });
        }
    }
    edges
}

impl<'a> McpServer<'a> {
    pub(super) fn call_trace_column_lineage(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let table = match required_string_arg(args, "table") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let column = match required_string_arg(args, "column") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let sql = match optional_string_arg(args, "sql") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let direction_raw = match optional_string_arg(args, "direction") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let direction = parse_trace_direction(direction_raw);

        let (edges, warnings) = match sql {
            Some(ref q) => {
                let res = extract_column_lineage(q, SqlDialect::Generic, None);
                (res.edges, res.warnings)
            }
            None => (Vec::new(), Vec::new()),
        };

        let trace = trace_edges_for_column(&edges, &table, &column, direction);
        let payload = json!({
            "table": table,
            "column": column,
            "direction": direction.as_str(),
            "edge_count": edges.len(),
            "warnings": warnings,
            "trace": trace
        });
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_audit_sql_security_risk(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let sql = match required_string_arg(args, "sql") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let dialect_raw = match optional_string_arg(args, "dialect") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let dialect = parse_optional_dialect(dialect_raw);
        let (catalog, _) = self.build_audit_inputs();
        let (sensitive_tables, sensitive_columns, seed_levels) =
            collect_sensitive_seeds(&catalog, &self.context.governance);
        let findings = lint_sql_security(&sql, dialect, &sensitive_tables, &sensitive_columns);
        let lineage = extract_column_lineage(&sql, dialect, None);
        let taint = propagate_taint(&lineage.edges, &seed_levels);

        let payload = json!({
            "finding_count": findings.len(),
            "findings": findings,
            "taint": taint,
            "tables_read": lineage.tables_read,
            "warnings": lineage.warnings
        });
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_analyze_column_impact(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let table = match required_string_arg(args, "table") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let column = match required_string_arg(args, "column") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let (catalog, _) = self.build_audit_inputs();
        let metric_refs: Vec<(String, String)> = self
            .context
            .metrics
            .iter()
            .map(|m| (m.name.clone(), m.expression.clone()))
            .collect();
        let column_edges = lineage_graphs_to_column_edges(&self.context.lineage_graphs);
        let report = analyze_column_impact(&catalog, &column_edges, &table, &column, &metric_refs);
        tool_result_ok(req_id, &report)
    }

    pub(super) fn call_get_table_quality_status(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let table = match required_string_arg(args, "table") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let spec = load_quality_spec(&self.context.root_dir).unwrap_or_default();
        let bundle = load_standards_bundle(&self.context.root_dir).unwrap_or_default();
        let configured_rules = spec
            .tables
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(&table))
            .map(|(_, v)| v.rules.clone())
            .unwrap_or_default();
        let (catalog, _) = self.build_audit_inputs();
        let recommended_rules = catalog
            .tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(&table))
            .map(|t| recommend_quality_rules(t, Some(&bundle.codesets)))
            .unwrap_or_default();

        let payload = json!({
            "table": table,
            "configured_count": configured_rules.len(),
            "recommended_count": recommended_rules.len(),
            "configured_rules": configured_rules,
            "recommended_rules": recommended_rules
        });
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_find_bloat_tables(&self, req_id: Value, args: &Map<String, Value>) -> Value {
        let limit = match optional_positive_int_arg(args, "limit", 200) {
            Ok(v) => v.unwrap_or(50) as usize,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let (catalog, _) = self.build_audit_inputs();
        let retention = load_retention_spec(&self.context.root_dir).ok();
        let mut findings = detect_bloat_tables(&catalog, retention.as_ref());
        let total = findings.len();
        findings.truncate(limit);
        let shadows = detect_shadow_copies(&catalog);

        let payload = json!({
            "total_findings": total,
            "bloat_findings": findings,
            "shadow_copy_groups": shadows
        });
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_lint_ddl_draft(&self, req_id: Value, args: &Map<String, Value>) -> Value {
        let sql = match required_string_arg(args, "sql") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let dialect_raw = match optional_string_arg(args, "dialect") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let dialect = parse_optional_dialect(dialect_raw);
        let (catalog, _) = self.build_audit_inputs();
        let (sensitive_tables, sensitive_columns, _) =
            collect_sensitive_seeds(&catalog, &self.context.governance);
        let security_findings =
            lint_sql_security(&sql, dialect, &sensitive_tables, &sensitive_columns);
        let lineage = extract_column_lineage(&sql, dialect, None);

        let payload = json!({
            "security_findings": security_findings,
            "lineage_edges": lineage.edges,
            "tables_read": lineage.tables_read,
            "warnings": lineage.warnings
        });
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_resolve_metric_sql(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let metric_name = match required_string_arg(args, "metric_name") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let needle = metric_name.trim().to_ascii_lowercase();
        let bundle = load_standards_bundle(&self.context.root_dir).unwrap_or_default();

        if let Some(m) = bundle.metrics.metrics.iter().find(|m| {
            m.id.to_ascii_lowercase() == needle
                || m.name.to_ascii_lowercase() == needle
                || m.name.to_ascii_lowercase().contains(&needle)
        }) {
            let mut sql = format!("SELECT {}", m.formula_sql);
            if let Some(filter) = m.filter_sql.as_deref().filter(|s| !s.trim().is_empty()) {
                sql.push_str(&format!(" WHERE {filter}"));
            }
            let payload = json!({
                "found": true,
                "source": "standards_metrics",
                "id": m.id,
                "name": m.name,
                "formula_sql": m.formula_sql,
                "filter_sql": m.filter_sql,
                "domain": m.domain,
                "resolved_sql": sql
            });
            return tool_result_ok(req_id, &payload);
        }

        if let Some(m) = self.context.metrics.iter().find(|m| {
            m.id.to_ascii_lowercase() == needle
                || m.name.to_ascii_lowercase() == needle
                || m.name.to_ascii_lowercase().contains(&needle)
        }) {
            let payload = json!({
                "found": true,
                "source": "registry_metrics",
                "id": m.id,
                "name": m.name,
                "formula_sql": m.expression,
                "definition": m.definition,
                "resolved_sql": format!("SELECT {}", m.expression)
            });
            return tool_result_ok(req_id, &payload);
        }

        let payload = json!({
            "found": false,
            "metric_name": metric_name,
            "resolved_sql": Value::Null
        });
        tool_result_ok(req_id, &payload)
    }
}
