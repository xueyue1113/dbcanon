use clap::Args;
use dbcanon_types::DbCanonError;

use crate::CliResult;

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
    #[arg(long, value_name = "DRIVER", help = "Database type for --allow-readonly-query.")]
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

pub fn run_mcp(_runtime: &tokio::runtime::Runtime, args: McpArgs) -> CliResult {
    let _ = args;
    Err(DbCanonError::NotImplemented("dbcanon mcp is not implemented yet".to_string()).into())
}
