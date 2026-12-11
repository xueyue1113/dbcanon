use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::Args;
use dbcanon_core::issue::{is_resolved, resolution_note};
use dbcanon_core::project::ProjectPaths;
use dbcanon_driver::{Driver, QueryExecutionContext};
use dbcanon_export::knowledge::parse_knowledge;
use dbcanon_export::markdown::{
    decode_cell, is_separator_row, parse_field_line, split_row, unescape_cell,
};
use dbcanon_export::registry::{parse_registry_json, parse_registry_yaml, RegistryDocument};
use dbcanon_sql::check_readonly_sql;
use dbcanon_sql::dialect::SqlDialect;
use dbcanon_types::assets::{is_temporary_object, GapReport};
use dbcanon_types::schema::{SchemaColumn, SchemaDocument, SchemaTable, SchemaTrap};
use dbcanon_types::{
    AssetStatus, Catalog, ColumnMeta, Concept, ConnectionTarget, DbCanonError, Metric, QueryLimits,
    ScanSnapshot, TableMeta,
};
use serde::Serialize;
use serde_json::{json, Map, Value};

use crate::connection_args::{unknown_driver_message, ScanConnectionArgs};
use crate::CliResult;

const PROTOCOL_VERSION: &str = "2024-11-05";
const SERVER_NAME: &str = "dbcanon";
const JSONRPC_VERSION: &str = "2.0";

const ERR_PARSE_ERROR: i64 = -32700;
const ERR_INVALID_REQUEST: i64 = -32600;
const ERR_METHOD_NOT_FOUND: i64 = -32601;
const ERR_INVALID_PARAMS: i64 = -32602;

const MAX_QUERY_ROWS: u32 = 1000;
const DEFAULT_QUERY_ROWS: u32 = 1000;
const MAX_QUERY_TIMEOUT_SECONDS: u32 = 30;
const DEFAULT_QUERY_TIMEOUT_SECONDS: u32 = 10;
const MAX_QUERY_RESULT_BYTES: u64 = 2 * 1024 * 1024;
const DEFAULT_SEARCH_LIMIT: usize = 20;
const MAX_SEARCH_LIMIT: usize = 100;

#[derive(Debug, Clone, Args)]
pub struct McpArgs {
    #[arg(
        value_name = "DIR",
        help = "Project or generated assets directory holding registry, schema.json, snapshot.json or tables/."
    )]
    pub dir: String,
    #[arg(
        long,
        help = "Expose query_readonly tool using a read-only database target validated by AST whitelist."
    )]
    pub allow_readonly_query: bool,
    #[arg(long, help = "Connection URL for --allow-readonly-query.")]
    pub url: Option<String>,
    #[arg(
        long,
        value_name = "DRIVER",
        help = "Database type for --allow-readonly-query."
    )]
    pub driver: Option<String>,
    #[arg(long, help = "Database name or path for --allow-readonly-query.")]
    pub database: Option<String>,
    #[arg(long, help = "Remote host for --allow-readonly-query.")]
    pub host: Option<String>,
    #[arg(long, help = "Remote port for --allow-readonly-query.")]
    pub port: Option<u16>,
    #[arg(long, help = "Remote user name for --allow-readonly-query.")]
    pub username: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct McpTableSummary {
    name: String,
    kind: String,
    comment: Option<String>,
    temporary: bool,
    column_count: usize,
    primary_key: Vec<String>,
    unique_columns: Vec<String>,
}

#[derive(Debug, Clone)]
struct McpContext {
    tables: Vec<SchemaTable>,
    concepts: Vec<Concept>,
    metrics: Vec<Metric>,
    traps: Vec<SchemaTrap>,
    table_markdowns: BTreeMap<String, String>,
    traps_md: Option<String>,
    llms_txt: Option<String>,
}

struct ReadonlyQueryEngine {
    driver: Arc<dyn Driver>,
    dialect: SqlDialect,
}

pub struct McpServer<'a> {
    runtime: &'a tokio::runtime::Runtime,
    context: McpContext,
    readonly: Option<ReadonlyQueryEngine>,
}

pub fn run_mcp(runtime: &tokio::runtime::Runtime, args: McpArgs) -> CliResult {
    let server = McpServer::from_args(runtime, &args)?;
    let stdin = io::stdin();
    let stdout = io::stdout();
    let reader = stdin.lock();
    let writer = stdout.lock();
    server.serve_stdio(reader, writer)
}

impl<'a> McpServer<'a> {
    pub fn from_args(
        runtime: &'a tokio::runtime::Runtime,
        args: &McpArgs,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let dir = Path::new(&args.dir);
        let context = McpContext::load(dir)?;
        let readonly = if args.allow_readonly_query {
            Some(resolve_readonly_engine(dir, args)?)
        } else {
            None
        };
        Ok(Self {
            runtime,
            context,
            readonly,
        })
    }

    pub fn serve_stdio<R: BufRead, W: Write>(&self, reader: R, mut writer: W) -> CliResult {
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

    pub fn handle_line(&self, line: &str) -> Option<Value> {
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

    pub fn handle_value(&self, request: Value) -> Option<Value> {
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

    fn tool_definitions(&self) -> Vec<Value> {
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

    fn handle_tools_call(&self, req_id: Value, params: Option<&Value>) -> Value {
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

        let mut hidden_temporary = 0usize;
        let mut tables = Vec::new();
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
            if let Some(ref pat) = pattern {
                let name_matches = table.name.to_ascii_lowercase().contains(pat);
                let comment_matches = table
                    .comment
                    .as_deref()
                    .map(|c| c.to_ascii_lowercase().contains(pat))
                    .unwrap_or(false);
                if !name_matches && !comment_matches {
                    continue;
                }
            }
            tables.push(McpTableSummary {
                name: table.name.clone(),
                kind: table.kind.clone(),
                comment: table.comment.clone(),
                temporary: table.temporary,
                column_count: table.columns.len(),
                primary_key: table.primary_key.clone(),
                unique_columns: table.unique_columns.clone(),
            });
        }

        let payload = json!({
            "total": tables.len(),
            "hidden_temporary": hidden_temporary,
            "tables": tables,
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

        let payload = json!({
            "table": table,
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
        let q = query.to_ascii_lowercase();

        let concepts: Vec<&Concept> = self
            .context
            .concepts
            .iter()
            .filter(|concept| {
                concept.id.to_ascii_lowercase().contains(&q)
                    || concept.name.to_ascii_lowercase().contains(&q)
                    || concept
                        .definition
                        .as_deref()
                        .map(|d| d.to_ascii_lowercase().contains(&q))
                        .unwrap_or(false)
                    || concept
                        .aliases
                        .iter()
                        .any(|a| a.to_ascii_lowercase().contains(&q))
            })
            .take(limit)
            .collect();

        let metrics: Vec<&Metric> = self
            .context
            .metrics
            .iter()
            .filter(|metric| {
                metric.id.to_ascii_lowercase().contains(&q)
                    || metric.name.to_ascii_lowercase().contains(&q)
                    || metric.expression.to_ascii_lowercase().contains(&q)
                    || metric
                        .definition
                        .as_deref()
                        .map(|d| d.to_ascii_lowercase().contains(&q))
                        .unwrap_or(false)
            })
            .take(limit)
            .collect();

        let tables: Vec<McpTableSummary> = self
            .context
            .tables
            .iter()
            .filter(|table| {
                table.name.to_ascii_lowercase().contains(&q)
                    || table
                        .comment
                        .as_deref()
                        .map(|c| c.to_ascii_lowercase().contains(&q))
                        .unwrap_or(false)
            })
            .take(limit)
            .map(|table| McpTableSummary {
                name: table.name.clone(),
                kind: table.kind.clone(),
                comment: table.comment.clone(),
                temporary: table.temporary,
                column_count: table.columns.len(),
                primary_key: table.primary_key.clone(),
                unique_columns: table.unique_columns.clone(),
            })
            .collect();

        let mut fields = Vec::new();
        for table in &self.context.tables {
            for col in &table.columns {
                let matched = col.name.to_ascii_lowercase().contains(&q)
                    || col
                        .comment
                        .as_deref()
                        .map(|c| c.to_ascii_lowercase().contains(&q))
                        .unwrap_or(false)
                    || col
                        .concept_name
                        .as_deref()
                        .map(|c| c.to_ascii_lowercase().contains(&q))
                        .unwrap_or(false)
                    || col
                        .concept_id
                        .as_deref()
                        .map(|c| c.to_ascii_lowercase().contains(&q))
                        .unwrap_or(false)
                    || col
                        .note
                        .as_deref()
                        .map(|n| n.to_ascii_lowercase().contains(&q))
                        .unwrap_or(false);
                if matched {
                    fields.push(json!({
                        "table": table.name,
                        "column": col.name,
                        "data_type": col.data_type,
                        "comment": col.comment,
                        "concept_id": col.concept_id,
                        "concept_name": col.concept_name,
                        "semantic_status": col.semantic_status,
                        "note": col.note,
                    }));
                    if fields.len() >= limit {
                        break;
                    }
                }
            }
            if fields.len() >= limit {
                break;
            }
        }

        let payload = json!({
            "query": query,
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

    fn call_query_readonly(&self, req_id: Value, args: &Map<String, Value>) -> Value {
        let Some(ref engine) = self.readonly else {
            return jsonrpc_error(
                req_id,
                ERR_METHOD_NOT_FOUND,
                "query_readonly is disabled; restart dbcanon mcp with --allow-readonly-query"
                    .to_string(),
            );
        };
        let sql = match required_string_arg(args, "sql") {
            Ok(value) => value,
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let max_rows = match optional_positive_int_arg(args, "max_rows", u64::from(u32::MAX)) {
            Ok(value) => value
                .map(|v| v.min(u64::from(MAX_QUERY_ROWS)) as u32)
                .unwrap_or(DEFAULT_QUERY_ROWS),
            Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        };
        let timeout_seconds =
            match optional_positive_int_arg(args, "timeout_seconds", u64::from(u32::MAX)) {
                Ok(value) => value
                    .map(|v| v.min(u64::from(MAX_QUERY_TIMEOUT_SECONDS)) as u32)
                    .unwrap_or(DEFAULT_QUERY_TIMEOUT_SECONDS),
                Err(message) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
            };

        let safe = match check_readonly_sql(&sql, engine.dialect) {
            Ok(safe) => safe,
            Err(reason) => {
                return tool_result_error(
                    req_id,
                    format!("query_readonly rejected unsafe SQL: {reason}"),
                );
            }
        };

        let limits = QueryLimits {
            max_rows,
            timeout_seconds,
            max_result_bytes: MAX_QUERY_RESULT_BYTES,
        };
        let context = QueryExecutionContext::new();
        match self.runtime.block_on(
            engine
                .driver
                .execute_readonly_with(&safe.sql, limits, &context),
        ) {
            Ok(result) => tool_result_ok(req_id, &result),
            Err(error) => tool_result_error(req_id, format!("query execution failed: {error}")),
        }
    }
}

impl McpContext {
    fn load(dir: &Path) -> Result<Self, DbCanonError> {
        if !dir.is_dir() {
            return Err(DbCanonError::InvalidInput(format!(
                "mcp context directory not found: {}",
                dir.display()
            )));
        }

        let registry = load_registry_with_fallback(dir)?;
        let schema_doc = load_schema_if_present(dir)?;
        let snapshot = load_snapshot_with_fallback(dir)?;
        let table_markdowns = load_table_markdowns(dir)?;
        let gaps = load_gaps_if_present(dir)?;
        let traps_md = read_optional_text(&[dir.join("traps.md"), dir.join("knowledge/traps.md")]);
        let llms_txt = read_optional_text(&[dir.join("llms.txt"), dir.join("knowledge/llms.txt")]);

        if schema_doc.is_none()
            && registry.is_none()
            && snapshot.is_none()
            && table_markdowns.is_empty()
        {
            return Err(DbCanonError::InvalidInput(format!(
                "no dbcanon context files found in {}; expected schema.json, registry.yaml/json, snapshot.json, or tables/",
                dir.display()
            )));
        }

        if let Some(schema) = schema_doc {
            return Ok(Self {
                tables: schema.tables,
                concepts: schema.concepts,
                metrics: schema.metrics,
                traps: schema.traps,
                table_markdowns,
                traps_md,
                llms_txt,
            });
        }

        let reg = registry.unwrap_or_default();
        let effective_snapshot = match snapshot {
            Some(snap) => snap,
            None => {
                let catalog = load_catalog_from_tables(dir)?;
                ScanSnapshot {
                    catalog,
                    routines: Vec::new(),
                    profiles: Vec::new(),
                }
            }
        };

        let tables = build_tables_from_snapshot_and_registry(&effective_snapshot, &reg);
        let traps = build_traps(&effective_snapshot, &reg, gaps.as_ref());

        Ok(Self {
            tables,
            concepts: reg.concepts,
            metrics: reg.metrics,
            traps,
            table_markdowns,
            traps_md,
            llms_txt,
        })
    }
}

fn load_registry_with_fallback(dir: &Path) -> Result<Option<RegistryDocument>, DbCanonError> {
    let mut candidates = vec![dir.join("registry.yaml"), dir.join("registry.json")];
    if dir.file_name() == Some(OsStr::new("knowledge")) {
        if let Some(parent) = dir.parent() {
            candidates.push(parent.join("registry.yaml"));
            candidates.push(parent.join("registry.json"));
        }
    }
    for path in candidates {
        if path.is_file() {
            let text = fs::read_to_string(&path).map_err(|e| DbCanonError::Io(e.to_string()))?;
            let is_yaml = path
                .extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| ext.eq_ignore_ascii_case("yaml") || ext.eq_ignore_ascii_case("yml"))
                .unwrap_or(false);
            let doc = if is_yaml {
                parse_registry_yaml(&text)?
            } else {
                parse_registry_json(&text)?
            };
            return Ok(Some(doc));
        }
    }
    Ok(None)
}

fn load_schema_if_present(dir: &Path) -> Result<Option<SchemaDocument>, DbCanonError> {
    let path = dir.join("schema.json");
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path).map_err(|e| DbCanonError::Io(e.to_string()))?;
    let doc: SchemaDocument = serde_json::from_str(&text)
        .map_err(|e| DbCanonError::Parse(format!("invalid schema.json: {e}")))?;
    doc.validate()?;
    Ok(Some(doc))
}

fn load_snapshot_with_fallback(dir: &Path) -> Result<Option<ScanSnapshot>, DbCanonError> {
    let mut candidates = vec![dir.join("snapshot.json")];
    if dir.file_name() == Some(OsStr::new("knowledge")) {
        if let Some(parent) = dir.parent() {
            candidates.push(parent.join("snapshot.json"));
        }
    }
    for path in candidates {
        if path.is_file() {
            let text = fs::read_to_string(&path).map_err(|e| DbCanonError::Io(e.to_string()))?;
            let snap: ScanSnapshot = serde_json::from_str(&text)
                .map_err(|e| DbCanonError::Parse(format!("invalid snapshot.json: {e}")))?;
            return Ok(Some(snap));
        }
    }
    Ok(None)
}

fn load_gaps_if_present(dir: &Path) -> Result<Option<GapReport>, DbCanonError> {
    let path = dir.join("gaps.json");
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path).map_err(|e| DbCanonError::Io(e.to_string()))?;
    let gaps: GapReport = serde_json::from_str(&text)
        .map_err(|e| DbCanonError::Parse(format!("invalid gaps.json: {e}")))?;
    Ok(Some(gaps))
}

fn read_optional_text(candidates: &[PathBuf]) -> Option<String> {
    for path in candidates {
        if path.is_file() {
            if let Ok(text) = fs::read_to_string(path) {
                return Some(text);
            }
        }
    }
    None
}

fn load_table_markdowns(dir: &Path) -> Result<BTreeMap<String, String>, DbCanonError> {
    let mut map = BTreeMap::new();
    for tables_dir in [dir.join("tables"), dir.join("knowledge/tables")] {
        if !tables_dir.is_dir() {
            continue;
        }
        let entries = fs::read_dir(&tables_dir).map_err(|e| DbCanonError::Io(e.to_string()))?;
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|item| item.path()))
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .map(|ext| ext.eq_ignore_ascii_case("md"))
                        .unwrap_or(false)
            })
            .collect();
        paths.sort();
        for path in paths {
            let content = fs::read_to_string(&path).map_err(|e| DbCanonError::Io(e.to_string()))?;
            let table_name = extract_table_name_from_markdown(&content).unwrap_or_else(|| {
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            });
            map.entry(table_name).or_insert(content);
        }
    }
    Ok(map)
}

fn extract_table_name_from_markdown(markdown: &str) -> Option<String> {
    for line in markdown.lines() {
        if let Some((key, value)) = parse_field_line(line) {
            if matches!(key.as_str(), "Table" | "表名") {
                let decoded = unescape_cell(&value);
                if !decoded.trim().is_empty() {
                    return Some(decoded);
                }
            }
        }
        if let Some(heading) = line.trim().strip_prefix("# ") {
            let decoded = unescape_cell(heading.trim());
            if !decoded.is_empty() {
                return Some(decoded);
            }
        }
    }
    None
}

fn load_catalog_from_tables(dir: &Path) -> Result<Catalog, DbCanonError> {
    if dir.join("tables").is_dir() && dir.join("NAVIGATION.md").is_file() {
        if let Ok(parsed) = parse_knowledge(dir) {
            return Ok(parsed.catalog);
        }
    }
    let knowledge_sub = dir.join("knowledge");
    if knowledge_sub.join("tables").is_dir() && knowledge_sub.join("NAVIGATION.md").is_file() {
        if let Ok(parsed) = parse_knowledge(&knowledge_sub) {
            return Ok(parsed.catalog);
        }
    }
    let mut tables = Vec::new();
    for tables_dir in [dir.join("tables"), knowledge_sub.join("tables")] {
        if !tables_dir.is_dir() {
            continue;
        }
        let entries = fs::read_dir(&tables_dir).map_err(|e| DbCanonError::Io(e.to_string()))?;
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|item| item.path()))
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .map(|ext| ext.eq_ignore_ascii_case("md"))
                        .unwrap_or(false)
            })
            .collect();
        paths.sort();
        for path in paths {
            let content = fs::read_to_string(&path).map_err(|e| DbCanonError::Io(e.to_string()))?;
            let fallback_name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            tables.push(parse_single_table_markdown(&content, &fallback_name));
        }
        if !tables.is_empty() {
            break;
        }
    }
    Ok(Catalog {
        tables,
        foreign_keys: Default::default(),
    })
}

fn parse_single_table_markdown(content: &str, fallback_name: &str) -> TableMeta {
    let mut name = fallback_name.to_string();
    let mut kind = "table".to_string();
    let mut comment: Option<String> = None;
    let mut columns = Vec::new();
    let mut in_table_rows = false;

    for line in content.lines() {
        let trimmed = line.trim();
        if let Some((key, value)) = parse_field_line(trimmed) {
            match key.as_str() {
                "Table" | "表名" => {
                    let v = unescape_cell(&value);
                    if !v.trim().is_empty() {
                        name = v;
                    }
                }
                "Kind" | "类型" => {
                    let v = unescape_cell(&value);
                    if !v.trim().is_empty() {
                        kind = v;
                    }
                }
                "Table Comment" | "表注释" => {
                    comment = decode_cell(&value);
                }
                _ => {}
            }
            continue;
        }
        if trimmed.starts_with('|') {
            if is_separator_row(trimmed) {
                in_table_rows = true;
                continue;
            }
            let cells = split_row(trimmed);
            if cells.is_empty() {
                continue;
            }
            if !in_table_rows {
                continue;
            }
            if cells.len() >= 5 {
                let col_name = unescape_cell(&cells[1]);
                let data_type = unescape_cell(&cells[2]);
                let nullable = matches!(cells[3].trim(), "Yes" | "是" | "true");
                let col_comment = decode_cell(&cells[4]);
                let keys_cell = cells.get(6).map(|s| s.as_str()).unwrap_or("");
                let primary_key = keys_cell.contains("PK") || keys_cell.contains("主键");
                let unique = keys_cell.contains("Unique") || keys_cell.contains("唯一");
                columns.push(ColumnMeta {
                    name: col_name,
                    data_type,
                    nullable,
                    comment: col_comment,
                    primary_key,
                    unique,
                    comment_source: None,
                });
            }
        }
    }

    TableMeta {
        name,
        kind,
        comment,
        columns,
    }
}

fn build_tables_from_snapshot_and_registry(
    snapshot: &ScanSnapshot,
    registry: &RegistryDocument,
) -> Vec<SchemaTable> {
    let concept_names: BTreeMap<&str, &str> = registry
        .concepts
        .iter()
        .map(|c| (c.id.as_str(), c.name.as_str()))
        .collect();

    let mut notes_by_field: BTreeMap<(String, String), String> = BTreeMap::new();
    let known_fields: HashSet<(String, String)> = snapshot
        .catalog
        .tables
        .iter()
        .flat_map(|t| {
            t.columns
                .iter()
                .map(move |c| (t.name.clone(), c.name.clone()))
        })
        .collect();
    for issue in &registry.issues {
        if !is_resolved(issue) {
            continue;
        }
        let Some(note) = resolution_note(issue) else {
            continue;
        };
        for token in
            note.split(|c: char| c.is_whitespace() || "，。；、（）()【】[]{}:：,;".contains(c))
        {
            let Some((table, column)) = token.rsplit_once('.') else {
                continue;
            };
            let key = (table.trim().to_string(), column.trim().to_string());
            if known_fields.contains(&key) {
                notes_by_field.entry(key).or_insert_with(|| note.clone());
            }
        }
    }

    let mut tables = Vec::with_capacity(snapshot.catalog.tables.len());
    for table in &snapshot.catalog.tables {
        let mut primary_key = Vec::new();
        let mut unique_columns = Vec::new();
        let mut columns = Vec::with_capacity(table.columns.len());
        for col in &table.columns {
            if col.primary_key {
                primary_key.push(col.name.clone());
            }
            if col.unique {
                unique_columns.push(col.name.clone());
            }
            let mapping = registry
                .field_mappings
                .iter()
                .find(|m| m.field.table == table.name && m.field.column == col.name);
            let (concept_id, concept_name, semantic_status, mapping_note) = match mapping {
                Some(m) => {
                    let cid = m.concept_id.clone();
                    let cname = cid
                        .as_deref()
                        .and_then(|id| concept_names.get(id).copied())
                        .map(str::to_string);
                    let mnote = m
                        .evidence
                        .iter()
                        .find(|e| e.kind == "manual_confirmation")
                        .map(|e| e.summary.clone());
                    (cid, cname, status_label(m.status).to_string(), mnote)
                }
                None => (None, None, "none".to_string(), None),
            };
            let note = notes_by_field
                .get(&(table.name.clone(), col.name.clone()))
                .cloned()
                .or(mapping_note);
            columns.push(SchemaColumn {
                name: col.name.clone(),
                data_type: col.data_type.clone(),
                nullable: col.nullable,
                primary_key: col.primary_key,
                unique: col.unique,
                comment: col.comment.clone(),
                comment_source: col.comment_source.clone(),
                concept_id,
                concept_name,
                semantic_status,
                note,
            });
        }
        tables.push(SchemaTable {
            name: table.name.clone(),
            kind: table.kind.clone(),
            comment: table.comment.clone(),
            temporary: is_temporary_object(&table.name),
            primary_key,
            unique_columns,
            columns,
        });
    }
    tables.sort_by(|a, b| a.name.cmp(&b.name));
    tables
}

fn build_traps(
    snapshot: &ScanSnapshot,
    registry: &RegistryDocument,
    gaps: Option<&GapReport>,
) -> Vec<SchemaTrap> {
    let mut traps = Vec::new();
    let mut seen_ids = HashSet::new();

    for issue in &registry.issues {
        let resolved = is_resolved(issue);
        let note = resolution_note(issue);
        let summary = issue
            .evidence
            .iter()
            .filter(|e| e.kind != "metric_name" && e.kind != "issue_resolution")
            .map(|e| e.summary.as_str())
            .collect::<Vec<_>>()
            .join(" | ");
        let mut subjects = Vec::new();
        for ev in &issue.evidence {
            if let Some(src) = &ev.source {
                if !subjects.contains(src) {
                    subjects.push(src.clone());
                }
            }
        }
        if let Some(src) = &issue.source {
            if !subjects.contains(src) {
                subjects.push(src.clone());
            }
        }
        seen_ids.insert(issue.id.clone());
        traps.push(SchemaTrap {
            id: issue.id.clone(),
            kind: issue.kind.clone(),
            severity: issue.severity.clone(),
            status: status_label(issue.status).to_string(),
            summary: if summary.is_empty() {
                issue.kind.clone()
            } else {
                summary
            },
            subjects,
            resolved,
            resolution_note: note,
        });
    }

    if let Some(gap_report) = gaps {
        for entry in gap_report.actionable.iter().chain(&gap_report.review) {
            if !matches!(
                entry.kind.as_str(),
                "metric_conflict"
                    | "same_comment_different_data"
                    | "same_name_different_meaning"
                    | "sql_parse_failure"
                    | "source_failure"
                    | "duplicate_table_name"
                    | "cross_table_field_name"
            ) {
                continue;
            }
            if entry
                .related
                .iter()
                .any(|related_id| seen_ids.contains(related_id))
            {
                continue;
            }
            if seen_ids.insert(entry.id.clone()) {
                traps.push(SchemaTrap {
                    id: entry.id.clone(),
                    kind: entry.kind.clone(),
                    severity: entry.severity.clone(),
                    status: entry.group.clone(),
                    summary: entry.detail.clone(),
                    subjects: vec![entry.subject.clone()],
                    resolved: false,
                    resolution_note: None,
                });
            }
        }
    }

    for table in &snapshot.catalog.tables {
        if is_temporary_object(&table.name) {
            let id = format!("trap_temporary_{}", table.name);
            if seen_ids.insert(id.clone()) {
                traps.push(SchemaTrap {
                    id,
                    kind: "temporary_object".to_string(),
                    severity: "low".to_string(),
                    status: "warning".to_string(),
                    summary: format!(
                        "Temporary/backup object '{}' should not be used for production metrics.",
                        table.name
                    ),
                    subjects: vec![table.name.clone()],
                    resolved: false,
                    resolution_note: None,
                });
            }
        }
    }

    traps
}

fn resolve_readonly_engine(
    dir: &Path,
    args: &McpArgs,
) -> Result<ReadonlyQueryEngine, Box<dyn std::error::Error>> {
    let has_cli_target = args.url.is_some()
        || args.driver.is_some()
        || args.database.is_some()
        || args.host.is_some()
        || args.port.is_some()
        || args.username.is_some();

    let (target, password) = if has_cli_target {
        ScanConnectionArgs {
            url: args.url.clone(),
            driver: args.driver.clone(),
            project: None,
            database: args.database.clone(),
            host: args.host.clone(),
            port: args.port,
            username: args.username.clone(),
            name: Some("dbcanon-mcp".to_string()),
        }
        .into_target_and_password()?
    } else {
        let conn = load_connection_with_fallback(dir)?;
        (ConnectionTarget { config: conn }, None)
    };

    if !dbcanon_drivers::has_driver(target.config.db_type) {
        return Err(unknown_driver_message(&target).into());
    }
    let dialect = SqlDialect::for_driver(target.config.db_type);
    let driver = dbcanon_drivers::create_driver_with_password(&target, password.as_deref())?;
    Ok(ReadonlyQueryEngine { driver, dialect })
}

fn load_connection_with_fallback(
    dir: &Path,
) -> Result<dbcanon_types::ConnectionConfig, Box<dyn std::error::Error>> {
    let direct = ProjectPaths::new(dir);
    if direct.has_connection() {
        return Ok(direct.load_connection()?.config);
    }
    if dir.file_name() == Some(OsStr::new("knowledge")) {
        if let Some(parent) = dir.parent() {
            let parent_paths = ProjectPaths::new(parent);
            if parent_paths.has_connection() {
                return Ok(parent_paths.load_connection()?.config);
            }
        }
    }
    Err(format!(
        "no connection target for --allow-readonly-query: pass --url/--driver or provide connection.json in {}",
        dir.display()
    )
    .into())
}

fn status_label(status: AssetStatus) -> &'static str {
    match status {
        AssetStatus::Confirmed => "confirmed",
        AssetStatus::Inferred => "inferred",
        AssetStatus::Conflict => "conflict",
        AssetStatus::Pending => "pending",
    }
}

fn required_string_arg(args: &Map<String, Value>, key: &str) -> Result<String, String> {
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

fn optional_string_arg(args: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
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

fn optional_bool_arg(args: &Map<String, Value>, key: &str) -> Result<Option<bool>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(flag)) => Ok(Some(*flag)),
        Some(_) => Err(format!("Invalid params: field '{key}' must be a boolean")),
    }
}

fn optional_positive_int_arg(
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

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": id,
        "result": result,
    })
}

fn jsonrpc_error(id: Value, code: i64, message: String) -> Value {
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": id,
        "error": {
            "code": code,
            "message": message,
        }
    })
}

fn tool_result_ok<T: Serialize + ?Sized>(id: Value, payload: &T) -> Value {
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

fn tool_result_error(id: Value, message: String) -> Value {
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

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::time::{SystemTime, UNIX_EPOCH};

    use dbcanon_core::assets::{generate_assets, AssetRequest};
    use dbcanon_core::project::{ProjectConnection, ProjectMeta, StoredSqlDocuments};
    use dbcanon_export::registry::{CoverageInfo, RegistrySource, SCHEMA_VERSION, SOURCE_COVERED};
    use dbcanon_types::assets::SOURCE_SNAPSHOT_FILE;
    use dbcanon_types::{
        Catalog, ColumnRef, ConnectionConfig, DriverKind, Evidence, ExportLang, FieldMapping,
        Issue, SourceKind, SqlDocument,
    };

    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "dbcanon-mcp-{label}-{}-{nanos}",
            std::process::id()
        ))
    }

    fn test_runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
    }

    fn default_args(dir: &Path) -> McpArgs {
        McpArgs {
            dir: dir.to_string_lossy().into_owned(),
            allow_readonly_query: false,
            url: None,
            driver: None,
            database: None,
            host: None,
            port: None,
            username: None,
        }
    }

    fn sample_snapshot() -> ScanSnapshot {
        ScanSnapshot {
            catalog: Catalog {
                foreign_keys: Default::default(),
                tables: vec![
                    TableMeta {
                        name: "orders".to_string(),
                        kind: "table".to_string(),
                        comment: Some("Customer orders".to_string()),
                        columns: vec![
                            ColumnMeta {
                                name: "id".to_string(),
                                data_type: "BIGINT".to_string(),
                                nullable: false,
                                comment: Some("Order ID".to_string()),
                                primary_key: true,
                                unique: false,
                                comment_source: Some("source_db".to_string()),
                            },
                            ColumnMeta {
                                name: "amount".to_string(),
                                data_type: "DECIMAL".to_string(),
                                nullable: false,
                                comment: Some("Gross order total".to_string()),
                                primary_key: false,
                                unique: false,
                                comment_source: Some("source_db".to_string()),
                            },
                        ],
                    },
                    TableMeta {
                        name: "tmp_orders_debug".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![ColumnMeta {
                            name: "id".to_string(),
                            data_type: "INT".to_string(),
                            nullable: true,
                            comment: None,
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        }],
                    },
                ],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        }
    }

    fn sample_registry() -> RegistryDocument {
        RegistryDocument {
            schema_version: SCHEMA_VERSION.to_string(),
            concepts: vec![Concept {
                id: "concept_gmv".to_string(),
                name: "Gross Merchandise Value".to_string(),
                kind: "measure".to_string(),
                entity: Some("orders".to_string()),
                definition: Some("Total pre-discount order amount".to_string()),
                aliases: vec!["GMV".to_string(), "gross_amount".to_string()],
                status: AssetStatus::Confirmed,
                confidence: None,
            }],
            field_mappings: vec![FieldMapping {
                field: ColumnRef {
                    table: "orders".to_string(),
                    column: "amount".to_string(),
                },
                concept_id: Some("concept_gmv".to_string()),
                status: AssetStatus::Confirmed,
                confidence: None,
                evidence: vec![Evidence {
                    kind: "manual_confirmation".to_string(),
                    summary: "Confirmed by finance".to_string(),
                    source: Some("manual".to_string()),
                    score: None,
                    data_verified: false,
                }],
                draft: None,
            }],
            metrics: vec![
                Metric {
                    id: "metric_sales_amount".to_string(),
                    name: "sales_amount".to_string(),
                    definition: Some("Confirmed net sales".to_string()),
                    expression: "SUM(amount)".to_string(),
                    sources: vec!["monthly_report".to_string()],
                    status: AssetStatus::Confirmed,
                    confidence: None,
                },
                Metric {
                    id: "metric_refund_rate".to_string(),
                    name: "refund_rate".to_string(),
                    definition: None,
                    expression: "COUNT(refund_id) / COUNT(*)".to_string(),
                    sources: vec!["refund_report".to_string()],
                    status: AssetStatus::Conflict,
                    confidence: None,
                },
            ],
            issues: vec![
                Issue {
                    id: "issue_metric_conflict_1".to_string(),
                    kind: "metric_conflict".to_string(),
                    severity: "medium".to_string(),
                    evidence: vec![Evidence {
                        kind: "expression".to_string(),
                        summary: "SUM(amount) @ orders (monthly_report)".to_string(),
                        source: Some("monthly_report".to_string()),
                        score: None,
                        data_verified: false,
                    }],
                    status: AssetStatus::Conflict,
                    source: Some("monthly_report".to_string()),
                },
                Issue {
                    id: "issue_resolved_1".to_string(),
                    kind: "same_comment_different_data".to_string(),
                    severity: "high".to_string(),
                    evidence: vec![
                        Evidence {
                            kind: "data_features".to_string(),
                            summary: "orders.amount vs refunds.amount".to_string(),
                            source: Some("orders".to_string()),
                            score: None,
                            data_verified: true,
                        },
                        Evidence {
                            kind: "issue_resolution".to_string(),
                            summary: "Resolved by owner".to_string(),
                            source: Some("manual".to_string()),
                            score: None,
                            data_verified: false,
                        },
                    ],
                    status: AssetStatus::Confirmed,
                    source: Some("orders".to_string()),
                },
            ],
            sources: vec![RegistrySource::from_document(
                &SqlDocument {
                    source_kind: SourceKind::SqlFile,
                    source_name: "monthly_report".to_string(),
                    relative_path: Some("monthly_report.sql".to_string()),
                    dialect: "sqlite".to_string(),
                    text: String::new(),
                },
                SOURCE_COVERED,
                None,
            )],
            coverage: CoverageInfo::default(),
        }
    }

    fn parse_tool_json(response: &Value) -> Value {
        let text = response["result"]["content"][0]["text"].as_str().unwrap();
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn mcp_fails_fast_on_missing_or_empty_directory() {
        let runtime = test_runtime();
        let root = temp_dir("empty");
        assert!(McpServer::from_args(&runtime, &default_args(&root)).is_err());
        fs::create_dir_all(&root).unwrap();
        let err = McpServer::from_args(&runtime, &default_args(&root))
            .err()
            .unwrap()
            .to_string();
        assert!(err.contains("no dbcanon context files"), "{err}");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn mcp_stdio_lifecycle_and_five_readonly_tools_work_without_credentials() {
        let root = temp_dir("stdio");
        let paths = ProjectPaths::new(&root);
        paths
            .save_scan_inputs(
                &ProjectMeta::new(DriverKind::Sqlite),
                &sample_snapshot(),
                &StoredSqlDocuments::default(),
            )
            .unwrap();
        paths.save_registry(&sample_registry()).unwrap();

        let runtime = test_runtime();
        let server = McpServer::from_args(&runtime, &default_args(&root)).unwrap();

        let input = [
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"list_tables","arguments":{}}}"#,
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"list_tables","arguments":{"include_temporary":true}}}"#,
            r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"describe_table","arguments":{"table":"orders"}}}"#,
            r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"search_semantics","arguments":{"query":"GMV"}}}"#,
            r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"get_traps","arguments":{}}}"#,
            r#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"get_traps","arguments":{"include_resolved":true}}}"#,
            r#"{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"get_metrics","arguments":{"status":"confirmed"}}}"#,
            r#"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"query_readonly","arguments":{"sql":"SELECT 1"}}}"#,
            r#"{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"describe_table","arguments":{}}}"#,
            r#"{"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"describe_table","arguments":{"table":"missing_tbl"}}}"#,
            "not valid json",
        ]
        .join("\n");

        let mut output = Vec::new();
        server
            .serve_stdio(Cursor::new(input.as_bytes()), &mut output)
            .unwrap();

        let lines: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();

        assert_eq!(lines.len(), 14);
        assert_eq!(lines[0]["id"], 1);
        assert_eq!(lines[0]["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(lines[0]["result"]["serverInfo"]["name"], "dbcanon");

        assert_eq!(lines[1]["id"], 2);
        assert_eq!(lines[1]["result"], json!({}));

        assert_eq!(lines[2]["id"], 3);
        let tool_names: Vec<&str> = lines[2]["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            tool_names,
            vec![
                "list_tables",
                "describe_table",
                "search_semantics",
                "get_traps",
                "get_metrics"
            ]
        );

        let list_default = parse_tool_json(&lines[3]);
        assert_eq!(list_default["total"], 1);
        assert_eq!(list_default["hidden_temporary"], 1);
        assert_eq!(list_default["tables"][0]["name"], "orders");

        let list_all = parse_tool_json(&lines[4]);
        assert_eq!(list_all["total"], 2);

        let desc = parse_tool_json(&lines[5]);
        assert_eq!(desc["table"]["name"], "orders");
        assert_eq!(
            desc["table"]["columns"][1]["concept_name"],
            "Gross Merchandise Value"
        );
        assert_eq!(desc["table"]["columns"][1]["semantic_status"], "confirmed");

        let search = parse_tool_json(&lines[6]);
        assert_eq!(search["concepts"].as_array().unwrap().len(), 1);
        assert_eq!(search["concepts"][0]["id"], "concept_gmv");

        let traps_open = parse_tool_json(&lines[7]);
        assert_eq!(traps_open["total"], 2);
        let traps_all = parse_tool_json(&lines[8]);
        assert_eq!(traps_all["total"], 3);

        let metrics = parse_tool_json(&lines[9]);
        assert_eq!(metrics["total"], 1);
        assert_eq!(metrics["metrics"][0]["name"], "sales_amount");

        assert_eq!(lines[10]["id"], 11);
        assert_eq!(lines[10]["error"]["code"], ERR_METHOD_NOT_FOUND);

        assert_eq!(lines[11]["id"], 12);
        assert_eq!(lines[11]["error"]["code"], ERR_INVALID_PARAMS);

        assert_eq!(lines[12]["id"], 13);
        assert_eq!(lines[12]["result"]["isError"], true);

        assert_eq!(lines[13]["error"]["code"], ERR_PARSE_ERROR);

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn mcp_loads_from_assets_generate_and_knowledge_fallback_dirs() {
        let root = temp_dir("assets-and-kb");
        let assets_dir = root.join("assets");
        let snapshot = sample_snapshot();
        let request = AssetRequest {
            snapshot: &snapshot,
            documents: &[],
            routine_dialect: "sqlite",
            source_kind: SOURCE_SNAPSHOT_FILE,
            source_label: "snapshot.json",
            notes: Vec::new(),
            include_temporary: false,
            annotations: &[],
            lang: ExportLang::En,
            targets: Vec::new(),
        };
        generate_assets(&request, &assets_dir).unwrap();

        let runtime = test_runtime();
        let assets_server = McpServer::from_args(&runtime, &default_args(&assets_dir)).unwrap();
        let desc = assets_server
            .handle_line(
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"describe_table","arguments":{"table":"orders"}}}"#,
            )
            .unwrap();
        let body = parse_tool_json(&desc);
        assert_eq!(body["table"]["name"], "orders");
        assert!(body["markdown"].as_str().unwrap().contains("orders"));

        let kb_dir = assets_dir.join("knowledge");
        let kb_server = McpServer::from_args(&runtime, &default_args(&kb_dir)).unwrap();
        let list = kb_server
            .handle_line(
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"list_tables","arguments":{}}}"#,
            )
            .unwrap();
        let list_body = parse_tool_json(&list);
        assert_eq!(list_body["total"], 1);
        assert_eq!(list_body["tables"][0]["name"], "orders");

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn mcp_allow_readonly_query_fails_fast_without_target_or_driver() {
        let root = temp_dir("readonly-fail");
        let paths = ProjectPaths::new(&root);
        paths
            .save_scan_inputs(
                &ProjectMeta::new(DriverKind::Sqlite),
                &sample_snapshot(),
                &StoredSqlDocuments::default(),
            )
            .unwrap();
        let runtime = test_runtime();

        let no_target = McpArgs {
            allow_readonly_query: true,
            ..default_args(&root)
        };
        assert!(McpServer::from_args(&runtime, &no_target).is_err());

        let unknown_driver = McpArgs {
            allow_readonly_query: true,
            driver: Some("oracle".to_string()),
            database: Some("sales".to_string()),
            ..default_args(&root)
        };
        assert!(McpServer::from_args(&runtime, &unknown_driver).is_err());

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn mcp_allow_readonly_query_enforces_ast_whitelist_and_executes_sqlite() {
        let root = temp_dir("readonly-sqlite");
        let paths = ProjectPaths::new(&root);
        let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let schema = fs::read_to_string(fixtures.join("fixtures/messy-demo/schema.sql")).unwrap();
        let seed = fs::read_to_string(fixtures.join("fixtures/messy-demo/seed.sql")).unwrap();
        let (db_path, _db_guard) =
            dbcanon_driver_sqlite::build_test_database("mcp-ro", &schema, &seed);

        paths
            .save_scan_inputs(
                &ProjectMeta::new(DriverKind::Sqlite),
                &sample_snapshot(),
                &StoredSqlDocuments::default(),
            )
            .unwrap();
        paths
            .save_connection(&ProjectConnection::new(ConnectionConfig {
                name: "local-sqlite".to_string(),
                db_type: DriverKind::Sqlite,
                database: Some(db_path.to_string_lossy().into_owned()),
                host: None,
                port: None,
                username: None,
            }))
            .unwrap();

        let runtime = test_runtime();
        let args = McpArgs {
            allow_readonly_query: true,
            ..default_args(&root)
        };
        let server = McpServer::from_args(&runtime, &args).unwrap();

        let tools_resp = server
            .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
            .unwrap();
        let names: Vec<&str> = tools_resp["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"query_readonly"), "{names:?}");

        let select_resp = server
            .handle_line(
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"query_readonly","arguments":{"sql":"SELECT COUNT(*) AS cnt FROM orders","max_rows":10,"timeout_seconds":5}}}"#,
            )
            .unwrap();
        assert_eq!(select_resp["result"]["isError"], false);
        let result_body = parse_tool_json(&select_resp);
        assert_eq!(result_body["columns"][0]["name"], "cnt");
        assert!(!result_body["rows"].as_array().unwrap().is_empty());

        for unsafe_sql in [
            "DELETE FROM orders",
            "DROP TABLE orders",
            "SELECT pg_sleep(5)",
            "SELECT 1; DROP TABLE orders",
        ] {
            let call = json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "query_readonly",
                    "arguments": { "sql": unsafe_sql }
                }
            });
            let rejected = server.handle_value(call).unwrap();
            assert_eq!(rejected["result"]["isError"], true, "{unsafe_sql}");
        }

        let bad_rows = server
            .handle_line(
                r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"query_readonly","arguments":{"sql":"SELECT 1","max_rows":0}}}"#,
            )
            .unwrap();
        assert_eq!(bad_rows["error"]["code"], ERR_INVALID_PARAMS);

        let clamped = server
            .handle_line(
                r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"query_readonly","arguments":{"sql":"SELECT 1 AS ok","max_rows":5000,"timeout_seconds":99}}}"#,
            )
            .unwrap();
        assert_eq!(clamped["result"]["isError"], false);

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn mcp_falls_back_to_standalone_tables_markdown_directory() {
        let root = temp_dir("tables-md-only");
        let tables_dir = root.join("tables");
        fs::create_dir_all(&tables_dir).unwrap();
        fs::write(
            tables_dir.join("payments.md"),
            "# payments\n\n- Table: payments\n- Kind: table\n- Table Comment: Payment ledger\n\n| # | Column | Data Type | Nullable | Comment | Same-Name Tables | Keys | Comment Source | Confirmed Concept |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- |\n| 1 | id | BIGINT | No | Payment ID | 1 | PK | Source DB | ∅ |\n| 2 | amount | DECIMAL | No | Captured amount | 1 | ∅ | Source DB | ∅ |\n",
        )
        .unwrap();

        let runtime = test_runtime();
        let server = McpServer::from_args(&runtime, &default_args(&root)).unwrap();
        let desc = server
            .handle_line(
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"describe_table","arguments":{"table":"payments"}}}"#,
            )
            .unwrap();
        let body = parse_tool_json(&desc);
        assert_eq!(body["table"]["name"], "payments");
        assert_eq!(body["table"]["comment"], "Payment ledger");
        assert_eq!(body["table"]["primary_key"], json!(["id"]));
        assert_eq!(body["table"]["columns"].as_array().unwrap().len(), 2);
        assert_eq!(body["table"]["columns"][1]["name"], "amount");

        fs::remove_dir_all(&root).unwrap();
    }
}
