use std::io::{BufRead, Write};

use serde::Serialize;
use serde_json::{json, Value};

use super::*;
use crate::CliResult;

pub(super) const PROTOCOL_VERSION: &str = "2024-11-05";
pub(super) const SERVER_NAME: &str = "dbcanon";
pub(super) const JSONRPC_VERSION: &str = "2.0";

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

pub(super) fn tool_result_ok<T: Serialize + ?Sized>(id: Value, payload: &T) -> Value {
    let text = serde_json::to_string_pretty(payload).unwrap_or_else(|_| "{}".to_string());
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
    pub(super) fn serve_stdio<R: BufRead, W: Write>(&self, reader: R, mut writer: W) -> CliResult {
        for line in reader.lines() {
            let line = match line {
                Ok(line) => line,
                Err(error) => {
                    eprintln!("dbcanon mcp: stdin read error: {error}");
                    return Err(error.into());
                }
            };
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

    pub(super) fn handle_line(&self, line: &str) -> Option<Value> {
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

    pub(super) fn handle_value(&self, request: Value) -> Option<Value> {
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
                        "tools": {}
                    },
                    "serverInfo": {
                        "name": SERVER_NAME,
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            )),
            "ping" => Some(jsonrpc_ok(req_id, json!({}))),
            "tools/list" => Some(jsonrpc_ok(
                req_id,
                json!({
                    "tools": self.tool_definitions()
                }),
            )),
            "tools/call" => Some(self.handle_tools_call(req_id, params)),
            other => Some(jsonrpc_error(
                req_id,
                ERR_METHOD_NOT_FOUND,
                format!("Method not found: {other}"),
            )),
        }
    }
}
