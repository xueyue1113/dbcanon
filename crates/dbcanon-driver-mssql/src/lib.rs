mod config;
pub mod ident;
pub mod sql;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use dbcanon_driver::{
    enum_distribution, group_foreign_keys, low_cardinality_threshold, Driver, DriverFactory,
    ForeignKeyColumn, QueryExecutionContext,
};
use dbcanon_sql::{check_readonly_sql, dialect::SqlDialect};
use dbcanon_types::{
    Catalog, CellValue, ColumnMeta, ColumnProfile, ConnectionStatus, ConnectionTarget,
    DbCanonError, DriverInfo, DriverKind, EnumValue, ForeignKey, ForeignKeys, ProfileRequest,
    QueryColumn, QueryLimits, QueryResult, QueryResultView, Routine, TableMeta, TableProfile,
    TruncationReason,
};
use futures_util::TryStreamExt;
use tiberius::{Client, ColumnData, ColumnType, QueryItem, Row};
use tokio::net::TcpStream;
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};

pub use config::{
    MssqlConnectSettings, MssqlSslMode, MSSQL_DEFAULT_PORT, PASSWORD_ENV, SSL_MODE_ENV,
};
pub use ident::{qualified, quote_identifier, split_schema_table, string_literal};

pub const CONNECT_TIMEOUT_SECONDS: u64 = 15;
pub const METADATA_TIMEOUT_SECONDS: u32 = 30;
pub const METADATA_ROW_LIMIT: u32 = 500_000;
pub const BOUND_VALUE_MAX_CHARS: usize = 128;

type TdsClient = Client<Compat<TcpStream>>;

pub fn kind() -> DriverKind {
    DriverKind::Mssql
}

pub fn driver_info() -> DriverInfo {
    DriverInfo {
        kind: DriverKind::Mssql,
        name: "mssql".to_string(),
        description: "SQL Server via pure-Rust TDS (read-only catalog, MS_Description comments, \
                      view definitions, aggregate profiles and guarded queries)"
            .to_string(),
        default_port: DriverKind::Mssql.default_port(),
    }
}

#[derive(Clone)]
pub struct MssqlDriver {
    settings: MssqlConnectSettings,
}

pub type SharedMssqlDriver = Arc<MssqlDriver>;

impl MssqlDriver {
    pub fn new(settings: MssqlConnectSettings) -> Self {
        Self { settings }
    }

    pub fn settings(&self) -> &MssqlConnectSettings {
        &self.settings
    }

    pub fn describe(&self) -> String {
        self.settings.describe()
    }

    async fn connect(&self) -> Result<TdsClient, DbCanonError> {
        let config = self.settings.to_tiberius_config();
        let addr = (self.settings.host(), self.settings.port());
        let attempt = async {
            let tcp = TcpStream::connect(addr).await.map_err(|error| {
                self.settings.redact(&format!(
                    "mssql tcp connect to {} failed: {error}",
                    self.settings.endpoint()
                ))
            })?;
            let _ = tcp.set_nodelay(true);
            Client::connect(config, tcp.compat_write())
                .await
                .map_err(|error| {
                    self.settings.redact(&format!(
                        "mssql TDS handshake with {} failed: {error}",
                        self.settings.endpoint()
                    ))
                })
        };
        match tokio::time::timeout(Duration::from_secs(CONNECT_TIMEOUT_SECONDS), attempt).await {
            Ok(Ok(client)) => Ok(client),
            Ok(Err(message)) => Err(DbCanonError::Database(message)),
            Err(_) => Err(DbCanonError::Database(format!(
                "mssql connection to {} timed out after {CONNECT_TIMEOUT_SECONDS} seconds",
                self.settings.endpoint()
            ))),
        }
    }

    fn database_error(&self, context: &str, error: tiberius::error::Error) -> DbCanonError {
        DbCanonError::Database(self.settings.redact(&format!(
            "{context} on {}: {error}",
            self.settings.endpoint()
        )))
    }

    async fn collect_metadata(
        &self,
        client: &mut TdsClient,
        statement: &str,
    ) -> Result<Vec<Vec<Option<String>>>, DbCanonError> {
        let work = async {
            let mut stream = client
                .query(statement, &[])
                .await
                .map_err(|error| self.database_error("mssql metadata query failed", error))?;
            let mut rows = Vec::new();
            while let Some(item) = stream
                .try_next()
                .await
                .map_err(|error| self.database_error("mssql metadata stream failed", error))?
            {
                if let QueryItem::Row(row) = item {
                    if rows.len() >= METADATA_ROW_LIMIT as usize {
                        return Err(DbCanonError::Database(format!(
                            "mssql metadata query returned more than {METADATA_ROW_LIMIT} rows and was refused instead of truncated"
                        )));
                    }
                    rows.push(row_to_strings(row));
                }
            }
            Ok::<Vec<Vec<Option<String>>>, DbCanonError>(rows)
        };
        tokio::time::timeout(
            Duration::from_secs(u64::from(METADATA_TIMEOUT_SECONDS)),
            work,
        )
        .await
        .map_err(|_| {
            DbCanonError::Database(format!(
                "mssql metadata query exceeded {METADATA_TIMEOUT_SECONDS} seconds"
            ))
        })?
    }

    async fn collect_view(
        &self,
        client: &mut TdsClient,
        statement: &str,
        limits: QueryLimits,
        context: &QueryExecutionContext,
    ) -> Result<QueryResultView, DbCanonError> {
        let started = tokio::time::Instant::now();
        let max_rows = limits.max_rows as usize;
        let max_bytes = usize::try_from(limits.max_result_bytes).unwrap_or(usize::MAX);
        let timeout_secs = u64::from(limits.timeout_seconds.max(1));
        let deadline = started + Duration::from_secs(timeout_secs);
        let mut view = QueryResultView::default();
        let mut truncation = TruncationReason::None;
        let mut bytes = 0usize;
        let mut stream = client
            .query(statement, &[])
            .await
            .map_err(|error| self.database_error("mssql query failed", error))?;
        loop {
            let next = tokio::select! {
                biased;
                () = context.cancelled() => {
                    return Err(DbCanonError::Cancelled(
                        "mssql query cancelled by the cancel request".to_string(),
                    ));
                }
                () = tokio::time::sleep_until(deadline) => {
                    truncation = TruncationReason::Timeout;
                    break;
                }
                item = stream.try_next() => match item {
                    Ok(item) => item,
                    Err(error) => return Err(self.database_error("mssql query failed", error)),
                },
            };
            let Some(item) = next else {
                break;
            };
            match item {
                QueryItem::Metadata(meta) => {
                    if view.columns.is_empty() {
                        view.columns = meta
                            .columns()
                            .iter()
                            .map(|col| {
                                QueryColumn::new(col.name(), column_type_name(col.column_type()))
                            })
                            .collect();
                    }
                }
                QueryItem::Row(row) => {
                    if view.columns.is_empty() {
                        view.columns = row
                            .columns()
                            .iter()
                            .map(|col| {
                                QueryColumn::new(col.name(), column_type_name(col.column_type()))
                            })
                            .collect();
                    }
                    if view.rows.len() >= max_rows {
                        truncation = TruncationReason::MaxRows;
                        break;
                    }
                    let values = row_to_cells(row);
                    let row_bytes: usize = values.iter().map(|cell| cell.byte_len() + 1).sum();
                    if bytes.saturating_add(row_bytes) > max_bytes {
                        truncation = TruncationReason::MaxBytes;
                        break;
                    }
                    bytes += row_bytes;
                    view.rows.push(values);
                }
            }
        }
        view.truncation = truncation;
        view.has_more = truncation.has_more();
        view.elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        Ok(view)
    }

    pub async fn test_connection(&self) -> Result<ConnectionStatus, DbCanonError> {
        let mut client = self.connect().await?;
        let ping = self.collect_metadata(&mut client, sql::TEST_SQL).await?;
        let ok = ping
            .first()
            .and_then(|r| field(r, 0))
            .is_some_and(|v| v.trim() == "1");
        if !ok {
            let _ = client.close().await;
            return Err(DbCanonError::Database(format!(
                "mssql server at {} did not return 1 for SELECT 1 AS ok",
                self.settings.endpoint()
            )));
        }
        let version = self
            .collect_metadata(&mut client, sql::VERSION_SQL)
            .await
            .ok()
            .and_then(|rows| rows.first().and_then(|r| optional_text(r, 0)))
            .unwrap_or_else(|| "unknown".to_string());
        let _ = client.close().await;
        Ok(ConnectionStatus {
            ok: true,
            message: format!(
                "mssql server at {} responded read-only (version {version})",
                self.settings.endpoint()
            ),
        })
    }

    pub async fn read_catalog(&self) -> Result<Catalog, DbCanonError> {
        let mut client = self.connect().await?;
        let table_rows = self
            .collect_metadata(&mut client, &sql::catalog_tables_sql())
            .await?;
        let column_rows = self
            .collect_metadata(&mut client, &sql::catalog_columns_sql())
            .await?;
        let fk_result = self
            .collect_metadata(&mut client, &sql::catalog_foreign_keys_sql())
            .await;
        let _ = client.close().await;
        Ok(assemble_catalog(&table_rows, &column_rows, fk_result))
    }

    pub async fn read_routines(&self) -> Result<Vec<Routine>, DbCanonError> {
        let mut client = self.connect().await?;
        let rows = match self.collect_metadata(&mut client, &sql::views_sql()).await {
            Ok(rows) => rows,
            Err(error) => {
                let _ = client.close().await;
                return Ok(vec![Routine {
                    name: format!("{}.views", self.settings.database()),
                    kind: "unavailable".to_string(),
                    sql: None,
                    unavailable_reason: Some(format!("sys.views could not be read: {error}")),
                }]);
            }
        };
        let _ = client.close().await;
        let mut routines = Vec::with_capacity(rows.len());
        for row in &rows {
            let Some(schema) = non_empty(field(row, 0)) else {
                continue;
            };
            let Some(name) = non_empty(field(row, 1)) else {
                continue;
            };
            let definition = optional_text(row, 2);
            let reason = if definition.is_some() {
                None
            } else {
                Some("sys.sql_modules.definition is NULL or inaccessible".to_string())
            };
            routines.push(Routine {
                name: format!("{schema}.{name}"),
                kind: "view".to_string(),
                sql: definition,
                unavailable_reason: reason,
            });
        }
        routines.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(routines)
    }

    pub async fn read_profile(
        &self,
        request: &ProfileRequest,
    ) -> Result<TableProfile, DbCanonError> {
        let raw_table = request.table.trim().to_string();
        if raw_table.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "profile request requires a table name".to_string(),
            ));
        }
        let (schema, table) = split_schema_table(&raw_table);
        let mut client = self.connect().await?;
        let exists = self
            .collect_metadata(&mut client, &sql::table_exists_sql(&schema, &table)?)
            .await?;
        if exists.is_empty() {
            let _ = client.close().await;
            return Ok(TableProfile {
                table: raw_table,
                columns: Vec::new(),
                unavailable_reason: Some(format!(
                    "table or view {schema}.{table} does not exist or is not visible"
                )),
            });
        }
        let column_rows = self
            .collect_metadata(&mut client, &sql::table_columns_sql(&schema, &table)?)
            .await?;
        let mut available: Vec<(String, String)> = Vec::new();
        for row in &column_rows {
            let Some(name) = non_empty(field(row, 0)) else {
                continue;
            };
            available.push((
                name.to_string(),
                field(row, 1).map(str::trim).unwrap_or("").to_string(),
            ));
        }
        let mut reasons: Vec<String> = Vec::new();
        let requested = if request.columns.is_empty() {
            available.iter().map(|(n, _)| n.clone()).collect()
        } else {
            let known: HashSet<&str> = available.iter().map(|(n, _)| n.as_str()).collect();
            let mut selected = Vec::new();
            let mut seen = HashSet::new();
            for column in &request.columns {
                let c = column.trim();
                if c.is_empty() {
                    continue;
                }
                if !known.contains(c) {
                    reasons.push(format!("column {c} does not exist in {schema}.{table}"));
                    continue;
                }
                if seen.insert(c.to_string()) {
                    selected.push(c.to_string());
                }
            }
            selected
        };
        if requested.is_empty() {
            let _ = client.close().await;
            return Ok(TableProfile {
                table: raw_table,
                columns: Vec::new(),
                unavailable_reason: Some(if reasons.is_empty() {
                    format!("no column to profile in {schema}.{table}")
                } else {
                    reasons.join("; ")
                }),
            });
        }
        let total_rows = match self
            .collect_metadata(&mut client, &sql::row_count_sql(&schema, &table)?)
            .await
        {
            Ok(rows) => rows.first().and_then(|r| field(r, 0)).and_then(parse_count),
            Err(error) => {
                let _ = client.close().await;
                return Ok(TableProfile {
                    table: raw_table,
                    columns: Vec::new(),
                    unavailable_reason: Some(format!(
                        "row count for {schema}.{table} failed: {error}"
                    )),
                });
            }
        };
        let Some(total_rows) = total_rows else {
            let _ = client.close().await;
            return Ok(TableProfile {
                table: raw_table,
                columns: Vec::new(),
                unavailable_reason: Some(format!(
                    "row count for {schema}.{table} returned no readable value"
                )),
            });
        };

        let mut columns = Vec::new();
        for column in &requested {
            let data_type = available
                .iter()
                .find(|(name, _)| name == column)
                .map(|(_, t)| t.as_str())
                .unwrap_or("");
            let with_bounds = sql::supports_bounds(data_type);
            let mut attempt = self
                .collect_metadata(
                    &mut client,
                    &sql::column_aggregate_sql(&schema, &table, column, with_bounds)?,
                )
                .await;
            if attempt.is_err() && with_bounds {
                attempt = self
                    .collect_metadata(
                        &mut client,
                        &sql::column_aggregate_sql(&schema, &table, column, false)?,
                    )
                    .await;
            }
            match attempt {
                Ok(rows) => {
                    let row = rows.first();
                    let non_null = row.and_then(|r| field(r, 0)).and_then(parse_count);
                    let distinct_count = row.and_then(|r| field(r, 1)).and_then(parse_count);
                    let (min_value, max_value) = if with_bounds {
                        (
                            row.and_then(|r| optional_text(r, 2))
                                .map(|v| truncate(&v, BOUND_VALUE_MAX_CHARS)),
                            row.and_then(|r| optional_text(r, 3))
                                .map(|v| truncate(&v, BOUND_VALUE_MAX_CHARS)),
                        )
                    } else {
                        (None, None)
                    };
                    let threshold = low_cardinality_threshold(request);
                    let enum_values = if distinct_count.is_some_and(|c| c <= u64::from(threshold)) {
                        self.read_enum_values(&mut client, &schema, &table, column, threshold)
                            .await
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    match non_null {
                        Some(non_null) => columns.push(ColumnProfile {
                            column: column.clone(),
                            null_ratio: Some(if total_rows == 0 {
                                0.0
                            } else {
                                total_rows.saturating_sub(non_null) as f64 / total_rows as f64
                            }),
                            distinct_count,
                            min_value,
                            max_value,
                            masked_common_values: Vec::new(),
                            enum_values,
                        }),
                        None => reasons.push(format!(
                            "column {column} aggregate returned no readable count"
                        )),
                    }
                }
                Err(error) => {
                    reasons.push(format!("column {column} could not be profiled: {error}"));
                }
            }
        }
        let _ = client.close().await;
        Ok(TableProfile {
            table: raw_table,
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
        client: &mut TdsClient,
        schema: &str,
        table: &str,
        column: &str,
        threshold: u32,
    ) -> Result<Vec<EnumValue>, DbCanonError> {
        let rows = self
            .collect_metadata(
                client,
                &sql::column_enum_sql(schema, table, column, threshold)?,
            )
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
        check_readonly_sql(statement, SqlDialect::Mssql).map_err(|reason| {
            DbCanonError::InvalidInput(format!("read-only SQL validation failed: {reason}"))
        })?;
        if !ident::starts_with_read_keyword(statement) {
            return Err(DbCanonError::InvalidInput(
                "only a single read-only SELECT statement is accepted".to_string(),
            ));
        }
        let mut client = self.connect().await?;
        let result = self
            .collect_view(&mut client, statement, limits, context)
            .await;
        let _ = client.close().await;
        result
    }
}

#[async_trait]
impl Driver for MssqlDriver {
    fn kind(&self) -> DriverKind {
        DriverKind::Mssql
    }

    fn try_from_config(config: &ConnectionTarget) -> Result<Self, DbCanonError> {
        Ok(Self::new(MssqlConnectSettings::from_target(config)?))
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

pub struct MssqlDriverFactory;

impl DriverFactory for MssqlDriverFactory {
    fn kind(&self) -> DriverKind {
        DriverKind::Mssql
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
        dbcanon_driver::ensure_target_kind(target, DriverKind::Mssql)?;
        Ok(Arc::new(MssqlDriver::new(
            MssqlConnectSettings::from_target_with_password(target, password)?,
        )))
    }
}

pub fn assemble_catalog(
    table_rows: &[Vec<Option<String>>],
    column_rows: &[Vec<Option<String>>],
    fk_result: Result<Vec<Vec<Option<String>>>, DbCanonError>,
) -> Catalog {
    let mut grouped: HashMap<String, Vec<ColumnMeta>> = HashMap::new();
    for row in column_rows {
        let Some(schema) = non_empty(field(row, 0)) else {
            continue;
        };
        let Some(table) = non_empty(field(row, 1)) else {
            continue;
        };
        let Some(col_name) = non_empty(field(row, 2)) else {
            continue;
        };
        let key = format!("{schema}.{table}");
        let data_type = field(row, 3)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("UNKNOWN");
        let nullable = field(row, 4)
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "1"))
            .unwrap_or(false);
        let comment = optional_text(row, 5);
        let comment_source = comment.as_ref().map(|_| "ms_description".to_string());
        let primary_key = field(row, 6).is_some_and(|v| v.trim() == "1");
        let unique = field(row, 7).is_some_and(|v| v.trim() == "1");
        grouped.entry(key).or_default().push(ColumnMeta {
            name: col_name.to_string(),
            data_type: data_type.to_string(),
            nullable,
            comment,
            primary_key,
            unique,
            comment_source,
        });
    }

    let mut tables = Vec::with_capacity(table_rows.len());
    for row in table_rows {
        let Some(schema) = non_empty(field(row, 0)) else {
            continue;
        };
        let Some(table) = non_empty(field(row, 1)) else {
            continue;
        };
        let key = format!("{schema}.{table}");
        let obj_type = field(row, 2).map(str::trim).unwrap_or("U");
        let kind = if obj_type.eq_ignore_ascii_case("V") {
            "view".to_string()
        } else {
            "table".to_string()
        };
        let columns = grouped.remove(&key).unwrap_or_default();
        tables.push(TableMeta {
            name: key,
            kind,
            comment: optional_text(row, 3),
            columns,
        });
    }
    tables.sort_by(|a, b| a.name.cmp(&b.name));

    let foreign_keys = match fk_result {
        Ok(rows) if !rows.is_empty() => ForeignKeys {
            constraints: extract_foreign_keys(&rows),
            unavailable_reason: None,
        },
        Ok(_) => ForeignKeys {
            constraints: Vec::new(),
            unavailable_reason: None,
        },
        Err(error) => ForeignKeys {
            constraints: Vec::new(),
            unavailable_reason: Some(format!("sys.foreign_keys could not be read: {error}")),
        },
    };

    Catalog {
        tables,
        foreign_keys,
    }
}

fn extract_foreign_keys(rows: &[Vec<Option<String>>]) -> Vec<ForeignKey> {
    let columns = rows
        .iter()
        .filter_map(|row| {
            let from_schema = non_empty(field(row, 0))?;
            let from_table = non_empty(field(row, 1))?;
            let from_col = non_empty(field(row, 2))?;
            let to_schema = non_empty(field(row, 3))?;
            let to_table = non_empty(field(row, 4))?;
            let to_col = non_empty(field(row, 5))?;
            let name = non_empty(field(row, 6))?.to_string();
            Some(ForeignKeyColumn {
                group: name.clone(),
                name: Some(name),
                from_table: format!("{from_schema}.{from_table}"),
                from_column: from_col.to_string(),
                to_table: format!("{to_schema}.{to_table}"),
                to_column: to_col.to_string(),
            })
        })
        .collect();
    group_foreign_keys(columns)
}

fn row_to_strings(row: Row) -> Vec<Option<String>> {
    row.into_iter().map(|d| column_data_to_string(&d)).collect()
}

fn row_to_cells(row: Row) -> Vec<CellValue> {
    row.into_iter().map(|d| column_data_to_cell(&d)).collect()
}

fn column_data_to_string(data: &ColumnData<'_>) -> Option<String> {
    match data {
        ColumnData::U8(v) => v.map(|x| x.to_string()),
        ColumnData::I16(v) => v.map(|x| x.to_string()),
        ColumnData::I32(v) => v.map(|x| x.to_string()),
        ColumnData::I64(v) => v.map(|x| x.to_string()),
        ColumnData::F32(v) => v.map(|x| x.to_string()),
        ColumnData::F64(v) => v.map(|x| x.to_string()),
        ColumnData::Bit(v) => v.map(|x| if x { "1" } else { "0" }.to_string()),
        ColumnData::String(v) => v.as_deref().map(str::to_string),
        ColumnData::Guid(v) => v.map(|x| x.to_string()),
        ColumnData::Binary(v) => v
            .as_deref()
            .map(|bytes| format!("<binary:{} bytes>", bytes.len())),
        ColumnData::Numeric(v) => v.map(|x| x.to_string()),
        ColumnData::Xml(v) => v.as_ref().map(|x| x.to_string()),
        ColumnData::DateTime(v) => v.map(|x| format!("{x:?}")),
        ColumnData::SmallDateTime(v) => v.map(|x| format!("{x:?}")),
        ColumnData::DateTime2(v) => v.map(|x| format!("{x:?}")),
        ColumnData::DateTimeOffset(v) => v.map(|x| format!("{x:?}")),
        ColumnData::Date(v) => v.map(|x| format!("{x:?}")),
        ColumnData::Time(v) => v.map(|x| format!("{x:?}")),
    }
}

fn column_data_to_cell(data: &ColumnData<'_>) -> CellValue {
    match data {
        ColumnData::U8(v) => v.map_or(CellValue::Null, |x| CellValue::number(x.to_string())),
        ColumnData::I16(v) => v.map_or(CellValue::Null, |x| CellValue::number(x.to_string())),
        ColumnData::I32(v) => v.map_or(CellValue::Null, |x| CellValue::number(x.to_string())),
        ColumnData::I64(v) => v.map_or(CellValue::Null, |x| CellValue::number(x.to_string())),
        ColumnData::F32(v) => v.map_or(CellValue::Null, |x| CellValue::number(x.to_string())),
        ColumnData::F64(v) => v.map_or(CellValue::Null, |x| CellValue::number(x.to_string())),
        ColumnData::Bit(v) => v.map_or(CellValue::Null, CellValue::boolean),
        ColumnData::String(v) => v.as_deref().map_or(CellValue::Null, CellValue::text),
        ColumnData::Guid(v) => v.map_or(CellValue::Null, |x| CellValue::text(x.to_string())),
        ColumnData::Binary(v) => v.as_deref().map_or(CellValue::Null, CellValue::binary),
        ColumnData::Numeric(v) => v.map_or(CellValue::Null, |x| CellValue::number(x.to_string())),
        ColumnData::Xml(v) => v
            .as_ref()
            .map_or(CellValue::Null, |x| CellValue::text(x.to_string())),
        ColumnData::DateTime(v) => v.map_or(CellValue::Null, |x| CellValue::text(format!("{x:?}"))),
        ColumnData::SmallDateTime(v) => {
            v.map_or(CellValue::Null, |x| CellValue::text(format!("{x:?}")))
        }
        ColumnData::DateTime2(v) => {
            v.map_or(CellValue::Null, |x| CellValue::text(format!("{x:?}")))
        }
        ColumnData::DateTimeOffset(v) => {
            v.map_or(CellValue::Null, |x| CellValue::text(format!("{x:?}")))
        }
        ColumnData::Date(v) => v.map_or(CellValue::Null, |x| CellValue::text(format!("{x:?}"))),
        ColumnData::Time(v) => v.map_or(CellValue::Null, |x| CellValue::text(format!("{x:?}"))),
    }
}

fn column_type_name(col_type: ColumnType) -> &'static str {
    match col_type {
        ColumnType::Null => "NULL",
        ColumnType::Int1 => "TINYINT",
        ColumnType::Bit | ColumnType::Bitn => "BIT",
        ColumnType::Int2 => "SMALLINT",
        ColumnType::Int4 => "INT",
        ColumnType::Int8 => "BIGINT",
        ColumnType::Intn => "INT",
        ColumnType::Float4 => "REAL",
        ColumnType::Float8 | ColumnType::Floatn => "FLOAT",
        ColumnType::Decimaln | ColumnType::Numericn => "DECIMAL",
        ColumnType::Money | ColumnType::Money4 => "MONEY",
        ColumnType::Datetime
        | ColumnType::Datetimen
        | ColumnType::Datetime4
        | ColumnType::Datetime2 => "DATETIME",
        ColumnType::DatetimeOffsetn => "DATETIMEOFFSET",
        ColumnType::Daten => "DATE",
        ColumnType::Timen => "TIME",
        ColumnType::BigVarChar | ColumnType::BigChar | ColumnType::Text => "VARCHAR",
        ColumnType::NVarchar | ColumnType::NChar | ColumnType::NText => "NVARCHAR",
        ColumnType::BigBinary | ColumnType::BigVarBin | ColumnType::Image => "VARBINARY",
        ColumnType::Guid => "UNIQUEIDENTIFIER",
        ColumnType::Xml => "XML",
        ColumnType::SSVariant => "SQL_VARIANT",
        ColumnType::Udt => "UDT",
    }
}

fn field(row: &[Option<String>], index: usize) -> Option<&str> {
    row.get(index).and_then(|value| value.as_deref())
}

fn optional_text(row: &[Option<String>], index: usize) -> Option<String> {
    field(row, index)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

fn parse_count(value: &str) -> Option<u64> {
    let value = value.trim();
    if let Ok(count) = value.parse::<u64>() {
        return Some(count);
    }
    if let Ok(count) = value.parse::<i64>() {
        return u64::try_from(count).ok();
    }
    value
        .parse::<f64>()
        .ok()
        .filter(|count| count.is_finite() && *count >= 0.0)
        .map(|count| count as u64)
}

fn truncate(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_string();
    }
    value.chars().take(max_chars).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::ConnectionConfig;

    #[test]
    fn assembles_catalog_with_ms_description_pk_and_fks() {
        let tables = vec![
            vec![
                Some("dbo".to_string()),
                Some("orders".to_string()),
                Some("U".to_string()),
                Some("Customer orders".to_string()),
            ],
            vec![
                Some("sales".to_string()),
                Some("v_orders".to_string()),
                Some("V".to_string()),
                None,
            ],
        ];
        let columns = vec![
            vec![
                Some("dbo".to_string()),
                Some("orders".to_string()),
                Some("id".to_string()),
                Some("bigint".to_string()),
                Some("false".to_string()),
                Some("Primary key".to_string()),
                Some("1".to_string()),
                Some("1".to_string()),
            ],
            vec![
                Some("dbo".to_string()),
                Some("orders".to_string()),
                Some("customer_id".to_string()),
                Some("bigint".to_string()),
                Some("true".to_string()),
                None,
                Some("0".to_string()),
                Some("0".to_string()),
            ],
        ];
        let fks = vec![vec![
            Some("dbo".to_string()),
            Some("orders".to_string()),
            Some("customer_id".to_string()),
            Some("dbo".to_string()),
            Some("customers".to_string()),
            Some("id".to_string()),
            Some("fk_orders_customer".to_string()),
        ]];
        let catalog = assemble_catalog(&tables, &columns, Ok(fks));
        assert_eq!(catalog.tables.len(), 2);
        let orders = catalog
            .tables
            .iter()
            .find(|t| t.name == "dbo.orders")
            .unwrap();
        assert_eq!(orders.kind, "table");
        assert_eq!(orders.comment.as_deref(), Some("Customer orders"));
        assert!(orders.columns[0].primary_key);
        assert!(orders.columns[0].unique);
        assert_eq!(
            orders.columns[0].comment_source.as_deref(),
            Some("ms_description")
        );
        let view = catalog
            .tables
            .iter()
            .find(|t| t.name == "sales.v_orders")
            .unwrap();
        assert_eq!(view.kind, "view");
        assert_eq!(catalog.foreign_keys.constraints.len(), 1);
        assert_eq!(catalog.foreign_keys.constraints[0].from_table, "dbo.orders");
        assert_eq!(
            catalog.foreign_keys.constraints[0].to_table,
            "dbo.customers"
        );
    }

    #[tokio::test]
    async fn rejects_exec_insert_and_drop_before_connecting() {
        let settings = MssqlConnectSettings::new("127.0.0.1", 1, "app", "reader", "pw").unwrap();
        let driver = MssqlDriver::new(settings);
        for sql in [
            "EXEC sp_who2",
            "INSERT INTO [dbo].[orders] VALUES (1)",
            "DROP TABLE [dbo].[orders]",
        ] {
            let err = driver
                .read_only_query(sql, QueryLimits::default())
                .await
                .unwrap_err();
            assert!(
                err.to_string().contains("read-only"),
                "unexpected error for {sql}: {err}"
            );
        }
    }

    #[test]
    fn factory_creates_driver_with_password_and_checks_kind() {
        let factory = MssqlDriverFactory;
        let target = ConnectionTarget {
            config: ConnectionConfig {
                name: "sqlsrv".to_string(),
                db_type: DriverKind::Mssql,
                database: Some("app".to_string()),
                host: Some("sql.internal".to_string()),
                port: None,
                username: Some("reader".to_string()),
            },
        };
        let driver = factory.create_with_password(&target, Some("pw")).unwrap();
        assert_eq!(driver.kind(), DriverKind::Mssql);
        assert_eq!(driver.info().default_port, Some(1433));

        let wrong = ConnectionTarget {
            config: ConnectionConfig {
                db_type: DriverKind::Postgres,
                ..target.config
            },
        };
        assert!(factory.create_with_password(&wrong, Some("pw")).is_err());
    }
}
