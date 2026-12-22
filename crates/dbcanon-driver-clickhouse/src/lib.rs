mod config;
pub mod ident;
pub mod json_compact;
pub mod sql;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use dbcanon_driver::{
    bounds_allowed, enum_distribution, low_cardinality_threshold, DatabaseCancelFuture,
    DatabaseCancelHook, Driver, DriverFactory, QueryExecutionContext,
};
use dbcanon_sql::{check_readonly_sql, dialect::SqlDialect};
use dbcanon_types::{
    Catalog, ColumnMeta, ColumnProfile, ConnectionStatus, ConnectionTarget, DbCanonError,
    DriverInfo, DriverKind, EnumValue, ForeignKeys, ProfileRequest, QueryLimits, QueryResult,
    QueryResultView, Routine, TableMeta, TableProfile, TruncationReason,
};
use reqwest::Client;

pub use config::{
    ClickHouseConnectSettings, ClickHouseSslMode, CLICKHOUSE_HTTPS_PORT, CLICKHOUSE_HTTP_PORT,
    PASSWORD_ENV, SSL_MODE_ENV,
};
pub use ident::{qualified, quote_identifier, string_literal};

pub const CONNECT_TIMEOUT_SECONDS: u64 = 15;
pub const METADATA_TIMEOUT_SECONDS: u32 = 30;
pub const METADATA_ROW_LIMIT: usize = 500_000;
pub const BOUND_VALUE_MAX_CHARS: usize = 128;

static QUERY_SEQ: AtomicU64 = AtomicU64::new(1);

pub fn kind() -> DriverKind {
    DriverKind::ClickHouse
}

pub fn driver_info() -> DriverInfo {
    DriverInfo {
        kind: DriverKind::ClickHouse,
        name: "clickhouse".to_string(),
        description: "ClickHouse via the HTTP JSONCompact interface (read-only catalog, \
                      view definitions, aggregate profiles and guarded queries)"
            .to_string(),
        default_port: DriverKind::ClickHouse.default_port(),
    }
}

fn shared_http_client() -> Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            Client::builder()
                .connect_timeout(Duration::from_secs(CONNECT_TIMEOUT_SECONDS))
                .pool_idle_timeout(Duration::from_secs(90))
                .build()
                .unwrap_or_else(|_| Client::new())
        })
        .clone()
}

fn next_query_id() -> String {
    let seq = QUERY_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("dbcanon-{}-{seq}-{nanos}", std::process::id())
}

#[derive(Clone)]
pub struct ClickHouseDriver {
    settings: ClickHouseConnectSettings,
    client: Client,
}

pub type SharedClickHouseDriver = Arc<ClickHouseDriver>;

impl ClickHouseDriver {
    pub fn new(settings: ClickHouseConnectSettings) -> Self {
        Self {
            settings,
            client: shared_http_client(),
        }
    }

    pub fn with_client(settings: ClickHouseConnectSettings, client: Client) -> Self {
        Self { settings, client }
    }

    pub fn settings(&self) -> &ClickHouseConnectSettings {
        &self.settings
    }

    pub fn describe(&self) -> String {
        self.settings.describe()
    }

    fn redact_error(&self, context: &str, detail: impl std::fmt::Display) -> DbCanonError {
        DbCanonError::Database(self.settings.redact(&format!(
            "{context} on {}: {detail}",
            self.settings.endpoint()
        )))
    }

    async fn execute_http_json_compact(
        &self,
        statement: &str,
        timeout_seconds: u32,
        query_id: Option<&str>,
        max_result_rows: Option<u32>,
    ) -> Result<json_compact::JsonCompactResponse, DbCanonError> {
        let timeout = Duration::from_secs(u64::from(timeout_seconds.max(1)));
        let body = format!(
            "{}\nFORMAT JSONCompact",
            ident::strip_trailing_semicolon(statement)
        );
        let mut params: Vec<(&str, String)> = vec![
            ("database", self.settings.database().to_string()),
            ("readonly", "1".to_string()),
            (
                "cancel_http_readonly_queries_on_client_close",
                "1".to_string(),
            ),
            ("output_format_json_quote_64bit_integers", "1".to_string()),
            ("max_execution_time", timeout_seconds.max(1).to_string()),
        ];
        if let Some(id) = query_id {
            params.push(("query_id", id.to_string()));
        }
        if let Some(rows) = max_result_rows {
            params.push(("max_result_rows", rows.saturating_add(1).to_string()));
            params.push(("result_overflow_mode", "break".to_string()));
        }

        let mut request = self
            .client
            .post(self.settings.base_url())
            .query(&params)
            .header("X-ClickHouse-User", self.settings.username())
            .header("Content-Type", "text/plain; charset=utf-8")
            .timeout(timeout)
            .body(body);
        if !self.settings.password().is_empty() {
            request = request.header("X-ClickHouse-Key", self.settings.password());
        }

        let response = request
            .send()
            .await
            .map_err(|error| self.redact_error("clickhouse HTTP request failed", error))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|error| self.redact_error("clickhouse response read failed", error))?;
        if !status.is_success() {
            let trimmed = text.trim();
            let detail = if trimmed.is_empty() {
                format!("HTTP {status}")
            } else {
                format!("HTTP {status}: {}", truncate_chars(trimmed, 400))
            };
            return Err(self.redact_error("clickhouse query failed", detail));
        }
        json_compact::parse_json_compact_response(&text)
    }

    async fn collect_metadata(
        &self,
        statement: &str,
    ) -> Result<Vec<Vec<Option<String>>>, DbCanonError> {
        let response = self
            .execute_http_json_compact(statement, METADATA_TIMEOUT_SECONDS, None, None)
            .await?;
        json_compact::json_compact_to_metadata_rows(response, METADATA_ROW_LIMIT)
    }

    async fn kill_query(&self, query_id: &str) -> Option<bool> {
        let Ok(statement) = sql::kill_query_sql(query_id) else {
            return Some(false);
        };
        let mut request = self
            .client
            .post(self.settings.base_url())
            .query(&[("database", self.settings.database())])
            .header("X-ClickHouse-User", self.settings.username())
            .timeout(Duration::from_secs(CONNECT_TIMEOUT_SECONDS))
            .body(statement);
        if !self.settings.password().is_empty() {
            request = request.header("X-ClickHouse-Key", self.settings.password());
        }
        match request.send().await {
            Ok(resp) => Some(resp.status().is_success()),
            Err(_) => Some(false),
        }
    }

    pub async fn test_connection(&self) -> Result<ConnectionStatus, DbCanonError> {
        let rows = self.collect_metadata(sql::TEST_SQL).await?;
        let version = rows
            .first()
            .and_then(|row| optional_text(row, 0))
            .unwrap_or_default();
        if version.trim().is_empty() {
            return Err(DbCanonError::Database(format!(
                "ClickHouse HTTP at {} answered SELECT version() with an empty value",
                self.settings.endpoint()
            )));
        }
        Ok(ConnectionStatus {
            ok: true,
            message: format!(
                "ClickHouse HTTP at {} responded read-only: {version}",
                self.settings.endpoint()
            ),
        })
    }

    pub async fn read_catalog(&self) -> Result<Catalog, DbCanonError> {
        let database = self.settings.database().to_string();
        let table_rows = self
            .collect_metadata(&sql::catalog_tables_sql(&database)?)
            .await?;
        if table_rows.is_empty() {
            let db_rows = self
                .collect_metadata(&sql::database_exists_sql(&database)?)
                .await?;
            let exists = db_rows
                .first()
                .and_then(|row| field(row, 0))
                .and_then(parse_count)
                .map(|count| count > 0)
                .unwrap_or(false);
            if !exists {
                return Err(DbCanonError::InvalidInput(format!(
                    "clickhouse database not found: {database}"
                )));
            }
            return Ok(Catalog {
                tables: Vec::new(),
                foreign_keys: clickhouse_foreign_keys(),
            });
        }

        let column_rows = self
            .collect_metadata(&sql::catalog_columns_sql(&database)?)
            .await?;
        let mut columns_by_table: HashMap<String, Vec<ColumnMeta>> = HashMap::new();
        for row in column_rows {
            let Some(table_name) = optional_text(&row, 0) else {
                continue;
            };
            let Some(col_name) = optional_text(&row, 1) else {
                continue;
            };
            let data_type = optional_text(&row, 2).unwrap_or_else(|| "String".to_string());
            let primary_key = field(&row, 3).map(|flag| flag == "1").unwrap_or(false);
            let comment = optional_text(&row, 4);
            let nullable = json_compact::is_nullable_ch_type(&data_type);
            columns_by_table
                .entry(table_name)
                .or_default()
                .push(ColumnMeta {
                    name: col_name,
                    data_type,
                    nullable,
                    comment,
                    primary_key,
                    unique: false,
                    comment_source: None,
                });
        }

        let mut tables = Vec::with_capacity(table_rows.len());
        for row in table_rows {
            let Some(name) = optional_text(&row, 0) else {
                continue;
            };
            let engine = field(&row, 1).unwrap_or("");
            let comment = optional_text(&row, 2);
            let columns = columns_by_table.remove(&name).unwrap_or_default();
            tables.push(TableMeta {
                name,
                kind: map_table_kind(engine).to_string(),
                comment,
                columns,
            });
        }

        Ok(Catalog {
            tables,
            foreign_keys: clickhouse_foreign_keys(),
        })
    }

    pub async fn read_routines(&self) -> Result<Vec<Routine>, DbCanonError> {
        let database = self.settings.database().to_string();
        let rows = self
            .collect_metadata(&sql::routines_sql(&database)?)
            .await?;
        let mut routines = Vec::with_capacity(rows.len());
        for row in rows {
            let Some(name) = optional_text(&row, 0) else {
                continue;
            };
            let engine = field(&row, 1).unwrap_or("View");
            let sql_text = optional_text(&row, 2);
            let unavailable_reason = if sql_text.is_none() {
                Some("create_table_query was empty in system.tables".to_string())
            } else {
                None
            };
            routines.push(Routine {
                name,
                kind: map_table_kind(engine).to_string(),
                sql: sql_text,
                unavailable_reason,
            });
        }
        Ok(routines)
    }

    pub async fn read_profile(
        &self,
        request: &ProfileRequest,
    ) -> Result<TableProfile, DbCanonError> {
        let database = self.settings.database().to_string();
        let table = request.table.trim().to_string();
        if table.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "profile table name is required".to_string(),
            ));
        }

        let col_rows = self
            .collect_metadata(&sql::table_columns_sql(&database, &table)?)
            .await?;
        if col_rows.is_empty() {
            return Err(DbCanonError::InvalidInput(format!(
                "clickhouse table not found: {database}.{table}"
            )));
        }

        let mut available_types: HashMap<String, String> = HashMap::new();
        let mut ordered_columns: Vec<String> = Vec::with_capacity(col_rows.len());
        for row in col_rows {
            if let Some(name) = optional_text(&row, 0) {
                let data_type = optional_text(&row, 1).unwrap_or_default();
                available_types.insert(name.clone(), data_type);
                ordered_columns.push(name);
            }
        }

        let target_columns: Vec<String> = if request.columns.is_empty() {
            ordered_columns
        } else {
            let mut seen = HashSet::new();
            let mut filtered = Vec::new();
            for col in &request.columns {
                let trimmed = col.trim();
                if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
                    filtered.push(trimmed.to_string());
                }
            }
            filtered
        };

        let threshold = low_cardinality_threshold(request);
        let mut columns = Vec::with_capacity(target_columns.len());
        let mut reasons: Vec<String> = Vec::new();

        for column in target_columns {
            let Some(data_type) = available_types.get(&column) else {
                reasons.push(format!("column {column} does not exist on {table}"));
                continue;
            };
            let include_bounds = bounds_allowed(data_type);
            let profile_sql = sql::column_profile_sql(&database, &table, &column, include_bounds)?;
            match self.collect_metadata(&profile_sql).await {
                Ok(rows) => {
                    let first = rows.first();
                    let total = first.and_then(|r| field(r, 0)).and_then(parse_count);
                    let non_null = first.and_then(|r| field(r, 1)).and_then(parse_count);
                    let distinct = first.and_then(|r| field(r, 2)).and_then(parse_count);
                    let min_value = first
                        .and_then(|r| optional_text(r, 3))
                        .map(|val| truncate_chars(&val, BOUND_VALUE_MAX_CHARS));
                    let max_value = first
                        .and_then(|r| optional_text(r, 4))
                        .map(|val| truncate_chars(&val, BOUND_VALUE_MAX_CHARS));

                    let null_ratio = match (total, non_null) {
                        (Some(t), Some(nn)) if t > 0 => {
                            let nulls = t.saturating_sub(nn);
                            Some(nulls as f64 / t as f64)
                        }
                        (Some(0), _) => Some(0.0),
                        _ => None,
                    };

                    let enum_values =
                        if distinct.is_some_and(|d| d > 0 && d <= u64::from(threshold)) {
                            self.read_enum_values(&database, &table, &column, threshold)
                                .await
                                .unwrap_or_default()
                        } else {
                            Vec::new()
                        };

                    columns.push(ColumnProfile {
                        column,
                        null_ratio,
                        distinct_count: distinct,
                        min_value,
                        max_value,
                        masked_common_values: Vec::new(),
                        enum_values,
                    });
                }
                Err(error) => {
                    reasons.push(format!("column {column} could not be profiled: {error}"));
                }
            }
        }

        Ok(TableProfile {
            table,
            columns,
            unavailable_reason: if reasons.is_empty() {
                None
            } else {
                Some(reasons.join("; "))
            },
        })
    }

    async fn read_enum_values(
        &self,
        database: &str,
        table: &str,
        column: &str,
        threshold: u32,
    ) -> Result<Vec<EnumValue>, DbCanonError> {
        let rows = self
            .collect_metadata(&sql::column_enum_sql(database, table, column, threshold)?)
            .await?;
        Ok(enum_distribution(
            Some(u64::from(threshold)),
            threshold,
            &rows,
        ))
    }

    pub async fn read_only_query(
        &self,
        statement: &str,
        limits: QueryLimits,
    ) -> Result<QueryResult, DbCanonError> {
        Ok(self
            .read_only_query_with(statement, limits, &QueryExecutionContext::new())
            .await?
            .into_legacy())
    }

    pub async fn read_only_query_with(
        &self,
        statement: &str,
        limits: QueryLimits,
        context: &QueryExecutionContext,
    ) -> Result<QueryResultView, DbCanonError> {
        check_readonly_sql(statement, SqlDialect::ClickHouse).map_err(|reason| {
            DbCanonError::InvalidInput(format!("read-only SQL validation failed: {reason}"))
        })?;
        if !ident::starts_with_read_keyword(statement) {
            return Err(DbCanonError::InvalidInput(
                "only a single read-only SELECT statement is accepted".to_string(),
            ));
        }
        ident::reject_output_override(statement)?;

        let started = tokio::time::Instant::now();
        let timeout_seconds = limits.timeout_seconds.max(1);
        let deadline = started + Duration::from_secs(u64::from(timeout_seconds));
        let query_id = next_query_id();
        context.register_database_cancel(cancel_hook(self.clone(), query_id.clone()));

        let request_fut = self.execute_http_json_compact(
            statement,
            timeout_seconds,
            Some(&query_id),
            Some(limits.max_rows),
        );

        let outcome = tokio::select! {
            biased;
            () = context.cancelled() => {
                let _ = context.cancel_in_database().await;
                context.clear_database_cancel();
                return Err(DbCanonError::Cancelled(
                    "clickhouse query cancelled by the cancel request".to_string(),
                ));
            }
            () = tokio::time::sleep_until(deadline) => {
                let _ = context.cancel_in_database().await;
                context.clear_database_cancel();
                let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                return Ok(QueryResultView {
                    columns: Vec::new(),
                    rows: Vec::new(),
                    truncation: TruncationReason::Timeout,
                    elapsed_ms,
                    has_more: false,
                });
            }
            result = request_fut => result,
        };

        context.clear_database_cancel();
        let response = outcome?;
        let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        Ok(json_compact::json_compact_to_view(
            response, limits, elapsed_ms,
        ))
    }
}

#[async_trait]
impl Driver for ClickHouseDriver {
    fn kind(&self) -> DriverKind {
        DriverKind::ClickHouse
    }

    fn try_from_config(config: &ConnectionTarget) -> Result<Self, DbCanonError> {
        Ok(Self::new(ClickHouseConnectSettings::from_target(config)?))
    }

    fn info(&self) -> DriverInfo {
        driver_info()
    }

    async fn test(&self) -> Result<ConnectionStatus, DbCanonError> {
        self.test_connection().await
    }

    async fn catalog(&self) -> Result<Catalog, DbCanonError> {
        self.read_catalog().await
    }

    async fn routines(&self) -> Result<Vec<Routine>, DbCanonError> {
        self.read_routines().await
    }

    async fn profile(&self, request: ProfileRequest) -> Result<TableProfile, DbCanonError> {
        self.read_profile(&request).await
    }

    async fn execute_readonly(
        &self,
        sql: &str,
        limits: QueryLimits,
    ) -> Result<QueryResult, DbCanonError> {
        self.read_only_query(sql, limits).await
    }

    async fn execute_readonly_with(
        &self,
        sql: &str,
        limits: QueryLimits,
        context: &QueryExecutionContext,
    ) -> Result<QueryResultView, DbCanonError> {
        self.read_only_query_with(sql, limits, context).await
    }
}

pub struct ClickHouseDriverFactory;

impl DriverFactory for ClickHouseDriverFactory {
    fn kind(&self) -> DriverKind {
        DriverKind::ClickHouse
    }

    fn info(&self) -> DriverInfo {
        driver_info()
    }

    fn create(&self, target: &ConnectionTarget) -> Result<Arc<dyn Driver>, DbCanonError> {
        self.create_with_password(target, None)
    }

    fn create_with_password(
        &self,
        target: &ConnectionTarget,
        password: Option<&str>,
    ) -> Result<Arc<dyn Driver>, DbCanonError> {
        dbcanon_driver::ensure_target_kind(target, DriverKind::ClickHouse)?;
        Ok(Arc::new(ClickHouseDriver::new(
            ClickHouseConnectSettings::from_target_with_password(target, password)?,
        )))
    }
}

fn cancel_hook(driver: ClickHouseDriver, query_id: String) -> DatabaseCancelHook {
    Arc::new(move || -> DatabaseCancelFuture {
        let driver = driver.clone();
        let query_id = query_id.clone();
        Box::pin(async move { driver.kill_query(&query_id).await })
    })
}

fn clickhouse_foreign_keys() -> ForeignKeys {
    ForeignKeys {
        constraints: Vec::new(),
        unavailable_reason: Some("ClickHouse does not enforce foreign key constraints".to_string()),
    }
}

fn map_table_kind(engine: &str) -> &'static str {
    match engine.trim() {
        "View" => "view",
        "MaterializedView" => "materialized_view",
        "Dictionary" => "dictionary",
        _ => "table",
    }
}

fn field(row: &[Option<String>], index: usize) -> Option<&str> {
    row.get(index).and_then(|cell| cell.as_deref())
}

fn optional_text(row: &[Option<String>], index: usize) -> Option<String> {
    field(row, index)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn parse_count(text: &str) -> Option<u64> {
    text.trim().parse::<u64>().ok()
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use dbcanon_types::{CellValue, ConnectionConfig};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    fn network_target(db_type: DriverKind, database: &str, port: Option<u16>) -> ConnectionTarget {
        ConnectionTarget {
            config: ConnectionConfig {
                name: "ch-test".to_string(),
                db_type,
                database: Some(database.to_string()),
                host: Some("127.0.0.1".to_string()),
                port,
                username: Some("reader".to_string()),
            },
        }
    }

    async fn spawn_mock_clickhouse(
        handler: impl Fn(String, String) -> (u16, String) + Send + Sync + 'static,
    ) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handler = Arc::new(handler);
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let handler = Arc::clone(&handler);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 16384];
                    let Ok(n) = stream.read(&mut buf).await else {
                        return;
                    };
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let first_line = req.lines().next().unwrap_or("").to_string();
                    let body = req
                        .split_once("\r\n\r\n")
                        .map(|(_, b)| b.to_string())
                        .unwrap_or_default();
                    let (status, payload) = handler(first_line, body);
                    let status_text = match status {
                        200 => "OK",
                        400 => "Bad Request",
                        401 => "Unauthorized",
                        _ => "Internal Server Error",
                    };
                    let response = format!(
                        "HTTP/1.1 {status} {status_text}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                        payload.len()
                    );
                    let _ = stream.write_all(response.as_bytes()).await;
                });
            }
        });
        port
    }

    #[test]
    fn factory_metadata_and_kind_guard_work() {
        assert_eq!(kind(), DriverKind::ClickHouse);
        let info = driver_info();
        assert_eq!(info.kind, DriverKind::ClickHouse);
        assert_eq!(info.name, "clickhouse");
        assert_eq!(info.default_port, Some(8123));

        let factory = ClickHouseDriverFactory;
        let driver = factory
            .create_with_password(
                &network_target(DriverKind::ClickHouse, "analytics", None),
                Some(""),
            )
            .unwrap();
        assert_eq!(driver.kind(), DriverKind::ClickHouse);
        assert!(factory
            .create_with_password(
                &network_target(DriverKind::Mysql, "analytics", Some(3306)),
                Some("")
            )
            .is_err());
    }

    #[tokio::test]
    async fn end_to_end_mock_http_test_catalog_routines_profile_and_query() {
        let port = spawn_mock_clickhouse(|req_line, body| {
            assert!(
                req_line.contains("readonly=1"),
                "every ClickHouse HTTP request must enforce readonly=1: {req_line}"
            );
            if body.contains("SELECT version()") {
                return (
                    200,
                    r#"{"meta":[{"name":"version()","type":"String"}],"data":[["24.8.4.13"]],"rows":1}"#
                        .to_string(),
                );
            }
            if body.contains("FROM system.tables") && body.contains("create_table_query") {
                return (
                    200,
                    r#"{"meta":[{"name":"name","type":"String"},{"name":"engine","type":"String"},{"name":"create_table_query","type":"String"}],"data":[["mv_daily_orders","MaterializedView","CREATE MATERIALIZED VIEW mv_daily_orders AS SELECT * FROM orders"]],"rows":1}"#
                        .to_string(),
                );
            }
            if body.contains("FROM system.tables") {
                return (
                    200,
                    r#"{"meta":[{"name":"name","type":"String"},{"name":"engine","type":"String"},{"name":"comment","type":"String"}],"data":[["orders","MergeTree","Order events"],["mv_daily_orders","MaterializedView","Daily rollup"]],"rows":2}"#
                        .to_string(),
                );
            }
            if body.contains("FROM system.columns") && body.contains("is_in_primary_key") {
                return (
                    200,
                    r#"{"meta":[{"name":"table","type":"String"},{"name":"name","type":"String"},{"name":"type","type":"String"},{"name":"is_in_primary_key","type":"UInt8"},{"name":"comment","type":"String"}],"data":[["orders","order_id","UInt64",1,"Primary key"],["orders","status","LowCardinality(Nullable(String))",0,"Order status"]],"rows":2}"#
                        .to_string(),
                );
            }
            if body.contains("FROM system.columns") && body.contains("table = 'orders'") {
                return (
                    200,
                    r#"{"meta":[{"name":"name","type":"String"},{"name":"type","type":"String"}],"data":[["order_id","UInt64"],["status","LowCardinality(Nullable(String))"]],"rows":2}"#
                        .to_string(),
                );
            }
            if body.contains("uniqExact(`order_id`)") {
                return (
                    200,
                    r#"{"meta":[{"name":"c","type":"UInt64"},{"name":"nn","type":"UInt64"},{"name":"d","type":"UInt64"},{"name":"mn","type":"Nullable(String)"},{"name":"mx","type":"Nullable(String)"}],"data":[["100","100","100","1","100"]],"rows":1}"#
                        .to_string(),
                );
            }
            if body.contains("uniqExact(`status`)") {
                return (
                    200,
                    r#"{"meta":[{"name":"c","type":"UInt64"},{"name":"nn","type":"UInt64"},{"name":"d","type":"UInt64"},{"name":"mn","type":"Nullable(String)"},{"name":"mx","type":"Nullable(String)"}],"data":[["100","95","2",null,null]],"rows":1}"#
                        .to_string(),
                );
            }
            if body.contains("GROUP BY val") {
                return (
                    200,
                    r#"{"meta":[{"name":"val","type":"String"},{"name":"cnt","type":"UInt64"}],"data":[["paid","80"],["pending","15"]],"rows":2}"#
                        .to_string(),
                );
            }
            if body.contains("SELECT order_id, status FROM orders") {
                return (
                    200,
                    r#"{"meta":[{"name":"order_id","type":"UInt64"},{"name":"status","type":"Nullable(String)"}],"data":[["1001","paid"],["1002",null]],"rows":2}"#
                        .to_string(),
                );
            }
            (400, format!("unexpected SQL: {body}"))
        })
        .await;

        let settings =
            ClickHouseConnectSettings::new("127.0.0.1", port, "analytics", "reader", "pw-secret")
                .unwrap()
                .with_ssl_mode(ClickHouseSslMode::Disabled);
        let driver = ClickHouseDriver::new(settings);

        let status = driver.test().await.unwrap();
        assert!(status.ok);
        assert!(status.message.contains("24.8.4.13"));

        let catalog = driver.catalog().await.unwrap();
        assert_eq!(catalog.tables.len(), 2);
        assert_eq!(catalog.tables[0].name, "orders");
        assert_eq!(catalog.tables[0].kind, "table");
        assert_eq!(catalog.tables[0].columns.len(), 2);
        assert!(catalog.tables[0].columns[0].primary_key);
        assert!(!catalog.tables[0].columns[0].nullable);
        assert!(catalog.tables[0].columns[1].nullable);
        assert_eq!(catalog.tables[1].kind, "materialized_view");

        let routines = driver.routines().await.unwrap();
        assert_eq!(routines.len(), 1);
        assert_eq!(routines[0].name, "mv_daily_orders");
        assert_eq!(routines[0].kind, "materialized_view");

        let profile = driver
            .profile(ProfileRequest {
                table: "orders".to_string(),
                columns: vec!["order_id".to_string(), "status".to_string()],
                low_cardinality_threshold: Some(20),
            })
            .await
            .unwrap();
        assert_eq!(profile.columns.len(), 2);
        assert_eq!(profile.columns[0].min_value.as_deref(), Some("1"));
        assert_eq!(profile.columns[0].max_value.as_deref(), Some("100"));
        assert_eq!(profile.columns[1].enum_values.len(), 2);
        assert_eq!(profile.columns[1].enum_values[0].value, "paid");

        let view = driver
            .execute_readonly_with(
                "SELECT order_id, status FROM orders",
                QueryLimits::default(),
                &QueryExecutionContext::new(),
            )
            .await
            .unwrap();
        assert_eq!(view.rows.len(), 2);
        assert_eq!(view.rows[0][0], CellValue::number("1001"));
        assert_eq!(view.rows[1][1], CellValue::Null);

        assert!(driver
            .execute_readonly("DROP TABLE orders", QueryLimits::default())
            .await
            .is_err());
        assert!(driver
            .execute_readonly(
                "SELECT 1 INTO OUTFILE '/tmp/leak.csv'",
                QueryLimits::default()
            )
            .await
            .is_err());
    }
}
