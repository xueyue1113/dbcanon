use dbcanon_core::active_security::{load_masking_spec, propagate_taint};
use dbcanon_core::collab_scale::{propose_table_model, verify_sql_metric_alignment};
use dbcanon_core::compliance::{
    builtin_compliance_packs, evaluate_compliance_pack, locate_data_subject_columns,
};
use dbcanon_core::federation_ext::{
    audit_oltp_to_ods_parity, load_federation_spec, plan_backfill_dag,
};
use dbcanon_core::standards::load_standards_bundle;
use dbcanon_sql::check_readonly_sql;
use dbcanon_sql::column_lineage::{extract_column_lineage, lint_sql_security};
use dbcanon_sql::dialect::SqlDialect;
use serde_json::{json, Map, Value};

use crate::active_cmd::collect_sensitive_seeds;
use crate::enterprise_cmd::{load_federation_catalogs, load_project_lineage_edges};

use super::handlers::{optional_string_arg, required_string_arg};
use super::protocol::{jsonrpc_error, tool_result_ok, ERR_INVALID_PARAMS};
use super::*;

fn parse_dialect(raw: Option<String>) -> SqlDialect {
    raw.as_deref()
        .and_then(|s| SqlDialect::from_name(s).ok())
        .unwrap_or(SqlDialect::Generic)
}

impl<'a> McpServer<'a> {
    pub(super) fn call_validate_ai_generated_sql(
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
        let dialect = parse_dialect(dialect_raw);
        let (readonly_ok, readonly_error) = match check_readonly_sql(&sql, dialect) {
            Ok(_) => (true, None),
            Err(err) => (false, Some(err.to_string())),
        };
        let (catalog, _) = self.build_audit_inputs();
        let (sensitive_tables, sensitive_columns, seed_levels) =
            collect_sensitive_seeds(&catalog, &self.context.governance);
        let security_findings =
            lint_sql_security(&sql, dialect, &sensitive_tables, &sensitive_columns);
        let lineage = extract_column_lineage(&sql, dialect, None);
        let taint = propagate_taint(&lineage.edges, &seed_levels);
        let bundle = load_standards_bundle(&self.context.root_dir).unwrap_or_default();
        let metric_findings = verify_sql_metric_alignment(&sql, &bundle.metrics);
        let valid = readonly_ok && security_findings.is_empty() && metric_findings.is_empty();

        let payload = json!({
            "valid": valid,
            "readonly_ok": readonly_ok,
            "readonly_error": readonly_error,
            "security_findings": security_findings,
            "taint": taint,
            "metric_findings": metric_findings,
            "tables_read": lineage.tables_read,
            "warnings": lineage.warnings,
        });
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_check_compliance_gap(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let pack_id = match optional_string_arg(args, "pack") {
            Ok(v) => v.unwrap_or_else(|| "pipl".to_string()),
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let Some(pack) = builtin_compliance_packs()
            .into_iter()
            .find(|p| p.id.eq_ignore_ascii_case(pack_id.trim()))
        else {
            return jsonrpc_error(
                req_id,
                ERR_INVALID_PARAMS,
                format!("Unknown compliance pack: {pack_id}"),
            );
        };
        let (catalog, _) = self.build_audit_inputs();
        let masking = load_masking_spec(&self.context.root_dir).ok();
        let report = evaluate_compliance_pack(
            &pack,
            &catalog,
            &self.context.governance,
            masking.as_ref(),
            false,
            false,
        );
        tool_result_ok(req_id, &report)
    }

    pub(super) fn call_locate_data_subject_columns(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let subject_key = match required_string_arg(args, "subject_key") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let (catalog, _) = self.build_audit_inputs();
        let bundle = load_standards_bundle(&self.context.root_dir).unwrap_or_default();
        let report = locate_data_subject_columns(
            &catalog,
            &self.context.governance,
            Some(&bundle.glossary),
            &subject_key,
        );
        tool_result_ok(req_id, &report)
    }

    pub(super) fn call_plan_backfill_dag(&self, req_id: Value, args: &Map<String, Value>) -> Value {
        let table = match required_string_arg(args, "table") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let edges = load_project_lineage_edges(&self.context.root_dir);
        let plan = plan_backfill_dag(&edges, &table);
        tool_result_ok(req_id, &plan)
    }

    pub(super) fn call_audit_oltp_to_ods_parity(
        &self,
        req_id: Value,
        _args: &Map<String, Value>,
    ) -> Value {
        let fed = load_federation_spec(&self.context.root_dir).unwrap_or_default();
        let (local_catalog, _) = self.build_audit_inputs();
        let catalogs = load_federation_catalogs(&self.context.root_dir, &local_catalog);
        let findings = audit_oltp_to_ods_parity(&fed, &catalogs);
        let payload = json!({
            "finding_count": findings.len(),
            "findings": findings,
        });
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_verify_sql_metric_alignment(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let sql = match required_string_arg(args, "sql") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let bundle = load_standards_bundle(&self.context.root_dir).unwrap_or_default();
        let findings = verify_sql_metric_alignment(&sql, &bundle.metrics);
        let payload = json!({
            "aligned": findings.is_empty(),
            "finding_count": findings.len(),
            "findings": findings,
        });
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_propose_table_model(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let entity_desc = match required_string_arg(args, "entity_desc") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let domain = match required_string_arg(args, "domain") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let layer = match required_string_arg(args, "layer") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let dialect = match optional_string_arg(args, "dialect") {
            Ok(v) => v.unwrap_or_else(|| "postgres".to_string()),
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let bundle = load_standards_bundle(&self.context.root_dir).unwrap_or_default();
        let model = propose_table_model(
            &entity_desc,
            &domain,
            &layer,
            &dialect,
            Some(&bundle.glossary),
        );
        tool_result_ok(req_id, &model)
    }
}
