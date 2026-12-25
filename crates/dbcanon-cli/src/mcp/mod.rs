use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::Args;
use dbcanon_driver::Driver;
use dbcanon_export::ai_kb::AiKbChunk;
use dbcanon_sql::dialect::SqlDialect;
use dbcanon_types::governance::GovernanceDocument;
use dbcanon_types::schema::{SchemaTable, SchemaTrap};
use dbcanon_types::{Concept, ForeignKey, Metric, ScanSnapshot};

use crate::CliResult;

mod active_tools;
mod ai_tools;
mod catalog;
mod context;
mod enterprise_tools;
mod governance_tools;
mod handlers;
mod kb_tools;
mod lineage_tools;
mod protocol;
mod query_tool;
mod schema;
mod standards_tools;
#[cfg(test)]
mod tests;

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

#[derive(Debug, Clone)]
struct McpContext {
    root_dir: PathBuf,
    tables: Vec<SchemaTable>,
    concepts: Vec<Concept>,
    metrics: Vec<Metric>,
    traps: Vec<SchemaTrap>,
    table_markdowns: BTreeMap<String, String>,
    traps_md: Option<String>,
    llms_txt: Option<String>,
    governance: GovernanceDocument,
    foreign_keys: Vec<ForeignKey>,
    snapshot: Option<ScanSnapshot>,
    ai_kb_chunks: Vec<AiKbChunk>,
    downstream: Option<dbcanon_export::impact::DownstreamReport>,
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
            Some(query_tool::resolve_readonly_engine(dir, args)?)
        } else {
            None
        };
        Ok(Self {
            runtime,
            context,
            readonly,
        })
    }
}
