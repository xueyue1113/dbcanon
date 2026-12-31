use dbcanon_types::schema::{SchemaTable, SchemaTrap};
use dbcanon_types::{Concept, Metric};
use serde::Serialize;
use serde_json::{json, Map, Value};

use super::catalog::status_label;
use super::protocol::{
    jsonrpc_error, tool_result_error, tool_result_ok, ERR_INVALID_PARAMS, ERR_METHOD_NOT_FOUND,
};
use super::*;

const DEFAULT_SEARCH_LIMIT: usize = 20;
const MAX_SEARCH_LIMIT: usize = 100;
const DEFAULT_LIST_TABLES_LIMIT: usize = 200;
const MAX_LIST_TABLES_LIMIT: usize = 1000;

#[derive(Debug, Clone, Serialize)]
pub(super) struct McpTableSummary {
    pub(super) name: String,
    pub(super) kind: String,
    pub(super) comment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) table_note: Option<String>,
    pub(super) temporary: bool,
    pub(super) column_count: usize,
    pub(super) primary_key: Vec<String>,
    pub(super) unique_columns: Vec<String>,
}

impl<'a> McpServer<'a> {
    pub(super) fn handle_tools_call(&self, req_id: Value, params: Option<&Value>) -> Value {
        let Some(params_obj) = params.and_then(Value::as_object) else {
            return jsonrpc_error(
                req_id,
                ERR_INVALID_PARAMS,
                "Invalid params: tools/call expects an object".to_string(),
            );
        };
        let Some(name) = params_obj.get("name").and_then(Value::as_str) else {
            return jsonrpc_error(
                req_id,
                ERR_INVALID_PARAMS,
                "Invalid params: tools/call requires string field 'name'".to_string(),
            );
        };
        let empty_args = Map::new();
        let args = match params_obj.get("arguments") {
            None | Some(Value::Null) => &empty_args,
            Some(Value::Object(map)) => map,
            Some(_) => {
                return jsonrpc_error(
                    req_id,
                    ERR_INVALID_PARAMS,
                    "Invalid params: 'arguments' must be an object".to_string(),
                );
            }
        };

        match name {
            "list_tables" => self.call_list_tables(req_id, args),
            "describe_table" => self.call_describe_table(req_id, args),
            "search_semantics" => self.call_search_semantics(req_id, args),
            "get_traps" => self.call_get_traps(req_id, args),
            "get_metrics" => self.call_get_metrics(req_id, args),
            "lint_sql_governance" => self.call_lint_sql_governance(req_id, args),
            "find_join_path" => self.call_find_join_path(req_id, args),
            "lineage_impact" => self.call_lineage_impact(req_id, args),
            "search_ai_kb" => self.call_search_ai_kb(req_id, args),
            "explain_metric" => self.call_explain_metric(req_id, args),
            "get_governance_conflicts" => self.call_get_governance_conflicts(req_id, args),
            "get_table_lineage" => self.call_get_table_lineage(req_id, args),
            "list_lineage_issues" => self.call_list_lineage_issues(req_id, args),
            "get_column_impact" => self.call_get_column_impact(req_id, args),
            "get_lineage_feedback" => self.call_get_lineage_feedback(req_id, args),
            "request_human_review" => self.call_request_human_review(req_id, args),
            "list_ai_requests" => self.call_list_ai_requests(req_id, args),
            "audit_field_standards" => self.call_audit_field_standards(req_id, args),
            "check_custom_rules" => self.call_check_custom_rules(req_id, args),
            "diff_environments" => self.call_diff_environments(req_id, args),
            "lookup_glossary_and_metrics" => self.call_lookup_glossary_and_metrics(req_id, args),
            "get_warehouse_architecture" => self.call_get_warehouse_architecture(req_id, args),
            "get_governance_scorecard" => self.call_get_governance_scorecard(req_id, args),
            "trace_column_lineage" => self.call_trace_column_lineage(req_id, args),
            "audit_sql_security_risk" => self.call_audit_sql_security_risk(req_id, args),
            "analyze_column_impact" => self.call_analyze_column_impact(req_id, args),
            "get_table_quality_status" => self.call_get_table_quality_status(req_id, args),
            "find_bloat_tables" => self.call_find_bloat_tables(req_id, args),
            "lint_ddl_draft" => self.call_lint_ddl_draft(req_id, args),
            "resolve_metric_sql" => self.call_resolve_metric_sql(req_id, args),
            "validate_ai_generated_sql" => self.call_validate_ai_generated_sql(req_id, args),
            "check_compliance_gap" => self.call_check_compliance_gap(req_id, args),
            "locate_data_subject_columns" => self.call_locate_data_subject_columns(req_id, args),
            "plan_backfill_dag" => self.call_plan_backfill_dag(req_id, args),
            "audit_oltp_to_ods_parity" => self.call_audit_oltp_to_ods_parity(req_id, args),
            "verify_sql_metric_alignment" => self.call_verify_sql_metric_alignment(req_id, args),
            "propose_table_model" => self.call_propose_table_model(req_id, args),
            "search_knowledge_base" => self.call_search_knowledge_base(req_id, args),
            "read_knowledge_doc" => self.call_read_knowledge_doc(req_id, args),
            "get_project_assets" => self.call_get_project_assets(req_id, args),
            "assemble_task_context" => self.call_assemble_task_context(req_id, args),
            "list_saved_sql" => self.call_list_saved_sql(req_id, args),
            "get_patrol_history" => self.call_get_patrol_history(req_id, args),
            "get_semantic_audit" => self.call_get_semantic_audit(req_id, args),
            "list_governance_waivers" => self.call_list_governance_waivers(req_id, args),
            "get_masking_view_sql" => self.call_get_masking_view_sql(req_id, args),
            "save_sql_query" => self.call_save_sql_query(req_id, args),
            "propose_annotation_note" => self.call_propose_annotation_note(req_id, args),
            "save_lineage_cleaning_rule" => self.call_save_lineage_cleaning_rule(req_id, args),
            "get_table_heat_and_joins" => self.call_get_table_heat_and_joins(req_id, args),
            "compile_metric_sql" => self.call_compile_metric_sql(req_id, args),
            "run_golden_sql_eval" => self.call_run_golden_sql_eval(req_id, args),
            "query_readonly" => self.call_query_readonly(req_id, args),
            other => jsonrpc_error(
                req_id,
                ERR_METHOD_NOT_FOUND,
                format!("Tool not found: {other}"),
            ),
        }
    }

    fn call_list_tables(&self, req_id: Value, args: &Map<String, Value>) -> Value {
        let pattern = match optional_string_arg(args, "pattern") {
            Ok(value) => value.map(|s| s.to_ascii_lowercase()),
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let kind = match optional_string_arg(args, "kind") {
            Ok(value) => value.map(|s| s.to_ascii_lowercase()),
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let include_temporary = match optional_bool_arg(args, "include_temporary") {
            Ok(value) => value.unwrap_or(false),
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let limit = match optional_positive_int_arg(args, "limit", MAX_LIST_TABLES_LIMIT as u64) {
            Ok(value) => value.unwrap_or(DEFAULT_LIST_TABLES_LIMIT as u64) as usize,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let offset = match optional_non_negative_int_arg(args, "offset") {
            Ok(value) => value.unwrap_or(0) as usize,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let compact = match optional_bool_arg(args, "compact") {
            Ok(value) => value.unwrap_or(false),
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };

        let mut hidden_temporary = 0usize;
        let mut matched: Vec<(&SchemaTable, Option<String>)> = Vec::new();
        for table in &self.context.tables {
            if table.temporary && !include_temporary {
                hidden_temporary += 1;
                continue;
            }
            if let Some(ref wanted_kind) = kind {
                if table.kind.to_ascii_lowercase() != *wanted_kind {
                    continue;
                }
            }
            let table_note = self
                .context
                .lookup_table_note(&table.name)
                .map(str::to_string);
            if let Some(ref pat) = pattern {
                let name_matches = table.name.to_ascii_lowercase().contains(pat);
                let comment_matches = table
                    .comment
                    .as_deref()
                    .map(|c| c.to_ascii_lowercase().contains(pat))
                    .unwrap_or(false);
                let note_matches = table_note
                    .as_deref()
                    .map(|n| n.to_ascii_lowercase().contains(pat))
                    .unwrap_or(false);
                if !name_matches && !comment_matches && !note_matches {
                    continue;
                }
            }
            matched.push((table, table_note));
        }

        let total = matched.len();
        let page_end = offset.saturating_add(limit).min(total);
        let truncated = page_end < total;
        let slice = if offset < total {
            &matched[offset..page_end]
        } else {
            &[]
        };

        let tables_json: Value = if compact {
            let bundle =
                dbcanon_core::standards::load_standards_bundle(&self.context.project_root())
                    .unwrap_or_default();
            let layers = if bundle.layers.layers.is_empty() {
                dbcanon_core::warehouse::default_layers_document()
            } else {
                bundle.layers
            };
            let rows: Vec<Value> = slice
                .iter()
                .map(|(table, _)| {
                    let layer = dbcanon_core::warehouse::resolve_layer(&table.name, &layers);
                    json!({
                        "name": table.name,
                        "kind": table.kind,
                        "layer": layer,
                        "column_count": table.columns.len(),
                    })
                })
                .collect();
            Value::Array(rows)
        } else {
            let rows: Vec<McpTableSummary> = slice
                .iter()
                .map(|(table, table_note)| McpTableSummary {
                    name: table.name.clone(),
                    kind: table.kind.clone(),
                    comment: table.comment.clone(),
                    table_note: table_note.clone(),
                    temporary: table.temporary,
                    column_count: table.columns.len(),
                    primary_key: table.primary_key.clone(),
                    unique_columns: table.unique_columns.clone(),
                })
                .collect();
            serde_json::to_value(rows).unwrap_or_else(|_| Value::Array(Vec::new()))
        };

        let payload = json!({
            "total": total,
            "offset": offset,
            "limit": limit,
            "truncated": truncated,
            "hidden_temporary": hidden_temporary,
            "tables": tables_json,
        });
        tool_result_ok(req_id, &payload)
    }

    fn call_describe_table(&self, req_id: Value, args: &Map<String, Value>) -> Value {
        let table_name = match required_string_arg(args, "table") {
            Ok(value) => value,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let found = self
            .context
            .tables
            .iter()
            .find(|t| t.name == table_name)
            .or_else(|| {
                self.context
                    .tables
                    .iter()
                    .find(|t| t.name.eq_ignore_ascii_case(&table_name))
            })
            .or_else(|| {
                let matches: Vec<&SchemaTable> = self
                    .context
                    .tables
                    .iter()
                    .filter(|t| {
                        t.name
                            .rsplit_once('.')
                            .map(|(_, suffix)| suffix.eq_ignore_ascii_case(&table_name))
                            .unwrap_or(false)
                    })
                    .collect();
                if matches.len() == 1 {
                    Some(matches[0])
                } else {
                    None
                }
            });

        let Some(table) = found else {
            return tool_result_error(req_id, format!("table not found: {table_name}"));
        };

        let markdown = self
            .context
            .table_markdowns
            .get(&table.name)
            .cloned()
            .or_else(|| {
                self.context
                    .table_markdowns
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(&table.name))
                    .map(|(_, value)| value.clone())
            });

        let governance = self.table_governance_json(table);
        let analytical_guardrails = self.context.snapshot.as_ref().and_then(|snap| {
            snap.catalog
                .tables
                .iter()
                .find(|t| t.name.eq_ignore_ascii_case(&table.name))
                .map(|meta| {
                    let prof = snap
                        .profiles
                        .iter()
                        .find(|p| p.table.eq_ignore_ascii_case(&meta.name));
                    dbcanon_export::analyst::analyze_table(
                        meta,
                        prof,
                        &snap.catalog.foreign_keys.constraints,
                        Some(&self.context.governance),
                    )
                })
        });
        let (model_role, grain_columns, confirmed_relations) =
            self.table_modeling_fields(&table.name);
        let table_note = self
            .context
            .lookup_table_note(&table.name)
            .map(str::to_string);
        let payload = json!({
            "table": table,
            "table_note": table_note,
            "governance": governance,
            "analytical_guardrails": analytical_guardrails,
            "model_role": model_role,
            "grain_columns": grain_columns,
            "confirmed_relations": confirmed_relations,
            "markdown": markdown,
        });
        tool_result_ok(req_id, &payload)
    }

    fn call_search_semantics(&self, req_id: Value, args: &Map<String, Value>) -> Value {
        let query = match required_string_arg(args, "query") {
            Ok(value) => value,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let limit = match optional_positive_int_arg(args, "limit", MAX_SEARCH_LIMIT as u64) {
            Ok(value) => value.map(|v| v as usize).unwrap_or(DEFAULT_SEARCH_LIMIT),
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let project_root = self.context.project_root();
        let glossary_aliases = super::asset_tools::collect_glossary_aliases(&project_root);
        let raw_tokens = dbcanon_core::semantic_recall::tokenize_raw(&query);
        let expanded_tokens =
            dbcanon_core::semantic_recall::expand_query_terms(&query, &glossary_aliases);
        let q = query.to_ascii_lowercase();

        let mut scored_concepts: Vec<(u32, &Concept)> = self
            .context
            .concepts
            .iter()
            .filter_map(|concept| {
                let hay = format!(
                    "{} {} {} {}",
                    concept.id,
                    concept.name,
                    concept.definition.as_deref().unwrap_or(""),
                    concept.aliases.join(" ")
                );
                let (mut score, _) = dbcanon_core::semantic_recall::score_text_with_synonyms(
                    &hay,
                    &raw_tokens,
                    &expanded_tokens,
                );
                if hay.to_ascii_lowercase().contains(&q) {
                    score = score.saturating_add(10);
                }
                (score > 0).then_some((score, concept))
            })
            .collect();
        scored_concepts.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
        let concepts: Vec<&Concept> = scored_concepts
            .into_iter()
            .take(limit)
            .map(|(_, c)| c)
            .collect();

        let mut scored_metrics: Vec<(u32, &Metric)> = self
            .context
            .metrics
            .iter()
            .filter_map(|metric| {
                let hay = format!(
                    "{} {} {} {}",
                    metric.id,
                    metric.name,
                    metric.expression,
                    metric.definition.as_deref().unwrap_or("")
                );
                let (mut score, _) = dbcanon_core::semantic_recall::score_text_with_synonyms(
                    &hay,
                    &raw_tokens,
                    &expanded_tokens,
                );
                if hay.to_ascii_lowercase().contains(&q) {
                    score = score.saturating_add(10);
                }
                (score > 0).then_some((score, metric))
            })
            .collect();
        scored_metrics.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
        let metrics: Vec<&Metric> = scored_metrics
            .into_iter()
            .take(limit)
            .map(|(_, m)| m)
            .collect();

        let mut scored_tables: Vec<(u32, McpTableSummary)> = self
            .context
            .tables
            .iter()
            .filter_map(|table| {
                let table_note = self.context.lookup_table_note(&table.name);
                let mut hay = format!(
                    "{} {} {}",
                    table.name,
                    table.comment.as_deref().unwrap_or(""),
                    table_note.unwrap_or("")
                );
                for col in &table.columns {
                    hay.push(' ');
                    hay.push_str(&col.name);
                    if let Some(c) = col.comment.as_deref() {
                        hay.push(' ');
                        hay.push_str(c);
                    }
                }
                let (mut score, _) = dbcanon_core::semantic_recall::score_text_with_synonyms(
                    &hay,
                    &raw_tokens,
                    &expanded_tokens,
                );
                if table.name.to_ascii_lowercase().contains(&q)
                    || table
                        .comment
                        .as_deref()
                        .is_some_and(|c| c.to_ascii_lowercase().contains(&q))
                {
                    score = score.saturating_add(12);
                }
                (score > 0).then(|| {
                    (
                        score,
                        McpTableSummary {
                            name: table.name.clone(),
                            kind: table.kind.clone(),
                            comment: table.comment.clone(),
                            table_note: table_note.map(str::to_string),
                            temporary: table.temporary,
                            column_count: table.columns.len(),
                            primary_key: table.primary_key.clone(),
                            unique_columns: table.unique_columns.clone(),
                        },
                    )
                })
            })
            .collect();
        scored_tables.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        let tables: Vec<McpTableSummary> = scored_tables
            .into_iter()
            .take(limit)
            .map(|(_, t)| t)
            .collect();

        let mut scored_fields: Vec<(u32, String, String, Value)> = Vec::new();
        for table in &self.context.tables {
            for col in &table.columns {
                let hay = format!(
                    "{} {} {} {} {}",
                    col.name,
                    col.comment.as_deref().unwrap_or(""),
                    col.concept_name.as_deref().unwrap_or(""),
                    col.concept_id.as_deref().unwrap_or(""),
                    col.note.as_deref().unwrap_or("")
                );
                let (mut score, _) = dbcanon_core::semantic_recall::score_text_with_synonyms(
                    &hay,
                    &raw_tokens,
                    &expanded_tokens,
                );
                if hay.to_ascii_lowercase().contains(&q) {
                    score = score.saturating_add(10);
                }
                if score > 0 {
                    scored_fields.push((
                        score,
                        table.name.clone(),
                        col.name.clone(),
                        json!({
                            "table": table.name,
                            "column": col.name,
                            "data_type": col.data_type,
                            "comment": col.comment,
                            "concept_id": col.concept_id,
                            "concept_name": col.concept_name,
                            "semantic_status": col.semantic_status,
                            "note": col.note,
                        }),
                    ));
                }
            }
        }
        scored_fields.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        let fields: Vec<Value> = scored_fields
            .into_iter()
            .take(limit)
            .map(|(_, _, _, v)| v)
            .collect();

        let payload = json!({
            "query": query,
            "expanded_terms": expanded_tokens,
            "concepts": concepts,
            "metrics": metrics,
            "tables": tables,
            "fields": fields,
        });
        tool_result_ok(req_id, &payload)
    }

    fn call_get_traps(&self, req_id: Value, args: &Map<String, Value>) -> Value {
        let kind = match optional_string_arg(args, "kind") {
            Ok(value) => value.map(|s| s.to_ascii_lowercase()),
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let severity = match optional_string_arg(args, "severity") {
            Ok(value) => value.map(|s| s.to_ascii_lowercase()),
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let include_resolved = match optional_bool_arg(args, "include_resolved") {
            Ok(value) => value.unwrap_or(false),
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };

        let traps: Vec<&SchemaTrap> = self
            .context
            .traps
            .iter()
            .filter(|trap| include_resolved || !trap.resolved)
            .filter(|trap| {
                kind.as_ref()
                    .map(|k| trap.kind.to_ascii_lowercase() == *k)
                    .unwrap_or(true)
            })
            .filter(|trap| {
                severity
                    .as_ref()
                    .map(|s| trap.severity.to_ascii_lowercase() == *s)
                    .unwrap_or(true)
            })
            .collect();

        let payload = json!({
            "total": traps.len(),
            "traps": traps,
            "has_traps_md": self.context.traps_md.is_some(),
            "has_llms_txt": self.context.llms_txt.is_some(),
        });
        tool_result_ok(req_id, &payload)
    }

    fn call_get_metrics(&self, req_id: Value, args: &Map<String, Value>) -> Value {
        let name = match optional_string_arg(args, "name") {
            Ok(value) => value.map(|s| s.to_ascii_lowercase()),
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let status = match optional_string_arg(args, "status") {
            Ok(value) => value.map(|s| s.to_ascii_lowercase()),
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };

        let metrics: Vec<&Metric> = self
            .context
            .metrics
            .iter()
            .filter(|metric| {
                name.as_ref()
                    .map(|n| {
                        metric.name.to_ascii_lowercase().contains(n)
                            || metric.id.to_ascii_lowercase().contains(n)
                    })
                    .unwrap_or(true)
            })
            .filter(|metric| {
                status
                    .as_ref()
                    .map(|s| status_label(metric.status) == s.as_str())
                    .unwrap_or(true)
            })
            .collect();

        let payload = json!({
            "total": metrics.len(),
            "metrics": metrics,
        });
        tool_result_ok(req_id, &payload)
    }
}

pub(super) fn required_string_arg(args: &Map<String, Value>, key: &str) -> Result<String, String> {
    let Some(value) = args.get(key) else {
        return Err(format!("Invalid params: missing required field '{key}'"));
    };
    let Some(text) = value.as_str() else {
        return Err(format!("Invalid params: field '{key}' must be a string"));
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(format!("Invalid params: field '{key}' must not be empty"));
    }
    Ok(trimmed.to_string())
}

pub(super) fn optional_string_arg(
    args: &Map<String, Value>,
    key: &str,
) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed.to_string()))
            }
        }
        Some(_) => Err(format!("Invalid params: field '{key}' must be a string")),
    }
}

pub(super) fn optional_bool_arg(
    args: &Map<String, Value>,
    key: &str,
) -> Result<Option<bool>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(flag)) => Ok(Some(*flag)),
        Some(_) => Err(format!("Invalid params: field '{key}' must be a boolean")),
    }
}

pub(super) fn optional_positive_int_arg(
    args: &Map<String, Value>,
    key: &str,
    max: u64,
) -> Result<Option<u64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(num)) => {
            let Some(val) = num.as_u64() else {
                return Err(format!(
                    "Invalid params: field '{key}' must be a positive integer"
                ));
            };
            if val == 0 {
                return Err(format!("Invalid params: field '{key}' must be >= 1"));
            }
            Ok(Some(val.min(max)))
        }
        Some(_) => Err(format!(
            "Invalid params: field '{key}' must be a positive integer"
        )),
    }
}

pub(super) fn optional_non_negative_int_arg(
    args: &Map<String, Value>,
    key: &str,
) -> Result<Option<u64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(num)) => {
            let Some(val) = num.as_u64() else {
                return Err(format!(
                    "Invalid params: field '{key}' must be a non-negative integer"
                ));
            };
            Ok(Some(val))
        }
        Some(_) => Err(format!(
            "Invalid params: field '{key}' must be a non-negative integer"
        )),
    }
}
