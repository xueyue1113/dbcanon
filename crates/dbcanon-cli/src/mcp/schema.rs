use serde_json::{json, Value};

use super::*;

impl<'a> McpServer<'a> {
    pub(super) fn tool_definitions(&self) -> Vec<Value> {
        let mut tools = vec![
            json!({
                "name": "list_tables",
                "description": "List tables and views from the local dbcanon semantic context.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "pattern": { "type": "string", "description": "Optional case-insensitive substring filter on table name or comment." },
                        "kind": { "type": "string", "description": "Optional object kind filter, e.g. table or view." },
                        "include_temporary": { "type": "boolean", "description": "Include temporary/backup objects (default false)." }
                    },
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "describe_table",
                "description": "Describe columns, keys, comments, and confirmed semantics for one table or view.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "table": { "type": "string", "description": "Table or view name." }
                    },
                    "required": ["table"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "search_semantics",
                "description": "Search confirmed concepts, metrics, tables, and columns by keyword.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Search query string." },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Maximum matches per category (default 20)." }
                    },
                    "required": ["query"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "get_traps",
                "description": "List semantic traps, metric conflicts, parse failures, and temporary object warnings.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "kind": { "type": "string", "description": "Optional trap kind filter." },
                        "severity": { "type": "string", "description": "Optional severity filter (high, medium, low)." },
                        "include_resolved": { "type": "boolean", "description": "Include resolved traps (default false)." }
                    },
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "get_metrics",
                "description": "List governed or inferred SQL metrics with expressions, definitions, and sources.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Optional case-insensitive substring filter on metric name or id." },
                        "status": { "type": "string", "description": "Optional status filter: confirmed, inferred, conflict, pending." }
                    },
                    "additionalProperties": false
                }
            }),
        ];
        if self.readonly.is_some() {
            tools.push(json!({
                "name": "query_readonly",
                "description": "Execute one AST-validated read-only SELECT query against the configured target.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "sql": { "type": "string", "description": "Single read-only SELECT or WITH ... SELECT statement." },
                        "max_rows": { "type": "integer", "minimum": 1, "maximum": 1000, "description": "Row limit clamped to <= 1000." },
                        "timeout_seconds": { "type": "integer", "minimum": 1, "maximum": 30, "description": "Execution timeout clamped to <= 30 seconds." }
                    },
                    "required": ["sql"],
                    "additionalProperties": false
                }
            }));
        }
        tools
    }
}
