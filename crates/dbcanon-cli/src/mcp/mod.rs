use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::Args;
use dbcanon_core::lineage::model::LineageGraph;
use dbcanon_driver::Driver;
use dbcanon_export::ai_kb::AiKbChunk;
use dbcanon_sql::dialect::SqlDialect;
use dbcanon_types::governance::GovernanceDocument;
use dbcanon_types::schema::{SchemaTable, SchemaTrap};
use dbcanon_types::{Concept, ForeignKey, Metric, ScanSnapshot};

use crate::CliResult;

mod active_tools;
mod ai_tools;
pub(crate) mod asset_tools;
mod catalog;
mod context;
mod enterprise_tools;
mod governance_tools;
mod handlers;
mod kb_tools;
mod lineage_tools;
mod protocol;
mod query_tool;
mod resources;
mod schema;
mod standards_tools;
#[cfg(test)]
mod tests;
pub(crate) mod write_tools;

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
    #[arg(
        long,
        help = "Print available MCP tools, resources, prompts and project assets as JSON and exit."
    )]
    pub list_tools: bool,
    #[arg(long, help = "Pretty-print JSON tool results instead of compact JSON.")]
    pub pretty: bool,
    #[arg(
        long,
        help = "Run an in-process MCP handshake check and print structured JSON summary."
    )]
    pub verify: bool,
}

#[derive(Debug, Clone)]
struct McpContext {
    root_dir: PathBuf,
    tables: Vec<SchemaTable>,
    concepts: Vec<Concept>,
    metrics: Vec<Metric>,
    traps: Vec<SchemaTrap>,
    table_markdowns: BTreeMap<String, String>,
    table_notes: HashMap<String, String>,
    traps_md: Option<String>,
    llms_txt: Option<String>,
    governance: GovernanceDocument,
    governance_split_mode: bool,
    foreign_keys: Vec<ForeignKey>,
    snapshot: Option<ScanSnapshot>,
    ai_kb_chunks: Vec<AiKbChunk>,
    downstream: Option<dbcanon_export::impact::DownstreamReport>,
    lineage_graphs: Vec<LineageGraph>,
    fingerprint: u64,
}

struct ReadonlyQueryEngine {
    driver: Arc<dyn Driver>,
    dialect: SqlDialect,
}

pub struct McpServer<'a> {
    runtime: &'a tokio::runtime::Runtime,
    context: McpContext,
    readonly: Option<ReadonlyQueryEngine>,
    pretty: bool,
}

pub fn run_mcp(runtime: &tokio::runtime::Runtime, args: McpArgs) -> CliResult {
    let mut server = McpServer::from_args(runtime, &args)?;
    if args.verify {
        let report = server.verify_json();
        println!("{}", serde_json::to_string_pretty(&report)?);
        if report.get("ok").and_then(serde_json::Value::as_bool) != Some(true) {
            return Err("mcp verification failed".into());
        }
        return Ok(());
    }
    if args.list_tools {
        let tools = server.tool_definitions();
        let resource_list = server.list_resources_json();
        let prompt_list = server.list_prompts_json();
        let assets = server.build_project_assets_json();
        let summary = serde_json::json!({
            "tool_count": tools.len(),
            "tools": tools,
            "resource_count": resource_list.as_array().map(|a| a.len()).unwrap_or(0),
            "prompts": prompt_list,
            "assets": assets,
        });
        println!("{}", serde_json::to_string_pretty(&summary)?);
        return Ok(());
    }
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
            Some(query_tool::resolve_readonly_engine(dir, args)?)
        } else {
            None
        };
        Ok(Self {
            runtime,
            context,
            readonly,
            pretty: args.pretty,
        })
    }

    pub(super) fn verify_json(&mut self) -> serde_json::Value {
        use serde_json::{json, Value};
        let mut warnings: Vec<String> = Vec::new();

        let init_resp = self.handle_value(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "dbcanon-verify", "version": env!("CARGO_PKG_VERSION") }
            }
        }));
        let init_ok = init_resp
            .as_ref()
            .and_then(|v| v.get("result"))
            .and_then(|r| r.get("serverInfo"))
            .is_some();
        if !init_ok {
            warnings.push("initialize handshake failed".to_string());
        }

        let tools_resp = self.handle_value(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        }));
        let tool_count = tools_resp
            .as_ref()
            .and_then(|v| v.get("result"))
            .and_then(|r| r.get("tools"))
            .and_then(Value::as_array)
            .map(|a| a.len())
            .unwrap_or(0);
        if tool_count == 0 {
            warnings.push("tools/list returned 0 tools".to_string());
        }

        let resources_resp = self.handle_value(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "resources/list",
            "params": {}
        }));
        let resource_count = resources_resp
            .as_ref()
            .and_then(|v| v.get("result"))
            .and_then(|r| r.get("resources"))
            .and_then(Value::as_array)
            .map(|a| a.len())
            .unwrap_or(0);
        if resource_count == 0 {
            warnings.push("resources/list returned 0 resources".to_string());
        }

        let prompts_resp = self.handle_value(json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "prompts/list",
            "params": {}
        }));
        let prompt_count = prompts_resp
            .as_ref()
            .and_then(|v| v.get("result"))
            .and_then(|r| r.get("prompts"))
            .and_then(Value::as_array)
            .map(|a| a.len())
            .unwrap_or(0);
        if prompt_count == 0 {
            warnings.push("prompts/list returned 0 prompts".to_string());
        }

        let assets_resp = self.handle_value(json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "get_project_assets",
                "arguments": {}
            }
        }));
        let assets_ok = assets_resp
            .as_ref()
            .and_then(|v| v.get("result"))
            .and_then(|r| r.get("isError"))
            .and_then(Value::as_bool)
            == Some(false);
        let assets: Value = if assets_ok {
            assets_resp
                .as_ref()
                .and_then(|v| v.get("result"))
                .and_then(|r| r.get("content"))
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
                .and_then(|c| c.get("text"))
                .and_then(Value::as_str)
                .and_then(|txt| serde_json::from_str::<Value>(txt).ok())
                .unwrap_or(Value::Null)
        } else {
            warnings.push("tools/call get_project_assets failed".to_string());
            Value::Null
        };

        let table_count = assets["catalog"]["table_count"]
            .as_u64()
            .unwrap_or(self.context.tables.len() as u64);
        let lineage_graph_count = assets["lineage"]["saved_graph_count"]
            .as_u64()
            .unwrap_or(self.context.lineage_graphs.len() as u64);
        let cleaning_rule_count = assets["lineage"]["cleaning_rules_count"]
            .as_u64()
            .unwrap_or(0);
        let saved_sql_count = assets["saved_sql"]["count"].as_u64().unwrap_or(0);
        let open_ai_request_count = assets["ai_requests"]["open_count"].as_u64().unwrap_or(0);
        let waiver_count = assets["governance"]["waivers_count"].as_u64().unwrap_or(0);
        let patrol_run_count = assets["patrol"]["archive_count"].as_u64().unwrap_or(0);
        let semantic_mismatch_count = assets["semantic_audit"]["mismatch_count"]
            .as_u64()
            .unwrap_or(0);

        if assets["catalog"]["snapshot_exists"].as_bool() == Some(false) {
            warnings
                .push("snapshot.json not found; using exported schema/registry/tables".to_string());
        }
        if open_ai_request_count > 0 {
            warnings.push(format!(
                "{open_ai_request_count} open AI review request(s) pending"
            ));
        }

        let ok = init_ok && tool_count > 0 && resource_count > 0 && prompt_count > 0 && assets_ok;
        let project_root = self.context.project_root();

        json!({
            "ok": ok,
            "cli_version": env!("CARGO_PKG_VERSION"),
            "project_dir": project_root.to_string_lossy(),
            "tool_count": tool_count,
            "resource_count": resource_count,
            "prompt_count": prompt_count,
            "table_count": table_count,
            "lineage_graph_count": lineage_graph_count,
            "cleaning_rule_count": cleaning_rule_count,
            "saved_sql_count": saved_sql_count,
            "open_ai_request_count": open_ai_request_count,
            "waiver_count": waiver_count,
            "patrol_run_count": patrol_run_count,
            "semantic_mismatch_count": semantic_mismatch_count,
            "warnings": warnings,
        })
    }
}
