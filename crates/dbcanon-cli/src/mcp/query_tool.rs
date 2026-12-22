use std::ffi::OsStr;
use std::path::Path;

use dbcanon_core::project::ProjectPaths;
use dbcanon_driver::QueryExecutionContext;
use dbcanon_sql::check_readonly_sql;
use dbcanon_sql::dialect::SqlDialect;
use dbcanon_types::{ConnectionTarget, QueryLimits};
use serde_json::{Map, Value};

use super::handlers::{optional_positive_int_arg, required_string_arg};
use super::protocol::{
    jsonrpc_error, tool_result_error, tool_result_ok, ERR_INVALID_PARAMS, ERR_METHOD_NOT_FOUND,
};
use super::*;
use crate::connection_args::{unknown_driver_message, ScanConnectionArgs};

const MAX_QUERY_ROWS: u32 = 1000;
const DEFAULT_QUERY_ROWS: u32 = 1000;
const MAX_QUERY_TIMEOUT_SECONDS: u32 = 30;
const DEFAULT_QUERY_TIMEOUT_SECONDS: u32 = 10;
const MAX_QUERY_RESULT_BYTES: u64 = 2 * 1024 * 1024;

impl<'a> McpServer<'a> {
    pub(super) fn call_query_readonly(&self, req_id: Value, args: &Map<String, Value>) -> Value {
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

pub(super) fn resolve_readonly_engine(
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
    if matches!(
        dir.file_name().and_then(|name| name.to_str()),
        Some("knowledge") | Some("知识库")
    ) {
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
