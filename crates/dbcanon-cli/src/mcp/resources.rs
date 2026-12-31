use serde_json::{json, Map, Value};

use super::protocol::{jsonrpc_error, jsonrpc_ok, ERR_INVALID_PARAMS};
use super::*;

const MAX_LISTED_TABLE_RESOURCES: usize = 200;

impl<'a> McpServer<'a> {
    pub(super) fn list_resources_json(&self) -> Value {
        let mut resources = vec![
            json!({
                "uri": "dbcanon://project/assets",
                "name": "Project Assets Inventory",
                "description": "Unified inventory of catalog, lineage, saved SQL, patrol, semantic audit, governance, AI requests, standards, and exports.",
                "mimeType": "application/json",
            }),
            json!({
                "uri": "dbcanon://project/traps",
                "name": "Project Traps & Risks",
                "description": "Detected schema traps, naming conflicts, and unresolved governance issues.",
                "mimeType": "application/json",
            }),
            json!({
                "uri": "dbcanon://project/scorecard",
                "name": "Governance Scorecard",
                "description": "Overall governance scorecard across standards, modeling, warehouse health, and security.",
                "mimeType": "application/json",
            }),
            json!({
                "uri": "dbcanon://lineage/summary",
                "name": "Lineage Summary",
                "description": "Summary of saved Desktop and CLI lineage graphs and AI cleaning rules.",
                "mimeType": "application/json",
            }),
            json!({
                "uri": "dbcanon://queries/saved",
                "name": "Saved SQL Queries",
                "description": "Saved SQL snippets from queries/*.sql with sidecar metadata.",
                "mimeType": "application/json",
            }),
            json!({
                "uri": "dbcanon://patrol/latest",
                "name": "Latest Patrol Report",
                "description": "Latest patrol archive diff and issues markdown report.",
                "mimeType": "text/markdown",
            }),
            json!({
                "uri": "dbcanon://ai-requests/open",
                "name": "Open AI Review Requests",
                "description": "Pending AI-to-human governance review requests from .dbcanon/ai-requests/index.json.",
                "mimeType": "application/json",
            }),
            json!({
                "uri": "dbcanon://semantic/audit",
                "name": "Semantic Audit Findings",
                "description": "Semantic audit findings and summary counts from semantic-check/semantic-audit.json.",
                "mimeType": "application/json",
            }),
            json!({
                "uri": "dbcanon://governance/waivers",
                "name": "Governance Waivers",
                "description": "Active governance waivers from .dbcanon/waivers.yaml.",
                "mimeType": "application/json",
            }),
            json!({
                "uri": "dbcanon://standards/glossary",
                "name": "Standards Glossary",
                "description": "Standard business terms and word roots from .dbcanon/glossary.yaml.",
                "mimeType": "application/json",
            }),
            json!({
                "uri": "dbcanon://lineage/rules",
                "name": "Lineage Cleaning Rules",
                "description": "Saved project lineage cleaning rules from .dbcanon/lineage-cleaning-rules.json.",
                "mimeType": "application/json",
            }),
            json!({
                "uri": "dbcanon://project/heat",
                "name": "Table Query Heat & Frequent Joins",
                "description": "Table heat tiers, frequent JOIN pairs, and zombie tables from .dbcanon/query-heat.json (or system log SQL templates when missing).",
                "mimeType": "application/json",
            }),
            json!({
                "uri": "dbcanon://eval/golden",
                "name": "Golden SQL Evaluation Report",
                "description": "Baseline vs dbcanon table recall and governance readiness benchmark report.",
                "mimeType": "application/json",
            }),
        ];

        for table in self.context.tables.iter().take(MAX_LISTED_TABLE_RESOURCES) {
            let desc = table
                .comment
                .as_deref()
                .or_else(|| self.context.lookup_table_note(&table.name))
                .unwrap_or("Table schema, governance, and notes.");
            resources.push(json!({
                "uri": format!("dbcanon://table/{}", table.name),
                "name": table.name,
                "description": desc,
                "mimeType": "application/json",
            }));
        }
        Value::Array(resources)
    }

    pub(super) fn handle_resources_list(&self, req_id: Value) -> Value {
        jsonrpc_ok(
            req_id,
            json!({
                "resources": self.list_resources_json(),
            }),
        )
    }

    pub(super) fn handle_resources_read(&self, req_id: Value, params: Option<&Value>) -> Value {
        let Some(uri) = params
            .and_then(Value::as_object)
            .and_then(|obj| obj.get("uri"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return jsonrpc_error(
                req_id,
                ERR_INVALID_PARAMS,
                "Invalid params: resources/read requires non-empty string field 'uri'".to_string(),
            );
        };

        let (mime_type, text) = match uri {
            "dbcanon://project/assets" => {
                let payload = self.build_project_assets_json();
                (
                    "application/json",
                    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string()),
                )
            }
            "dbcanon://project/traps" => {
                let payload = json!({
                    "total": self.context.traps.len(),
                    "traps": self.context.traps,
                    "traps_md": self.context.traps_md,
                });
                (
                    "application/json",
                    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string()),
                )
            }
            "dbcanon://project/scorecard" => {
                let payload = self.governance_scorecard_json();
                (
                    "application/json",
                    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string()),
                )
            }
            "dbcanon://lineage/summary" => {
                let project_root = self.context.project_root();
                let cleaning = super::asset_tools::read_lineage_cleaning_rules(&project_root);
                let graphs: Vec<Value> = self
                    .context
                    .lineage_graphs
                    .iter()
                    .map(|g| {
                        json!({
                            "id": g.id,
                            "name": g.name,
                            "node_count": g.nodes.len(),
                            "edge_count": g.edges.len(),
                            "issue_count": g.issues.len(),
                            "updated_at": g.updated_at,
                        })
                    })
                    .collect();
                let payload = json!({
                    "graph_count": graphs.len(),
                    "graphs": graphs,
                    "cleaning_rules": cleaning,
                });
                (
                    "application/json",
                    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string()),
                )
            }
            "dbcanon://queries/saved" => {
                let payload = self.build_saved_sql_json(None, None, Some(true));
                (
                    "application/json",
                    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string()),
                )
            }
            "dbcanon://ai-requests/open" => {
                let project_root = self.context.project_root();
                let payload = super::asset_tools::read_ai_requests_summary(&project_root);
                (
                    "application/json",
                    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string()),
                )
            }
            "dbcanon://semantic/audit" => {
                let payload = self.build_semantic_audit_json(Some("all"), None, 200);
                (
                    "application/json",
                    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string()),
                )
            }
            "dbcanon://governance/waivers" => {
                let project_root = self.context.project_root();
                let (waiver_count, waivers) = super::asset_tools::read_waivers_json(&project_root);
                let payload = json!({
                    "waiver_count": waiver_count,
                    "waivers": waivers,
                });
                (
                    "application/json",
                    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string()),
                )
            }
            "dbcanon://standards/glossary" => {
                let project_root = self.context.project_root();
                let bundle = dbcanon_core::standards::load_standards_bundle(&project_root)
                    .unwrap_or_default();
                let payload = json!({
                    "exists": project_root.join(".dbcanon").join("glossary.yaml").is_file(),
                    "root_count": bundle.glossary.roots.len(),
                    "term_count": bundle.glossary.terms.len(),
                    "roots": bundle.glossary.roots,
                    "terms": bundle.glossary.terms,
                });
                (
                    "application/json",
                    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string()),
                )
            }
            "dbcanon://lineage/rules" => {
                let project_root = self.context.project_root();
                let payload = super::asset_tools::read_lineage_cleaning_rules(&project_root);
                (
                    "application/json",
                    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string()),
                )
            }
            "dbcanon://project/heat" => {
                let payload = self.build_query_heat_json("all", 200);
                (
                    "application/json",
                    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string()),
                )
            }
            "dbcanon://eval/golden" => {
                let project_root = self.context.project_root();
                let payload = match dbcanon_core::golden_eval::run_golden_eval(&project_root) {
                    Ok(report) => serde_json::to_value(report).unwrap_or_else(|_| json!({})),
                    Err(err) => json!({ "error": err }),
                };
                (
                    "application/json",
                    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string()),
                )
            }
            "dbcanon://patrol/latest" => {
                let patrol = self.build_patrol_history_json(1, None, true);
                let mut md = String::new();
                if let Some(diff) = patrol.get("diff_md").and_then(Value::as_str) {
                    md.push_str(diff);
                }
                if let Some(issues) = patrol.get("issues_md").and_then(Value::as_str) {
                    if !md.is_empty() {
                        md.push_str("\n\n---\n\n");
                    }
                    md.push_str(issues);
                }
                if md.trim().is_empty() {
                    md = format!(
                        "# Patrol Summary\n\nNo patrol archive markdown found yet.\n\n```json\n{}\n```\n",
                        serde_json::to_string_pretty(&patrol).unwrap_or_else(|_| "{}".to_string())
                    );
                }
                ("text/markdown", md)
            }
            other if other.starts_with("dbcanon://table/") => {
                let raw_name = &other["dbcanon://table/".len()..];
                let table_name = decode_uri_component(raw_name);
                let Some(table) = self.find_table_by_name(&table_name) else {
                    return jsonrpc_error(
                        req_id,
                        ERR_INVALID_PARAMS,
                        format!("Unknown table resource: {uri}"),
                    );
                };
                let governance = self.table_governance_json(table);
                let table_note = self
                    .context
                    .lookup_table_note(&table.name)
                    .map(str::to_string);
                let markdown = self
                    .context
                    .table_markdowns
                    .get(&table.name)
                    .cloned()
                    .or_else(|| {
                        self.context
                            .table_markdowns
                            .iter()
                            .find(|(k, _)| k.eq_ignore_ascii_case(&table.name))
                            .map(|(_, v)| v.clone())
                    });
                let payload = json!({
                    "table": table,
                    "table_note": table_note,
                    "governance": governance,
                    "markdown": markdown,
                });
                (
                    "application/json",
                    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string()),
                )
            }
            _ => {
                return jsonrpc_error(
                    req_id,
                    ERR_INVALID_PARAMS,
                    format!("Unknown resource URI: {uri}"),
                );
            }
        };

        jsonrpc_ok(
            req_id,
            json!({
                "contents": [{
                    "uri": uri,
                    "mimeType": mime_type,
                    "text": text,
                }],
            }),
        )
    }

    pub(super) fn list_prompts_json(&self) -> Value {
        json!([
            {
                "name": "analyze-table",
                "description": "Deep analysis of a table including schema, human table notes, governance sensitivity, lineage, and traps.",
                "arguments": [
                    {
                        "name": "table",
                        "description": "Target table name (full or bare).",
                        "required": true
                    }
                ]
            },
            {
                "name": "write-safe-sql",
                "description": "Draft read-only, governance-compliant SQL grounded in matched tables, notes, metrics, saved SQL, and traps.",
                "arguments": [
                    {
                        "name": "question",
                        "description": "Business question or metric request.",
                        "required": true
                    }
                ]
            },
            {
                "name": "impact-analysis",
                "description": "Assess upstream/downstream blast radius for a table across saved lineage graphs, governance, and traps.",
                "arguments": [
                    {
                        "name": "table",
                        "description": "Table name to assess impact for.",
                        "required": true
                    }
                ]
            },
            {
                "name": "triage-governance",
                "description": "Prioritize governance fixes using scorecard, semantic audit mismatches, waivers, and open AI review requests.",
                "arguments": [
                    {
                        "name": "focus",
                        "description": "Optional focus area (e.g. pii, lineage, semantic, standards).",
                        "required": false
                    }
                ]
            }
        ])
    }

    pub(super) fn handle_prompts_list(&self, req_id: Value) -> Value {
        jsonrpc_ok(
            req_id,
            json!({
                "prompts": self.list_prompts_json(),
            }),
        )
    }

    pub(super) fn handle_prompts_get(&self, req_id: Value, params: Option<&Value>) -> Value {
        let Some(params_obj) = params.and_then(Value::as_object) else {
            return jsonrpc_error(
                req_id,
                ERR_INVALID_PARAMS,
                "Invalid params: prompts/get expects an object".to_string(),
            );
        };
        let Some(name) = params_obj.get("name").and_then(Value::as_str) else {
            return jsonrpc_error(
                req_id,
                ERR_INVALID_PARAMS,
                "Invalid params: prompts/get requires string field 'name'".to_string(),
            );
        };
        let empty = Map::new();
        let args = params_obj
            .get("arguments")
            .and_then(Value::as_object)
            .unwrap_or(&empty);

        let (description, prompt_text) = match name {
            "analyze-table" => {
                let Some(table_name) = args
                    .get("table")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    return jsonrpc_error(
                        req_id,
                        ERR_INVALID_PARAMS,
                        "Invalid params: prompt 'analyze-table' requires argument 'table'"
                            .to_string(),
                    );
                };
                let ctx =
                    self.build_task_context_json(table_name, &[table_name.to_string()], 4, true);
                let desc = format!("Analyze table '{table_name}' using live project context.");
                let text = format!(
                    "Analyze table `{table_name}` thoroughly: explain its grain, key columns, human table notes, PII/security level, lineage relationships, known traps, and recommended follow-up checks.\n\nProject Context:\n```json\n{}\n```",
                    serde_json::to_string_pretty(&ctx).unwrap_or_else(|_| "{}".to_string())
                );
                (desc, text)
            }
            "write-safe-sql" => {
                let Some(question) = args
                    .get("question")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    return jsonrpc_error(
                        req_id,
                        ERR_INVALID_PARAMS,
                        "Invalid params: prompt 'write-safe-sql' requires argument 'question'"
                            .to_string(),
                    );
                };
                let ctx = self.build_task_context_json(question, &[], 6, true);
                let desc = format!("Write safe read-only SQL for: {question}");
                let text = format!(
                    "Answer the following question by drafting safe, read-only SQL strictly following governance levels, masking requirements, confirmed metric definitions, and table notes. Avoid SELECT * and temporary tables.\n\nQuestion: {question}\n\nProject Context:\n```json\n{}\n```\n\nBefore finalizing, validate your SQL with `validate_ai_generated_sql` or `lint_sql_governance`.",
                    serde_json::to_string_pretty(&ctx).unwrap_or_else(|_| "{}".to_string())
                );
                (desc, text)
            }
            "impact-analysis" => {
                let Some(table_name) = args
                    .get("table")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    return jsonrpc_error(
                        req_id,
                        ERR_INVALID_PARAMS,
                        "Invalid params: prompt 'impact-analysis' requires argument 'table'"
                            .to_string(),
                    );
                };
                let ctx =
                    self.build_task_context_json(table_name, &[table_name.to_string()], 6, true);
                let desc = format!("Assess upstream and downstream impact for '{table_name}'.");
                let text = format!(
                    "Perform a change-impact assessment for table `{table_name}`. Identify upstream sources, downstream consumers, sensitive PII propagation, affected saved SQL queries, and active waivers.\n\nProject Context:\n```json\n{}\n```\n\nUse `lineage_impact` and `analyze_column_impact` for deeper column-level blast radius.",
                    serde_json::to_string_pretty(&ctx).unwrap_or_else(|_| "{}".to_string())
                );
                (desc, text)
            }
            "triage-governance" => {
                let focus = args
                    .get("focus")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("overall");
                let assets = self.build_project_assets_json();
                let scorecard = self.governance_scorecard_json();
                let audit = self.build_semantic_audit_json(Some("mismatch"), None, 20);
                let desc = format!("Triage governance priorities (focus: {focus}).");
                let text = format!(
                    "Triage governance priorities for this workspace with focus `{focus}`. Rank concrete next actions by risk and impact.\n\nProject Assets:\n```json\n{}\n```\n\nGovernance Scorecard:\n```json\n{}\n```\n\nSemantic Audit Mismatches:\n```json\n{}\n```",
                    serde_json::to_string_pretty(&assets).unwrap_or_else(|_| "{}".to_string()),
                    serde_json::to_string_pretty(&scorecard).unwrap_or_else(|_| "{}".to_string()),
                    serde_json::to_string_pretty(&audit).unwrap_or_else(|_| "{}".to_string())
                );
                (desc, text)
            }
            other => {
                return jsonrpc_error(
                    req_id,
                    ERR_INVALID_PARAMS,
                    format!("Unknown prompt: {other}"),
                );
            }
        };

        jsonrpc_ok(
            req_id,
            json!({
                "description": description,
                "messages": [{
                    "role": "user",
                    "content": {
                        "type": "text",
                        "text": prompt_text,
                    }
                }]
            }),
        )
    }

    pub(super) fn find_table_by_name(&self, table_name: &str) -> Option<&SchemaTable> {
        self.context
            .tables
            .iter()
            .find(|t| t.name == table_name)
            .or_else(|| {
                self.context
                    .tables
                    .iter()
                    .find(|t| t.name.eq_ignore_ascii_case(table_name))
            })
            .or_else(|| {
                let matches: Vec<&SchemaTable> = self
                    .context
                    .tables
                    .iter()
                    .filter(|t| {
                        t.name
                            .rsplit_once('.')
                            .map(|(_, suffix)| suffix.eq_ignore_ascii_case(table_name))
                            .unwrap_or(false)
                    })
                    .collect();
                if matches.len() == 1 {
                    Some(matches[0])
                } else {
                    None
                }
            })
    }
}

fn decode_uri_component(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
