use dbcanon_core::modeling::{
    check_models_for_driver, classify_table_role, infer_implicit_relations,
};
use dbcanon_core::standards::{lint_standards, load_standards_bundle};
use dbcanon_core::warehouse::{
    audit_warehouse, compute_governance_scorecard, default_layers_document,
};
use dbcanon_types::standards::RelationStatus;
use serde_json::{json, Map, Value};

use crate::standards_cmd::{collect_lineage_edges, load_project_driver};

use super::handlers::optional_string_arg;
use super::protocol::{jsonrpc_error, tool_result_ok, ERR_INVALID_PARAMS};
use super::*;

impl<'a> McpServer<'a> {
    pub(super) fn call_lookup_glossary_and_metrics(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let query = match optional_string_arg(args, "query") {
            Ok(value) => value.map(|s| s.to_ascii_lowercase()),
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let domain = match optional_string_arg(args, "domain") {
            Ok(value) => value.map(|s| s.to_ascii_lowercase()),
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let bundle = load_standards_bundle(&self.context.root_dir).unwrap_or_default();

        let matches_query = |fields: &[&str]| -> bool {
            let Some(ref q) = query else {
                return true;
            };
            fields.iter().any(|f| f.to_ascii_lowercase().contains(q))
        };
        let matches_domain = |item_domain: Option<&str>| -> bool {
            let Some(ref d) = domain else {
                return true;
            };
            item_domain
                .map(|v| v.to_ascii_lowercase() == *d || v.to_ascii_lowercase().contains(d))
                .unwrap_or(false)
        };

        let roots: Vec<_> = bundle
            .glossary
            .roots
            .iter()
            .filter(|r| {
                domain.is_none() && matches_query(&[&r.root, &r.cn_name, &r.en_name])
                    || (query.is_some()
                        && domain.is_none()
                        && r.forbidden_abbrs.iter().any(|a| {
                            a.to_ascii_lowercase()
                                .contains(query.as_deref().unwrap_or(""))
                        }))
            })
            .collect();

        let terms: Vec<_> = bundle
            .glossary
            .terms
            .iter()
            .filter(|t| {
                matches_domain(t.domain.as_deref())
                    && (matches_query(&[&t.id, &t.cn_name, &t.en_name, &t.abbr, &t.definition])
                        || t.synonyms.iter().any(|s| {
                            query
                                .as_deref()
                                .is_none_or(|q| s.to_ascii_lowercase().contains(q))
                        }))
            })
            .collect();

        let codesets: Vec<_> = bundle
            .codesets
            .codesets
            .iter()
            .filter(|cs| {
                matches_domain(cs.domain.as_deref())
                    && (matches_query(&[&cs.id, &cs.name, &cs.description])
                        || cs.values.iter().any(|v| {
                            query.as_deref().is_none_or(|q| {
                                v.code.to_ascii_lowercase().contains(q)
                                    || v.label.to_ascii_lowercase().contains(q)
                            })
                        }))
            })
            .collect();

        let metrics: Vec<_> = bundle
            .metrics
            .metrics
            .iter()
            .filter(|m| {
                matches_domain(m.domain.as_deref())
                    && (matches_query(&[
                        &m.id,
                        &m.name,
                        &m.formula_sql,
                        m.filter_sql.as_deref().unwrap_or(""),
                        m.process.as_deref().unwrap_or(""),
                        m.period.as_deref().unwrap_or(""),
                    ]) || m.modifiers.iter().any(|md| {
                        query
                            .as_deref()
                            .is_none_or(|q| md.to_ascii_lowercase().contains(q))
                    }))
            })
            .collect();

        let payload = json!({
            "counts": {
                "roots": roots.len(),
                "terms": terms.len(),
                "codesets": codesets.len(),
                "metrics": metrics.len(),
            },
            "roots": roots,
            "terms": terms,
            "codesets": codesets,
            "metrics": metrics,
        });
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_get_warehouse_architecture(
        &self,
        req_id: Value,
        _args: &Map<String, Value>,
    ) -> Value {
        let (catalog, annotations) = self.build_audit_inputs();
        let bundle = load_standards_bundle(&self.context.root_dir).unwrap_or_default();
        let lineage_edges = collect_lineage_edges(&self.context.root_dir);
        let ann_opt = if annotations.is_empty() {
            None
        } else {
            Some(&annotations)
        };
        let audit = audit_warehouse(
            &catalog,
            &lineage_edges,
            &bundle,
            &self.context.governance,
            ann_opt,
        );
        let default_layers = default_layers_document();
        let effective_layers = if bundle.layers.layers.is_empty() {
            &default_layers
        } else {
            &bundle.layers
        };
        let payload = json!({
            "naming_template": effective_layers.naming_template,
            "layers": effective_layers.layers,
            "domains": effective_layers.domains,
            "layer_health": audit.layer_health,
            "bus_matrix": audit.bus_matrix,
            "layer_violations": audit.layer_violations,
            "cycle_paths": audit.cycle_paths,
            "orphan_tables": audit.orphan_tables,
            "naming_issues": audit.naming_issues,
            "unlayered_tables": audit.unlayered_tables,
            "max_hop_depth": audit.max_hop_depth,
            "hop_depth_risk": audit.hop_depth_risk,
        });
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn governance_scorecard_json(&self) -> Value {
        let (catalog, annotations) = self.build_audit_inputs();
        let bundle = load_standards_bundle(&self.context.root_dir).unwrap_or_default();
        let lineage_edges = collect_lineage_edges(&self.context.root_dir);
        let driver = load_project_driver(&self.context.root_dir);
        let ann_opt = if annotations.is_empty() {
            None
        } else {
            Some(&annotations)
        };
        let lint_report = lint_standards(&catalog, ann_opt, &bundle);
        let model_report = check_models_for_driver(&catalog, &bundle, driver);
        let warehouse_report = audit_warehouse(
            &catalog,
            &lineage_edges,
            &bundle,
            &self.context.governance,
            ann_opt,
        );
        let scorecard = compute_governance_scorecard(
            &catalog,
            &lint_report,
            &model_report,
            &warehouse_report,
            &self.context.governance,
            &lineage_edges,
            ann_opt,
        );
        json!({
            "total": scorecard.total,
            "dimensions": scorecard.dimensions,
            "summary": format!(
                "Governance scorecard total: {:.1}/100 across {} dimensions",
                scorecard.total,
                scorecard.dimensions.len()
            ),
        })
    }

    pub(super) fn call_get_governance_scorecard(
        &self,
        req_id: Value,
        _args: &Map<String, Value>,
    ) -> Value {
        let payload = self.governance_scorecard_json();
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn table_modeling_fields(
        &self,
        table_name: &str,
    ) -> (Option<Value>, Vec<String>, Vec<Value>) {
        let (catalog, _annotations) = self.build_audit_inputs();
        let bundle = load_standards_bundle(&self.context.root_dir).unwrap_or_default();
        let model_role = catalog
            .tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(table_name))
            .map(|meta| {
                serde_json::to_value(classify_table_role(meta, &bundle.relations))
                    .unwrap_or(Value::Null)
            });
        let grain_columns = bundle
            .relations
            .grains
            .iter()
            .find(|g| g.table.eq_ignore_ascii_case(table_name))
            .map(|g| g.grain_columns.clone())
            .unwrap_or_default();

        let mut confirmed_relations: Vec<Value> = bundle
            .relations
            .relations
            .iter()
            .filter(|r| {
                r.status == RelationStatus::Confirmed
                    && (r.from_table.eq_ignore_ascii_case(table_name)
                        || r.to_table.eq_ignore_ascii_case(table_name))
            })
            .filter_map(|r| serde_json::to_value(r).ok())
            .collect();

        if confirmed_relations.is_empty() {
            for inferred in infer_implicit_relations(&catalog, &bundle.relations) {
                if inferred.status == Some(RelationStatus::Confirmed)
                    && (inferred.from_table.eq_ignore_ascii_case(table_name)
                        || inferred.to_table.eq_ignore_ascii_case(table_name))
                {
                    if let Ok(val) = serde_json::to_value(inferred) {
                        confirmed_relations.push(val);
                    }
                }
            }
        }
        (model_role, grain_columns, confirmed_relations)
    }
}
