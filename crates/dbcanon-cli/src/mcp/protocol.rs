use std::io::{BufRead, Read, Write};

use serde::Serialize;
use serde_json::{json, Value};

use super::*;
use crate::CliResult;

pub(super) const PROTOCOL_VERSION: &str = "2024-11-05";
pub(super) const SERVER_NAME: &str = "dbcanon";
pub(super) const JSONRPC_VERSION: &str = "2.0";
pub(super) const MAX_TOOL_PAYLOAD_BYTES: usize = 96 * 1024;
const MAX_TRUNCATION_PREVIEW_BYTES: usize = 1024;
const SERVER_INSTRUCTIONS: &str = "Recommended workflow: start with assemble_task_context or get_project_assets to map tables, lineage, notes, saved SQL, waivers, and open requests; check hot tables and frequent JOINs with get_table_heat_and_joins; inspect details with describe_table and get_table_lineage; compile governed metrics via compile_metric_sql; evaluate recall with run_golden_sql_eval; verify SQL before returning or running it with lint_sql_governance or validate_ai_generated_sql; save reusable SQL via save_sql_query; propose unconfirmed notes via propose_annotation_note (never overwrites confirmed human notes); save lineage cleaning rules via save_lineage_cleaning_rule; escalate ambiguities to humans via request_human_review.";
const MAX_MCP_LINE_BYTES: u64 = 4 * 1024 * 1024;

pub(super) const ERR_PARSE_ERROR: i64 = -32700;
pub(super) const ERR_INVALID_REQUEST: i64 = -32600;
pub(super) const ERR_METHOD_NOT_FOUND: i64 = -32601;
pub(super) const ERR_INVALID_PARAMS: i64 = -32602;

pub(super) fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": id,
        "result": result,
    })
}

pub(super) fn jsonrpc_error(id: Value, code: i64, message: String) -> Value {
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": id,
        "error": {
            "code": code,
            "message": message,
        }
    })
}

fn truncate_utf8_prefix(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn cap_tool_payload(text: String) -> String {
    if text.len() <= MAX_TOOL_PAYLOAD_BYTES {
        return text;
    }
    let preview = truncate_utf8_prefix(&text, MAX_TRUNCATION_PREVIEW_BYTES);
    serde_json::to_string(&json!({
        "truncated": true,
        "original_bytes": text.len(),
        "max_bytes": MAX_TOOL_PAYLOAD_BYTES,
        "message": "Tool payload exceeded 96 KiB cap. Narrow your query with filters, limit, offset, or compact=true.",
        "preview": preview,
    }))
    .unwrap_or_else(|_| "{\"truncated\":true}".to_string())
}

pub(super) fn tool_result_ok<T: Serialize + ?Sized>(id: Value, payload: &T) -> Value {
    let raw = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string());
    let text = cap_tool_payload(raw);
    jsonrpc_ok(
        id,
        json!({
            "content": [{
                "type": "text",
                "text": text,
            }],
            "isError": false,
        }),
    )
}

fn maybe_prettify_tool_response(mut response: Value) -> Value {
    let Some(result) = response.get_mut("result").and_then(Value::as_object_mut) else {
        return response;
    };
    if result.get("isError").and_then(Value::as_bool) != Some(false) {
        return response;
    }
    let Some(first) = result
        .get_mut("content")
        .and_then(Value::as_array_mut)
        .and_then(|arr| arr.first_mut())
        .and_then(Value::as_object_mut)
    else {
        return response;
    };
    let Some(text) = first.get("text").and_then(Value::as_str) else {
        return response;
    };
    if let Ok(parsed) = serde_json::from_str::<Value>(text) {
        let is_cap_wrapper = parsed.get("truncated").and_then(Value::as_bool) == Some(true)
            && parsed.get("max_bytes").is_some()
            && parsed.get("original_bytes").is_some();
        if !is_cap_wrapper {
            if let Ok(pretty) = serde_json::to_string_pretty(&parsed) {
                first.insert("text".to_string(), Value::String(pretty));
            }
        }
    }
    response
}

pub(super) fn tool_result_error(id: Value, message: String) -> Value {
    jsonrpc_ok(
        id,
        json!({
            "content": [{
                "type": "text",
                "text": message,
            }],
            "isError": true,
        }),
    )
}

impl<'a> McpServer<'a> {
    pub(super) fn serve_stdio<R: BufRead, W: Write>(
        &mut self,
        mut reader: R,
        mut writer: W,
    ) -> CliResult {
        let mut line = String::new();
        loop {
            line.clear();
            let read_bytes = match (&mut reader)
                .take(MAX_MCP_LINE_BYTES + 1)
                .read_line(&mut line)
            {
                Ok(n) => n,
                Err(error) => {
                    eprintln!("dbcanon mcp: stdin read error: {error}");
                    return Err(error.into());
                }
            };
            if read_bytes == 0 {
                break;
            }
            if (read_bytes as u64) > MAX_MCP_LINE_BYTES {
                let response = jsonrpc_error(
                    Value::Null,
                    ERR_INVALID_REQUEST,
                    format!("Request exceeds maximum size of {MAX_MCP_LINE_BYTES} bytes"),
                );
                let serialized = serde_json::to_string(&response)?;
                writeln!(writer, "{serialized}")?;
                writer.flush()?;
                let mut discard = Vec::with_capacity(4096);
                while !line.ends_with('\n') {
                    discard.clear();
                    match (&mut reader).take(4096).read_until(b'\n', &mut discard) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            if discard.ends_with(b"\n") {
                                break;
                            }
                        }
                    }
                }
                continue;
            }
            if line.trim().is_empty() {
                continue;
            }
            if let Some(response) = self.handle_line(&line) {
                let serialized = serde_json::to_string(&response)?;
                writeln!(writer, "{serialized}")?;
                writer.flush()?;
            }
        }
        Ok(())
    }

    pub(super) fn handle_line(&mut self, line: &str) -> Option<Value> {
        let request: Value = match serde_json::from_str(line) {
            Ok(value) => value,
            Err(error) => {
                return Some(jsonrpc_error(
                    Value::Null,
                    ERR_PARSE_ERROR,
                    format!("Parse error: {error}"),
                ));
            }
        };
        self.handle_value(request)
    }

    pub(super) fn handle_value(&mut self, request: Value) -> Option<Value> {
        let Some(object) = request.as_object() else {
            return Some(jsonrpc_error(
                Value::Null,
                ERR_INVALID_REQUEST,
                "Invalid Request: expected JSON object".to_string(),
            ));
        };
        let id = object.get("id").cloned();
        let jsonrpc = object.get("jsonrpc").and_then(Value::as_str);
        if jsonrpc != Some(JSONRPC_VERSION) {
            return id.map(|req_id| {
                jsonrpc_error(
                    req_id,
                    ERR_INVALID_REQUEST,
                    "Invalid Request: jsonrpc must be \"2.0\"".to_string(),
                )
            });
        }
        let Some(method) = object.get("method").and_then(Value::as_str) else {
            return id.map(|req_id| {
                jsonrpc_error(
                    req_id,
                    ERR_INVALID_REQUEST,
                    "Invalid Request: missing string method".to_string(),
                )
            });
        };

        if method == "notifications/initialized"
            || (id.is_none() && method.starts_with("notifications/"))
        {
            return None;
        }
        let req_id = id?;

        let params = object.get("params");
        match method {
            "initialize" => Some(jsonrpc_ok(
                req_id,
                json!({
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": {},
                        "resources": {},
                        "prompts": {}
                    },
                    "serverInfo": {
                        "name": SERVER_NAME,
                        "version": env!("CARGO_PKG_VERSION")
                    },
                    "instructions": SERVER_INSTRUCTIONS
                }),
            )),
            "ping" => Some(jsonrpc_ok(req_id, json!({}))),
            "tools/list" => Some(jsonrpc_ok(
                req_id,
                json!({
                    "tools": self.tool_definitions()
                }),
            )),
            "tools/call" => {
                self.context.refresh_if_changed();
                let resp = self.handle_tools_call(req_id, params);
                self.context.refresh_if_changed();
                if self.pretty {
                    Some(maybe_prettify_tool_response(resp))
                } else {
                    Some(resp)
                }
            }
            "resources/list" => {
                self.context.refresh_if_changed();
                Some(self.handle_resources_list(req_id))
            }
            "resources/read" => {
                self.context.refresh_if_changed();
                Some(self.handle_resources_read(req_id, params))
            }
            "prompts/list" => Some(self.handle_prompts_list(req_id)),
            "prompts/get" => {
                self.context.refresh_if_changed();
                Some(self.handle_prompts_get(req_id, params))
            }
            other => Some(jsonrpc_error(
                req_id,
                ERR_METHOD_NOT_FOUND,
                format!("Method not found: {other}"),
            )),
        }
    }
}
