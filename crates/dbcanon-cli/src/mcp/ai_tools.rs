use std::collections::BTreeMap;
use std::path::PathBuf;

use dbcanon_core::ai_requests::{
    ai_requests_index_path, list_requests, request_counts, submit_request, AiRequestFilter,
    AiRequestInput, AiRequestKind, AiRequestPriority, AiRequestStatus, AI_REQUESTS_DIR,
    AI_REQUESTS_INDEX_FILE,
};
use dbcanon_core::custom_rules::{
    evaluate_rulepacks, load_rulepack_path, render_rule_eval_markdown,
};
use dbcanon_core::federation::{
    diff_environments, render_environment_diff_markdown, FederatedSource,
};
use dbcanon_core::field_standards::audit_field_standards;
use dbcanon_types::{Catalog, ColumnMeta, ForeignKeys, ScanSnapshot, TableMeta};
use serde_json::{json, Map, Value};

use super::handlers::{optional_positive_int_arg, optional_string_arg, required_string_arg};
use super::protocol::{jsonrpc_error, tool_result_error, tool_result_ok, ERR_INVALID_PARAMS};
use super::*;

impl<'a> McpServer<'a> {
    pub(super) fn call_request_human_review(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let kind_raw = match required_string_arg(args, "kind") {
            Ok(value) => value,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let Some(kind) = AiRequestKind::parse(&kind_raw) else {
            return jsonrpc_error(
                req_id,
                ERR_INVALID_PARAMS,
                "Invalid params: 'kind' must be missing_meaning, conflicting_metric, field_standard, ambiguous_lineage, masking_decision, or custom"
                    .to_string(),
            );
        };
        let table = match required_string_arg(args, "table") {
            Ok(value) => value,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let column = match optional_string_arg(args, "column") {
            Ok(value) => value,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let question = match required_string_arg(args, "question") {
            Ok(value) => value,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let priority = match optional_string_arg(args, "priority") {
            Ok(Some(raw)) => match AiRequestPriority::parse(&raw) {
                Some(value) => value,
                None => {
                    return jsonrpc_error(
                        req_id,
                        ERR_INVALID_PARAMS,
                        "Invalid params: 'priority' must be high, medium, or low".to_string(),
                    );
                }
            },
            Ok(None) => AiRequestPriority::Medium,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let context = match optional_string_arg(args, "context") {
            Ok(value) => value,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let candidates = match optional_string_list_arg(args, "candidates") {
            Ok(values) => values,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let requested_by = match optional_string_arg(args, "requested_by") {
            Ok(Some(value)) => value,
            Ok(None) => "agent".to_string(),
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };

        let outcome = match submit_request(
            &self.context.root_dir,
            AiRequestInput {
                kind,
                priority,
                table,
                column,
                question,
                context,
                candidates,
                requested_by,
            },
        ) {
            Ok(outcome) => outcome,
            Err(error) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, error.to_string()),
        };

        let store_path = format!("{AI_REQUESTS_DIR}/{AI_REQUESTS_INDEX_FILE}");
        let _ = ai_requests_index_path(&self.context.root_dir);
        let payload = json!({
            "request": outcome.request,
            "deduplicated": outcome.deduplicated,
            "store_path": store_path,
        });
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_list_ai_requests(&self, req_id: Value, args: &Map<String, Value>) -> Value {
        let status = match optional_string_arg(args, "status") {
            Ok(Some(raw)) => match AiRequestStatus::parse(&raw) {
                Some(value) => Some(value),
                None => {
                    return jsonrpc_error(
                        req_id,
                        ERR_INVALID_PARAMS,
                        "Invalid params: 'status' must be open, resolved, or dismissed".to_string(),
                    );
                }
            },
            Ok(None) => None,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let kind = match optional_string_arg(args, "kind") {
            Ok(Some(raw)) => match AiRequestKind::parse(&raw) {
                Some(value) => Some(value),
                None => {
                    return jsonrpc_error(
                        req_id,
                        ERR_INVALID_PARAMS,
                        "Invalid params: 'kind' must be missing_meaning, conflicting_metric, field_standard, ambiguous_lineage, masking_decision, or custom"
                            .to_string(),
                    );
                }
            },
            Ok(None) => None,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let table = match optional_string_arg(args, "table") {
            Ok(value) => value,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };

        let filter = AiRequestFilter {
            status,
            kind,
            table,
        };
        let requests = match list_requests(&self.context.root_dir, &filter) {
            Ok(items) => items,
            Err(error) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, error.to_string()),
        };
        let counts = match request_counts(&self.context.root_dir) {
            Ok(value) => value,
            Err(error) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, error.to_string()),
        };
        let payload = json!({
            "counts": counts,
            "total": requests.len(),
            "requests": requests,
        });
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_audit_field_standards(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let rule_code = match optional_string_arg(args, "rule_code") {
            Ok(value) => value.map(|s| s.to_ascii_lowercase()),
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let table_filter = match optional_string_arg(args, "table") {
            Ok(value) => value.map(|s| s.to_ascii_lowercase()),
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let limit = match optional_positive_int_arg(args, "limit", 500) {
            Ok(Some(value)) => value as usize,
            Ok(None) => 100,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };

        let (catalog, annotations) = self.build_audit_inputs();
        let report = audit_field_standards(
            &catalog,
            if annotations.is_empty() {
                None
            } else {
                Some(&annotations)
            },
        );
        let matched: Vec<_> = report
            .findings
            .iter()
            .filter(|finding| {
                rule_code
                    .as_deref()
                    .map(|code| finding.rule_code.to_ascii_lowercase() == code)
                    .unwrap_or(true)
            })
            .filter(|finding| {
                table_filter
                    .as_deref()
                    .map(|tbl| finding.table.to_ascii_lowercase() == tbl)
                    .unwrap_or(true)
            })
            .collect();
        let total_matched = matched.len();
        let findings: Vec<_> = matched.into_iter().take(limit).cloned().collect();

        let payload = json!({
            "total_tables": report.total_tables,
            "total_columns": report.total_columns,
            "score_pct": report.score_pct,
            "finding_count": report.finding_count,
            "by_rule": report.by_rule,
            "total_matched": total_matched,
            "findings": findings,
        });
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_check_custom_rules(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let explicit_path = match optional_string_arg(args, "rules_path") {
            Ok(value) => value.and_then(|raw| {
                let trimmed = raw.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_string())
            }),
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };

        let rules_path = if let Some(raw) = explicit_path {
            let candidate = PathBuf::from(&raw);
            let resolved = if candidate.is_absolute() {
                candidate
            } else {
                self.context.root_dir.join(candidate)
            };
            if !resolved.exists() {
                return tool_result_error(
                    req_id,
                    format!("rulepack path does not exist: {}", resolved.display()),
                );
            }
            resolved
        } else {
            let dot_rules = self.context.root_dir.join(".dbcanon").join("rules");
            let plain_rules = self.context.root_dir.join("rules");
            if dot_rules.exists() {
                dot_rules
            } else if plain_rules.exists() {
                plain_rules
            } else {
                let payload = json!({
                    "found": false,
                    "rules_dir": Value::Null,
                    "evaluated_rules": 0,
                    "error_count": 0,
                    "warning_count": 0,
                    "info_count": 0,
                    "passed": true,
                    "violations": [],
                    "markdown": "No custom rulepack directory found (.dbcanon/rules or rules).",
                });
                return tool_result_ok(req_id, &payload);
            }
        };

        let rulepacks = match load_rulepack_path(&rules_path) {
            Ok(packs) => packs,
            Err(error) => return tool_result_error(req_id, error),
        };

        let (catalog, _annotations) = self.build_audit_inputs();
        let snapshot = ScanSnapshot {
            catalog,
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let report = evaluate_rulepacks(&rulepacks, &snapshot, Some(&self.context.governance));
        let markdown = render_rule_eval_markdown(&report);
        let payload = json!({
            "found": true,
            "rules_dir": rules_path.to_string_lossy(),
            "evaluated_rules": report.evaluated_rules,
            "error_count": report.error_count,
            "warning_count": report.warning_count,
            "info_count": report.info_count,
            "passed": report.passed,
            "violations": report.violations,
            "markdown": markdown,
        });
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_diff_environments(&self, req_id: Value, args: &Map<String, Value>) -> Value {
        let from_root_raw = match required_string_arg(args, "from_project_root") {
            Ok(value) => value,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let to_root_raw = match required_string_arg(args, "to_project_root") {
            Ok(value) => value,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let from_label = match optional_string_arg(args, "from_label") {
            Ok(value) => value,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let to_label = match optional_string_arg(args, "to_label") {
            Ok(value) => value,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };

        let resolve_dir = |raw: &str| {
            let candidate = PathBuf::from(raw);
            if candidate.is_absolute() || candidate.exists() {
                candidate
            } else {
                self.context.root_dir.join(candidate)
            }
        };

        let from_dir = resolve_dir(&from_root_raw);
        let to_dir = resolve_dir(&to_root_raw);
        let from_ctx = match McpContext::load(&from_dir) {
            Ok(ctx) => ctx,
            Err(error) => {
                return tool_result_error(
                    req_id,
                    format!(
                        "failed to load baseline environment '{}': {error}",
                        from_dir.display()
                    ),
                );
            }
        };
        let to_ctx = match McpContext::load(&to_dir) {
            Ok(ctx) => ctx,
            Err(error) => {
                return tool_result_error(
                    req_id,
                    format!(
                        "failed to load target environment '{}': {error}",
                        to_dir.display()
                    ),
                );
            }
        };

        let env_label = |label: Option<String>, dir: &PathBuf, fallback: &str| {
            label.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| {
                dir.file_name()
                    .and_then(|name| name.to_str())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(fallback)
                    .to_string()
            })
        };

        let from_source = FederatedSource {
            env_name: env_label(from_label, &from_dir, "from"),
            engine: "catalog".to_string(),
            database: String::new(),
            snapshot: snapshot_from_context(&from_ctx),
        };
        let to_source = FederatedSource {
            env_name: env_label(to_label, &to_dir, "to"),
            engine: "catalog".to_string(),
            database: String::new(),
            snapshot: snapshot_from_context(&to_ctx),
        };

        let report = diff_environments(&from_source, &to_source);
        let markdown = render_environment_diff_markdown(&report);
        let payload = json!({
            "from_env": report.from_env,
            "to_env": report.to_env,
            "tables_added": report.tables_added,
            "tables_removed": report.tables_removed,
            "tables_modified": report.tables_modified,
            "breaking_count": report.breaking_count,
            "drifts": report.drifts,
            "markdown": markdown,
        });
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn build_audit_inputs(&self) -> (Catalog, BTreeMap<(String, String), String>) {
        let mut annotations = BTreeMap::new();
        for table in &self.context.tables {
            for col in &table.columns {
                if let Some(comment) = col.comment.as_deref() {
                    let trimmed = comment.trim();
                    if !trimmed.is_empty() {
                        annotations
                            .insert((table.name.clone(), col.name.clone()), trimmed.to_string());
                    }
                }
            }
        }
        let catalog = if let Some(snapshot) = &self.context.snapshot {
            snapshot.catalog.clone()
        } else {
            Catalog {
                tables: self
                    .context
                    .tables
                    .iter()
                    .map(|table| TableMeta {
                        name: table.name.clone(),
                        kind: table.kind.clone(),
                        comment: table.comment.clone(),
                        columns: table
                            .columns
                            .iter()
                            .map(|col| ColumnMeta {
                                name: col.name.clone(),
                                data_type: col.data_type.clone(),
                                nullable: col.nullable,
                                comment: col.comment.clone(),
                                primary_key: col.primary_key,
                                unique: col.unique,
                                comment_source: col.comment_source.clone(),
                            })
                            .collect(),
                    })
                    .collect(),
                foreign_keys: ForeignKeys::default(),
            }
        };
        (catalog, annotations)
    }
}

fn snapshot_from_context(ctx: &McpContext) -> ScanSnapshot {
    if let Some(snapshot) = &ctx.snapshot {
        return snapshot.clone();
    }
    ScanSnapshot {
        catalog: Catalog {
            tables: ctx
                .tables
                .iter()
                .map(|table| TableMeta {
                    name: table.name.clone(),
                    kind: table.kind.clone(),
                    comment: table.comment.clone(),
                    columns: table
                        .columns
                        .iter()
                        .map(|col| ColumnMeta {
                            name: col.name.clone(),
                            data_type: col.data_type.clone(),
                            nullable: col.nullable,
                            comment: col.comment.clone(),
                            primary_key: col.primary_key,
                            unique: col.unique,
                            comment_source: col.comment_source.clone(),
                        })
                        .collect(),
                })
                .collect(),
            foreign_keys: ForeignKeys::default(),
        },
        routines: Vec::new(),
        profiles: Vec::new(),
    }
}

fn optional_string_list_arg(args: &Map<String, Value>, key: &str) -> Result<Vec<String>, String> {
    let Some(value) = args.get(key) else {
        return Ok(Vec::new());
    };
    if value.is_null() {
        return Ok(Vec::new());
    }
    let Some(array) = value.as_array() else {
        return Err(format!(
            "Invalid params: field '{key}' must be an array of strings"
        ));
    };
    let mut out = Vec::with_capacity(array.len());
    for item in array {
        let Some(text) = item.as_str() else {
            return Err(format!(
                "Invalid params: field '{key}' must contain only strings"
            ));
        };
        out.push(text.to_string());
    }
    Ok(out)
}
