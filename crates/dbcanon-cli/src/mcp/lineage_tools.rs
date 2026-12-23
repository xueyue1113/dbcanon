use dbcanon_core::lineage::model::IssueSeverity;
use serde_json::{Map, Value};

use crate::lineage_cmd::{
    collect_lineage_issues, load_project_lineage_graphs, query_table_lineage,
};

use super::handlers::{optional_positive_int_arg, optional_string_arg, required_string_arg};
use super::protocol::{jsonrpc_error, tool_result_ok, ERR_INVALID_PARAMS};
use super::*;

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
}
