mod config;
mod ident;
mod sql;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use dbcanon_driver::{
    enum_distribution, group_foreign_keys, low_cardinality_threshold, DatabaseCancelFuture,
    DatabaseCancelHook, Driver, DriverFactory, ForeignKeyColumn, QueryExecutionContext,
};
use dbcanon_sql::{check_readonly_sql, dialect::SqlDialect};
use dbcanon_types::{
    Catalog, CellValue, ColumnMeta, ColumnProfile, ConnectionStatus, ConnectionTarget,
    DbCanonError, DriverInfo, DriverKind, EnumValue, ForeignKey, ForeignKeys, ProfileRequest,
    QueryColumn, QueryLimits, QueryResult, QueryResultView, Routine, TableMeta, TableProfile,
    TruncationReason,
};
use futures_util::TryStreamExt;
use sqlx::postgres::{PgConnection, PgRow, PgValueFormat};
use sqlx::{Column, Connection, Row, TypeInfo, ValueRef};

pub use config::{
    PostgresConnectSettings, PostgresSslMode, PASSWORD_ENV, POSTGRES_DEFAULT_PORT, SSL_MODE_ENV,
};
pub use ident::{qualified, quote_identifier, split_schema_table, string_literal};

pub const CONNECT_TIMEOUT_SECONDS: u64 = 15;
pub const METADATA_TIMEOUT_SECONDS: u32 = 30;
pub const METADATA_ROW_LIMIT: u32 = 500_000;
pub const BOUND_VALUE_MAX_CHARS: usize = 128;

pub fn kind() -> DriverKind {
    DriverKind::Postgres
}

pub fn driver_info() -> DriverInfo {
    DriverInfo {
        kind: DriverKind::Postgres,
        name: "postgres".to_string(),
        description: "PostgreSQL read-only driver (catalog, view definitions, \
                      aggregate profiles and guarded queries)"
            .to_string(),
        default_port: DriverKind::Postgres.default_port(),
    }
}

#[derive(Clone)]
pub struct PostgresDriver {
    settings: PostgresConnectSettings,
}

pub type SharedPostgresDriver = Arc<PostgresDriver>;

impl PostgresDriver {
    pub fn new(settings: PostgresConnectSettings) -> Self {
        Self { settings }
    }

    pub fn settings(&self) -> &PostgresConnectSettings {
        &self.settings
    }

    pub fn describe(&self) -> String {
        self.settings.describe()
    }

    async fn connect(&self) -> Result<PgConnection, DbCanonError> {
        let options = self.settings.connect_options();
        let attempt = PgConnection::connect_with(&options);
        match tokio::time::timeout(Duration::from_secs(CONNECT_TIMEOUT_SECONDS), attempt).await {
            Ok(Ok(connection)) => Ok(connection),
            Ok(Err(error)) => Err(self.database_error("postgres connection failed", error)),
            Err(_) => Err(DbCanonError::Database(format!(
                "postgres connection to {} timed out after {CONNECT_TIMEOUT_SECONDS} seconds",
                self.settings.endpoint()
            ))),
        }
    }

    fn database_error(&self, context: &str, error: sqlx::Error) -> DbCanonError {
        DbCanonError::Database(self.settings.redact(&format!(
            "{context} on {}: {error}",
            self.settings.endpoint()
        )))
    }

    async fn collect_metadata(
        &self,
        connection: &mut PgConnection,
        statement: &str,
    ) -> Result<Vec<Vec<Option<String>>>, DbCanonError> {
        let work = async {
            let mut stream = sqlx::raw_sql(statement).fetch(&mut *connection);
            let mut rows: Vec<Vec<Option<String>>> = Vec::new();
            while let Some(row) = stream
                .try_next()
                .await
                .map_err(|error| self.database_error("postgres metadata query failed", error))?
            {
                if rows.len() >= METADATA_ROW_LIMIT as usize {
                    return Err(DbCanonError::Database(format!(
                        "postgres metadata query returned more than {METADATA_ROW_LIMIT} rows and was refused instead of truncated"
                    )));
                }
                rows.push(metadata_row_cells(&row)?);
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
                "postgres metadata query exceeded {METADATA_TIMEOUT_SECONDS} seconds"
            ))
        })?
    }

    async fn backend_pid(
        &self,
        connection: &mut PgConnection,
    ) -> Result<Option<i32>, DbCanonError> {
        let rows = self
            .collect_metadata(connection, sql::BACKEND_PID_SQL)
            .await?;
        Ok(rows
            .first()
            .and_then(|row| field(row, 0))
            .and_then(|value| value.trim().parse::<i32>().ok()))
    }

    async fn cancel_backend(&self, pid: i32) -> Option<bool> {
        let settings = self.settings.clone();
        let attempt = cancel_on_separate_connection(settings, pid);
        match tokio::time::timeout(Duration::from_secs(CONNECT_TIMEOUT_SECONDS), attempt).await {
            Ok(Ok(cancelled)) => Some(cancelled),
            Ok(Err(_)) => Some(false),
            Err(_) => Some(false),
        }
    }

    async fn collect_view(
        &self,
        connection: &mut PgConnection,
        statement: &str,
        limits: QueryLimits,
        context: &QueryExecutionContext,
    ) -> Result<QueryResultView, DbCanonError> {
        let started = tokio::time::Instant::now();
        let max_rows = limits.max_rows as usize;
        let max_bytes = usize::try_from(limits.max_result_bytes).unwrap_or(usize::MAX);
        let timeout_secs = u64::from(limits.timeout_seconds.max(1));
        let deadline = started + Duration::from_secs(timeout_secs);
        let timeout_ms = timeout_secs.saturating_mul(1000);
        let _ = sqlx::query(&format!("SET statement_timeout = {timeout_ms}"))
            .execute(&mut *connection)
            .await;
        let mut view = QueryResultView::default();
        let mut truncation = TruncationReason::None;
        let mut bytes = 0usize;
        let mut stream = sqlx::raw_sql(statement).fetch(&mut *connection);
        loop {
            let next = tokio::select! {
                biased;
                () = context.cancelled() => {
                    return Err(DbCanonError::Cancelled(
                        "postgres query cancelled by the cancel request".to_string(),
                    ));
                }
                () = tokio::time::sleep_until(deadline) => {
                    let _ = context.cancel_in_database().await;
                    truncation = TruncationReason::Timeout;
                    break;
                }
                row = stream.try_next() => match row {
                    Ok(row) => row,
                    Err(error) if is_query_timeout_error(&error) => {
                        truncation = TruncationReason::Timeout;
                        break;
                    }
                    Err(error) => return Err(self.database_error("postgres query failed", error)),
                },
            };
            let Some(row) = next else {
                break;
            };
            if view.columns.is_empty() {
                view.columns = row
                    .columns()
                    .iter()
                    .map(|column| QueryColumn::new(column.name(), column.type_info().name()))
                    .collect();
            }
            if view.rows.len() >= max_rows {
                truncation = TruncationReason::MaxRows;
                break;
            }
            let values = row_cells_typed(&row)?;
            let row_bytes: usize = values.iter().map(|cell| cell.byte_len() + 1).sum();
            if bytes.saturating_add(row_bytes) > max_bytes {
                truncation = TruncationReason::MaxBytes;
                break;
            }
            bytes += row_bytes;
            view.rows.push(values);
        }
        view.truncation = truncation;
        view.has_more = truncation.has_more();
        view.elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        Ok(view)
    }

    pub async fn test_connection(&self) -> Result<ConnectionStatus, DbCanonError> {
        let mut connection = self.connect().await?;
        let rows = self.collect_metadata(&mut connection, sql::TEST_SQL).await;
        let _ = connection.close().await;
        let version = rows?
            .first()
            .and_then(|row| optional_text(row, 0))
            .unwrap_or_default();
        if version.trim().is_empty() {
            return Err(DbCanonError::Database(format!(
                "postgres server at {} answered SELECT version() with an empty value",
                self.settings.endpoint()
            )));
        }
        Ok(ConnectionStatus {
            ok: true,
            message: format!(
                "postgres server at {} responded read-only: {version}",
                self.settings.endpoint()
            ),
        })
    }

    pub async fn read_catalog(&self) -> Result<Catalog, DbCanonError> {
        let mut connection = self.connect().await?;
        let table_rows = self
            .collect_metadata(&mut connection, sql::CATALOG_TABLES_SQL)
            .await?;
        if table_rows.is_empty() {
            let _ = connection.close().await;
            return Ok(Catalog::default());
        }
        let column_rows = self
            .collect_metadata(&mut connection, sql::CATALOG_COLUMNS_SQL)
            .await?;
        let index_rows = self
            .collect_metadata(&mut connection, sql::CATALOG_INDEXES_SQL)
            .await
            .unwrap_or_default();
        let foreign_keys = match self
            .collect_metadata(&mut connection, sql::CATALOG_FOREIGN_KEYS_SQL)
            .await
        {
            Ok(rows) => ForeignKeys {
                constraints: extract_foreign_keys(&rows),
                unavailable_reason: None,
            },
            Err(error) => ForeignKeys {
                constraints: Vec::new(),
                unavailable_reason: Some(format!(
                    "foreign keys could not be read from pg_constraint: {error}"
                )),
            },
        };
        let _ = connection.close().await;

        let (pk_cols, unique_cols) = extract_key_sets(&index_rows);

        let mut grouped: HashMap<String, Vec<ColumnMeta>> = HashMap::new();
        for row in &column_rows {
            let Some(schema_name) = non_empty(field(row, 0)) else {
                continue;
            };
            let Some(rel_name) = non_empty(field(row, 1)) else {
                continue;
            };
            let Some(column_name) = non_empty(field(row, 2)) else {
                continue;
            };
            let table_name = format_table_name(schema_name, rel_name);
            let data_type = field(row, 3).map(str::trim).unwrap_or("");
            let nullable = field(row, 4).map(is_truthy).unwrap_or(false);
            let key = (table_name.clone(), column_name.to_string());
            let primary_key = pk_cols.contains(&key);
            let unique = unique_cols.contains(&key);
            grouped.entry(table_name).or_default().push(ColumnMeta {
                name: column_name.to_string(),
                data_type: if data_type.is_empty() {
                    "UNKNOWN".to_string()
                } else {
                    data_type.to_string()
                },
                nullable,
                comment: optional_text(row, 5),
                primary_key,
                unique,
                comment_source: None,
            });
        }

        let mut tables = Vec::with_capacity(table_rows.len());
        for row in &table_rows {
            let Some(schema_name) = non_empty(field(row, 0)) else {
                continue;
            };
            let Some(rel_name) = non_empty(field(row, 1)) else {
                continue;
            };
            let table_name = format_table_name(schema_name, rel_name);
            let columns = grouped.remove(&table_name).unwrap_or_default();
            tables.push(TableMeta {
                name: table_name,
                kind: relkind_to_table_kind(field(row, 2).unwrap_or("")),
                comment: optional_text(row, 3),
                columns,
            });
        }
        tables.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(Catalog {
            tables,
            foreign_keys,
        })
    }

    pub async fn read_routines(&self) -> Result<Vec<Routine>, DbCanonError> {
        let database = self.settings.database().to_string();
        let mut connection = self.connect().await?;
        let view_rows = match self.collect_metadata(&mut connection, sql::VIEWS_SQL).await {
            Ok(rows) => rows,
            Err(error) => {
                let _ = connection.close().await;
                return Ok(vec![Routine {
                    name: format!("{database}.views"),
                    kind: "unavailable".to_string(),
                    sql: None,
                    unavailable_reason: Some(format!(
                        "pg_get_viewdef could not be read, so no view definition was collected: {error}"
                    )),
                }]);
            }
        };
        let _ = connection.close().await;

        let mut routines = Vec::with_capacity(view_rows.len());
        for row in &view_rows {
            let Some(schema_name) = non_empty(field(row, 0)) else {
                continue;
            };
            let Some(rel_name) = non_empty(field(row, 1)) else {
                continue;
            };
            let view_name = format_table_name(schema_name, rel_name);
            let definition = optional_text(row, 3);
            let unavailable_reason = if definition.is_some() {
                None
            } else {
                Some(format!(
                    "pg_get_viewdef returned an empty definition for {schema_name}.{rel_name}"
                ))
            };
            routines.push(Routine {
                name: view_name,
                kind: "view".to_string(),
                sql: definition,
                unavailable_reason,
            });
        }
        routines.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(routines)
    }

    pub async fn read_profile(
        &self,
        request: &ProfileRequest,
    ) -> Result<TableProfile, DbCanonError> {
        let display_table = request.table.trim().to_string();
        let (schema, table) = split_schema_table(&display_table)?;
        let mut connection = self.connect().await?;
        let kind_rows = self
            .collect_metadata(&mut connection, &sql::table_kind_sql(&schema, &table)?)
            .await?;
        if kind_rows.is_empty() {
            let _ = connection.close().await;
            return Ok(TableProfile {
                unavailable_reason: Some(format!(
                    "table or view {schema}.{table} does not exist in this database or is not visible to the current user"
                )),
                table: display_table,
                columns: Vec::new(),
            });
        }

        let column_rows = self
            .collect_metadata(&mut connection, &sql::table_columns_sql(&schema, &table)?)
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
            available.iter().map(|(name, _)| name.clone()).collect()
        } else {
            let known: HashSet<&str> = available.iter().map(|(name, _)| name.as_str()).collect();
            let mut selected: Vec<String> = Vec::new();
            let mut seen: HashSet<String> = HashSet::new();
            for column in &request.columns {
                let column = column.trim();
                if column.is_empty() {
                    continue;
                }
                if !known.contains(column) {
                    reasons.push(format!(
                        "column {column} does not exist in {schema}.{table}"
                    ));
                    continue;
                }
                if seen.insert(column.to_string()) {
                    selected.push(column.to_string());
                }
            }
            selected
        };

        if requested.is_empty() {
            let _ = connection.close().await;
            let reason = if reasons.is_empty() {
                format!("no column to profile in {schema}.{table}")
            } else {
                reasons.join("; ")
            };
            return Ok(TableProfile {
                table: display_table,
                columns: Vec::new(),
                unavailable_reason: Some(reason),
            });
        }

        let total_rows = match self
            .collect_metadata(&mut connection, &sql::row_count_sql(&schema, &table)?)
            .await
        {
            Ok(rows) => rows
                .first()
                .and_then(|row| field(row, 0))
                .and_then(parse_count),
            Err(error) => {
                let _ = connection.close().await;
                return Ok(TableProfile {
                    unavailable_reason: Some(format!(
                        "row count for {schema}.{table} failed: {error}"
                    )),
                    table: display_table,
                    columns: Vec::new(),
                });
            }
        };
        let Some(total_rows) = total_rows else {
            let _ = connection.close().await;
            return Ok(TableProfile {
                unavailable_reason: Some(format!(
                    "row count for {schema}.{table} returned no readable value"
                )),
                table: display_table,
                columns: Vec::new(),
            });
        };

        let mut columns: Vec<ColumnProfile> = Vec::new();
        for column in &requested {
            let data_type = available
                .iter()
                .find(|(name, _)| name == column)
                .map(|(_, data_type)| data_type.as_str())
                .unwrap_or("");
            let with_bounds = sql::supports_bounds(data_type);
            let mut attempt = self
                .collect_metadata(
                    &mut connection,
                    &sql::column_aggregate_sql(&schema, &table, column, with_bounds)?,
                )
                .await;
            let mut bounds_used = with_bounds;
            if attempt.is_err() && with_bounds {
                bounds_used = false;
                attempt = self
                    .collect_metadata(
                        &mut connection,
                        &sql::column_aggregate_sql(&schema, &table, column, false)?,
                    )
                    .await;
            }
            match attempt {
                Ok(rows) => {
                    let row = rows.first();
                    let non_null = row.and_then(|row| field(row, 0)).and_then(parse_count);
                    let distinct_count = row.and_then(|row| field(row, 1)).and_then(parse_count);
                    let (min_value, max_value) = if bounds_used {
                        (
                            row.and_then(|row| optional_text(row, 2))
                                .map(|value| truncate(&value, BOUND_VALUE_MAX_CHARS)),
                            row.and_then(|row| optional_text(row, 3))
                                .map(|value| truncate(&value, BOUND_VALUE_MAX_CHARS)),
                        )
                    } else {
                        (None, None)
                    };
                    let threshold = low_cardinality_threshold(request);
                    let enum_values = if distinct_count
                        .is_some_and(|count| count <= u64::from(threshold))
                    {
                        self.read_enum_values(&mut connection, &schema, &table, column, threshold)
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
        let _ = connection.close().await;
        Ok(TableProfile {
            table: display_table,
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
        connection: &mut PgConnection,
        schema: &str,
        table: &str,
        column: &str,
        threshold: u32,
    ) -> Result<Vec<EnumValue>, DbCanonError> {
        let rows = self
            .collect_metadata(
                connection,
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
        check_readonly_sql(statement, SqlDialect::PostgreSql).map_err(|reason| {
            DbCanonError::InvalidInput(format!("read-only SQL validation failed: {reason}"))
        })?;
        if !ident::starts_with_read_keyword(statement) {
            return Err(DbCanonError::InvalidInput(
                "only a single read-only SELECT statement is accepted".to_string(),
            ));
        }
        let mut connection = self.connect().await?;
        if let Ok(Some(pid)) = self.backend_pid(&mut connection).await {
            context.register_database_cancel(cancel_hook(self.clone(), pid));
        }
        if let Err(error) = run_statement(&mut connection, sql::BEGIN_READ_ONLY_SQL).await {
            let _ = connection.close().await;
            context.clear_database_cancel();
            return Err(error);
        }
        let result = self
            .collect_view(&mut connection, statement, limits, context)
            .await;
        let _ = run_statement(&mut connection, sql::ROLLBACK_SQL).await;
        let _ = connection.close().await;
        context.clear_database_cancel();
        result
    }
}

#[async_trait]
impl Driver for PostgresDriver {
    fn kind(&self) -> DriverKind {
        DriverKind::Postgres
    }

    fn try_from_config(config: &ConnectionTarget) -> Result<Self, DbCanonError> {
        Ok(Self::new(PostgresConnectSettings::from_target(config)?))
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

pub struct PostgresDriverFactory;

impl DriverFactory for PostgresDriverFactory {
    fn kind(&self) -> DriverKind {
        DriverKind::Postgres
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
        dbcanon_driver::ensure_target_kind(target, DriverKind::Postgres)?;
        Ok(Arc::new(PostgresDriver::new(
            PostgresConnectSettings::from_target_with_password(target, password)?,
        )))
    }
}

fn format_table_name(schema: &str, relname: &str) -> String {
    if schema == "public" {
        relname.to_string()
    } else {
        format!("{schema}.{relname}")
    }
}

fn extract_foreign_keys(rows: &[Vec<Option<String>>]) -> Vec<ForeignKey> {
    let columns = rows
        .iter()
        .filter_map(|row| {
            Some(ForeignKeyColumn {
                group: non_empty(field(row, 6))?.to_string(),
                name: non_empty(field(row, 6)).map(str::to_string),
                from_table: format_table_name(non_empty(field(row, 0))?, non_empty(field(row, 1))?),
                from_column: non_empty(field(row, 2))?.to_string(),
                to_table: format_table_name(non_empty(field(row, 3))?, non_empty(field(row, 4))?),
                to_column: non_empty(field(row, 5))?.to_string(),
            })
        })
        .collect();
    group_foreign_keys(columns)
}

fn relkind_to_table_kind(relkind: &str) -> String {
    match relkind.trim() {
        "v" | "m" => "view".to_string(),
        _ => "table".to_string(),
    }
}

fn is_truthy(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "t" | "true" | "1" | "yes"
    )
}

type KeySet = HashSet<(String, String)>;

fn extract_key_sets(rows: &[Vec<Option<String>>]) -> (KeySet, KeySet) {
    let mut pk_cols = HashSet::new();
    let mut unique_cols = HashSet::new();
    for row in rows {
        let Some(schema) = non_empty(field(row, 0)) else {
            continue;
        };
        let Some(relname) = non_empty(field(row, 1)) else {
            continue;
        };
        let Some(column) = non_empty(field(row, 2)) else {
            continue;
        };
        let table_name = format_table_name(schema, relname);
        if field(row, 3).map(is_truthy).unwrap_or(false) {
            pk_cols.insert((table_name.clone(), column.to_string()));
        }
        if field(row, 4).map(is_truthy).unwrap_or(false) {
            unique_cols.insert((table_name, column.to_string()));
        }
    }
    (pk_cols, unique_cols)
}

fn metadata_row_cells(row: &PgRow) -> Result<Vec<Option<String>>, DbCanonError> {
    let width = row.columns().len();
    let mut cells = Vec::with_capacity(width);
    for index in 0..width {
        let raw = row.try_get_raw(index).map_err(|error| {
            DbCanonError::Database(format!(
                "cannot read postgres result column {index}: {error}"
            ))
        })?;
        if raw.is_null() {
            cells.push(None);
            continue;
        }
        let type_name = row.column(index).type_info().name().to_ascii_uppercase();
        if type_name == "BOOL" {
            let flag = row.try_get_unchecked::<bool, _>(index).map_err(|error| {
                DbCanonError::Database(format!(
                    "cannot decode postgres boolean column {index}: {error}"
                ))
            })?;
            cells.push(Some(flag.to_string()));
            continue;
        }
        match raw.format() {
            PgValueFormat::Text => {
                let text = raw.as_str().map_err(|error| {
                    DbCanonError::Database(format!(
                        "cannot decode postgres text column {index}: {error}"
                    ))
                })?;
                cells.push(Some(text.to_string()));
            }
            PgValueFormat::Binary => {
                if let Ok(text) = row.try_get_unchecked::<String, _>(index) {
                    cells.push(Some(text));
                } else if let Ok(bytes) = row.try_get_unchecked::<Vec<u8>, _>(index) {
                    cells.push(Some(format!("<binary:{} bytes>", bytes.len())));
                } else {
                    return Err(DbCanonError::Database(format!(
                        "cannot convert postgres result column {index} ({type_name}) to text"
                    )));
                }
            }
        }
    }
    Ok(cells)
}

fn cancel_hook(driver: PostgresDriver, pid: i32) -> DatabaseCancelHook {
    Arc::new(move || {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let driver = driver.clone();
        tokio::spawn(async move {
            let _ = sender.send(driver.cancel_backend(pid).await);
        });
        let future: DatabaseCancelFuture = Box::pin(async move { receiver.await.ok().flatten() });
        future
    })
}

async fn cancel_on_separate_connection(
    settings: PostgresConnectSettings,
    pid: i32,
) -> Result<bool, DbCanonError> {
    let options = settings.connect_options();
    let mut connection = PgConnection::connect_with(&options)
        .await
        .map_err(|error| DbCanonError::Database(settings.redact(&error.to_string())))?;
    let outcome = sqlx::query_scalar::<_, bool>(sql::CANCEL_BACKEND_SQL)
        .bind(pid)
        .fetch_one(&mut connection)
        .await
        .map_err(|error| DbCanonError::Database(settings.redact(&error.to_string())));
    let _ = connection.close().await;
    outcome
}

async fn run_statement(connection: &mut PgConnection, statement: &str) -> Result<(), DbCanonError> {
    let mut stream = sqlx::raw_sql(statement).fetch(&mut *connection);
    while stream
        .try_next()
        .await
        .map_err(|error| DbCanonError::Database(error.to_string()))?
        .is_some()
    {}
    Ok(())
}

fn row_cells_typed(row: &PgRow) -> Result<Vec<CellValue>, DbCanonError> {
    let width = row.columns().len();
    let mut cells = Vec::with_capacity(width);
    for index in 0..width {
        cells.push(typed_cell(row, index)?);
    }
    Ok(cells)
}

fn typed_cell(row: &PgRow, index: usize) -> Result<CellValue, DbCanonError> {
    let raw = row.try_get_raw(index).map_err(|error| {
        DbCanonError::Database(format!(
            "cannot read postgres result column {index}: {error}"
        ))
    })?;
    if raw.is_null() {
        return Ok(CellValue::Null);
    }
    let type_name = row.column(index).type_info().name().to_ascii_uppercase();
    match classify_pg_type(&type_name) {
        PgCellKind::Boolean => {
            let flag = row.try_get_unchecked::<bool, _>(index).map_err(|error| {
                DbCanonError::Database(format!(
                    "cannot decode postgres BOOL column {index}: {error}"
                ))
            })?;
            Ok(CellValue::boolean(flag))
        }
        PgCellKind::Int2 => {
            let value = row.try_get_unchecked::<i16, _>(index).map_err(|error| {
                DbCanonError::Database(format!(
                    "cannot decode postgres INT2 column {index}: {error}"
                ))
            })?;
            Ok(CellValue::integer(i64::from(value)))
        }
        PgCellKind::Int4 => {
            let value = row.try_get_unchecked::<i32, _>(index).map_err(|error| {
                DbCanonError::Database(format!(
                    "cannot decode postgres INT4 column {index}: {error}"
                ))
            })?;
            Ok(CellValue::integer(i64::from(value)))
        }
        PgCellKind::Int8 => {
            let value = row.try_get_unchecked::<i64, _>(index).map_err(|error| {
                DbCanonError::Database(format!(
                    "cannot decode postgres INT8 column {index}: {error}"
                ))
            })?;
            Ok(CellValue::integer(value))
        }
        PgCellKind::Float4 => {
            let value = row.try_get_unchecked::<f32, _>(index).map_err(|error| {
                DbCanonError::Database(format!(
                    "cannot decode postgres FLOAT4 column {index}: {error}"
                ))
            })?;
            Ok(CellValue::real(f64::from(value)))
        }
        PgCellKind::Float8 => {
            let value = row.try_get_unchecked::<f64, _>(index).map_err(|error| {
                DbCanonError::Database(format!(
                    "cannot decode postgres FLOAT8 column {index}: {error}"
                ))
            })?;
            Ok(CellValue::real(value))
        }
        PgCellKind::NumericText => match raw.format() {
            PgValueFormat::Text => {
                let text = raw.as_str().map_err(|error| {
                    DbCanonError::Database(format!(
                        "cannot decode postgres numeric column {index}: {error}"
                    ))
                })?;
                Ok(CellValue::number(text))
            }
            PgValueFormat::Binary => match row.try_get_unchecked::<String, _>(index) {
                Ok(text) => Ok(CellValue::number(text)),
                Err(_) => decode_fallback_text_or_binary(row, index, &type_name),
            },
        },
        PgCellKind::Binary => {
            let bytes = row
                .try_get_unchecked::<Vec<u8>, _>(index)
                .map_err(|error| {
                    DbCanonError::Database(format!(
                        "cannot decode postgres BYTEA column {index}: {error}"
                    ))
                })?;
            Ok(CellValue::binary(&bytes))
        }
        PgCellKind::Text => match raw.format() {
            PgValueFormat::Text => {
                let text = raw.as_str().map_err(|error| {
                    DbCanonError::Database(format!(
                        "cannot decode postgres text column {index} ({type_name}): {error}"
                    ))
                })?;
                Ok(CellValue::text(text))
            }
            PgValueFormat::Binary => decode_fallback_text_or_binary(row, index, &type_name),
        },
    }
}

fn decode_fallback_text_or_binary(
    row: &PgRow,
    index: usize,
    type_name: &str,
) -> Result<CellValue, DbCanonError> {
    if let Ok(text) = row.try_get_unchecked::<String, _>(index) {
        return Ok(CellValue::text(text));
    }
    match row.try_get_unchecked::<Vec<u8>, _>(index) {
        Ok(bytes) => Ok(CellValue::binary(&bytes)),
        Err(error) => Err(DbCanonError::Database(format!(
            "cannot decode postgres column {index} ({type_name}): {error}"
        ))),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PgCellKind {
    Boolean,
    Int2,
    Int4,
    Int8,
    Float4,
    Float8,
    NumericText,
    Binary,
    Text,
}

fn classify_pg_type(type_name: &str) -> PgCellKind {
    match type_name.trim().to_ascii_uppercase().as_str() {
        "BOOL" | "BOOLEAN" => PgCellKind::Boolean,
        "INT2" | "SMALLINT" => PgCellKind::Int2,
        "INT4" | "INT" | "INTEGER" => PgCellKind::Int4,
        "INT8" | "BIGINT" => PgCellKind::Int8,
        "FLOAT4" | "REAL" => PgCellKind::Float4,
        "FLOAT8" | "DOUBLE PRECISION" => PgCellKind::Float8,
        "NUMERIC" | "DECIMAL" | "OID" => PgCellKind::NumericText,
        "BYTEA" => PgCellKind::Binary,
        _ => PgCellKind::Text,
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

fn is_query_timeout_error(error: &sqlx::Error) -> bool {
    let sqlx::Error::Database(db) = error else {
        return false;
    };
    db.code().as_deref() == Some("57014")
        && db
            .message()
            .to_ascii_lowercase()
            .contains("statement timeout")
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{ConnectionConfig, ConnectionTarget};

    fn network_target(db_type: DriverKind, port: Option<u16>) -> ConnectionTarget {
        ConnectionTarget {
            config: ConnectionConfig {
                db_type,
                name: "pg-test".to_string(),
                database: Some("analytics".to_string()),
                host: Some("db.internal".to_string()),
                port,
                username: Some("reader".to_string()),
            },
        }
    }

    fn settings() -> PostgresConnectSettings {
        PostgresConnectSettings::new("db.internal", 5432, "analytics", "reader", "t0psecret")
            .unwrap()
    }

    #[test]
    fn reports_postgres_identity() {
        assert_eq!(kind(), DriverKind::Postgres);
        let info = driver_info();
        assert_eq!(info.kind, DriverKind::Postgres);
        assert_eq!(info.name, "postgres");
        assert_eq!(info.default_port, Some(5432));
        assert!(info.description.contains("read-only"));
    }

    #[test]
    fn driver_exposes_identity_without_leaking_password() {
        let driver = PostgresDriver::new(settings());
        assert_eq!(driver.kind(), DriverKind::Postgres);
        assert!(driver.describe().contains("db.internal:5432/analytics"));
        assert!(!driver.describe().contains("t0psecret"));
    }

    #[test]
    fn factory_supports_create_with_password_and_refuses_other_kinds() {
        let factory = PostgresDriverFactory;
        let driver = factory
            .create_with_password(&network_target(DriverKind::Postgres, None), Some(""))
            .unwrap();
        assert_eq!(driver.kind(), DriverKind::Postgres);
        let error = factory
            .create_with_password(&network_target(DriverKind::Mysql, Some(3306)), Some("pw"))
            .err()
            .expect("mysql target must be refused");
        assert!(error.to_string().contains("db_type=mysql"), "{error}");
    }

    #[tokio::test]
    async fn read_only_query_rejects_writes_before_connecting() {
        let driver = PostgresDriver::new(settings());
        for statement in [
            "DELETE FROM \"public\".\"orders\"",
            "UPDATE \"public\".\"orders\" SET amount = 0",
            "INSERT INTO \"public\".\"orders\" VALUES (1)",
            "SELECT 1; DROP TABLE \"public\".\"orders\"",
            "CREATE TABLE \"public\".\"x\" (id INT)",
            "SELECT pg_sleep(5)",
            "SELECT pg_terminate_backend(1234)",
            "COPY orders TO '/tmp/out.csv'",
        ] {
            let error = driver
                .read_only_query(statement, QueryLimits::default())
                .await
                .expect_err("write or unsafe statement must be rejected");
            assert!(
                matches!(error, DbCanonError::InvalidInput(_)),
                "unexpected error for {statement}: {error}"
            );
        }
    }

    #[test]
    fn formats_public_and_non_public_table_names() {
        assert_eq!(format_table_name("public", "orders"), "orders");
        assert_eq!(format_table_name("analytics", "orders"), "analytics.orders");
        assert_eq!(relkind_to_table_kind("r"), "table");
        assert_eq!(relkind_to_table_kind("p"), "table");
        assert_eq!(relkind_to_table_kind("f"), "table");
        assert_eq!(relkind_to_table_kind("v"), "view");
        assert_eq!(relkind_to_table_kind("m"), "view");
    }

    #[test]
    fn extracts_primary_and_single_column_unique_keys() {
        let rows = vec![
            vec![
                Some("public".to_string()),
                Some("orders".to_string()),
                Some("id".to_string()),
                Some("true".to_string()),
                Some("true".to_string()),
            ],
            vec![
                Some("analytics".to_string()),
                Some("invoices".to_string()),
                Some("invoice_no".to_string()),
                Some("false".to_string()),
                Some("true".to_string()),
            ],
        ];
        let (pks, uniques) = extract_key_sets(&rows);
        assert!(pks.contains(&("orders".to_string(), "id".to_string())));
        assert!(uniques.contains(&("orders".to_string(), "id".to_string())));
        assert!(!pks.contains(&("analytics.invoices".to_string(), "invoice_no".to_string())));
        assert!(uniques.contains(&("analytics.invoices".to_string(), "invoice_no".to_string())));
    }

    #[test]
    fn classifies_postgres_types_accurately() {
        assert_eq!(classify_pg_type("BOOL"), PgCellKind::Boolean);
        assert_eq!(classify_pg_type("INT2"), PgCellKind::Int2);
        assert_eq!(classify_pg_type("INT4"), PgCellKind::Int4);
        assert_eq!(classify_pg_type("INT8"), PgCellKind::Int8);
        assert_eq!(classify_pg_type("FLOAT4"), PgCellKind::Float4);
        assert_eq!(classify_pg_type("FLOAT8"), PgCellKind::Float8);
        assert_eq!(classify_pg_type("NUMERIC"), PgCellKind::NumericText);
        assert_eq!(classify_pg_type("OID"), PgCellKind::NumericText);
        assert_eq!(classify_pg_type("BYTEA"), PgCellKind::Binary);
        assert_eq!(classify_pg_type("TEXT"), PgCellKind::Text);
        assert_eq!(classify_pg_type("VARCHAR"), PgCellKind::Text);
        assert_eq!(classify_pg_type("UUID"), PgCellKind::Text);
        assert_eq!(classify_pg_type("TIMESTAMPTZ"), PgCellKind::Text);
        assert_eq!(classify_pg_type("JSONB"), PgCellKind::Text);
    }

    #[test]
    fn helpers_handle_truthy_counts_and_truncation() {
        assert!(is_truthy("t"));
        assert!(is_truthy("true"));
        assert!(!is_truthy("f"));
        assert_eq!(parse_count("42"), Some(42));
        assert_eq!(parse_count("-1"), None);
        assert_eq!(truncate("abcdef", 3), "abc");
    }

    fn fk_row(
        schema: &str,
        table: &str,
        column: &str,
        target_schema: &str,
        target: &str,
        target_column: &str,
        name: &str,
    ) -> Vec<Option<String>> {
        vec![
            Some(schema.to_string()),
            Some(table.to_string()),
            Some(column.to_string()),
            Some(target_schema.to_string()),
            Some(target.to_string()),
            Some(target_column.to_string()),
            Some(name.to_string()),
        ]
    }

    #[test]
    fn foreign_key_rows_group_into_constraints_with_table_names() {
        let keys = extract_foreign_keys(&[
            fk_row(
                "public",
                "order_items",
                "order_line",
                "public",
                "orders",
                "line_no",
                "fk_item_order",
            ),
            fk_row(
                "public",
                "order_items",
                "order_id",
                "public",
                "orders",
                "id",
                "fk_item_order",
            ),
            fk_row(
                "public",
                "order_items",
                "sku_code",
                "erp",
                "items",
                "code",
                "fk_item_sku",
            ),
            vec![
                None,
                Some("broken".to_string()),
                None,
                None,
                None,
                None,
                None,
            ],
        ]);
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0].name.as_deref(), Some("fk_item_order"));
        assert_eq!(keys[0].from_table, "order_items");
        assert_eq!(keys[0].from_columns, vec!["order_line", "order_id"]);
        assert_eq!(keys[0].to_columns, vec!["line_no", "id"]);
        assert_eq!(keys[1].from_columns, vec!["sku_code"]);
        assert_eq!(keys[1].to_table, "erp.items");
    }

    #[test]
    fn foreign_key_statement_reads_pg_constraint_in_ordinal_order() {
        let statement = sql::CATALOG_FOREIGN_KEYS_SQL;
        assert!(statement.contains("FROM pg_catalog.pg_constraint AS con"));
        assert!(statement.contains("con.contype = 'f'"));
        assert!(statement.contains("con.conrelid"));
        assert!(statement.contains("con.confrelid"));
        assert!(statement.contains("con.conkey, con.confkey"));
        assert!(statement.contains("con.conname"));
        assert!(statement.ends_with("ORDER BY n.nspname, c.relname, con.conname, k.ord"));
        assert!(!statement.contains("SELECT *"));
    }

    #[test]
    fn enum_statement_is_grouped_capped_and_excludes_nulls() {
        let statement = sql::column_enum_sql("public", "orders", "status", 20).unwrap();
        assert_eq!(
            statement,
            "SELECT \"status\"::text, COUNT(*) FROM \"public\".\"orders\" WHERE \"status\" IS NOT NULL GROUP BY \"status\" ORDER BY COUNT(*) DESC, 1 LIMIT 21"
        );
        assert!(sql::column_enum_sql("public", "orders", "sta\"tus", 20).is_err());
    }

    #[derive(Debug)]
    struct MockDatabaseError {
        code: Option<&'static str>,
        message: &'static str,
    }

    impl std::fmt::Display for MockDatabaseError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.message)
        }
    }

    impl std::error::Error for MockDatabaseError {}

    impl sqlx::error::DatabaseError for MockDatabaseError {
        fn message(&self) -> &str {
            self.message
        }

        fn code(&self) -> Option<std::borrow::Cow<'_, str>> {
            self.code.map(std::borrow::Cow::Borrowed)
        }

        fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
            self
        }

        fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
            self
        }

        fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
            self
        }

        fn kind(&self) -> sqlx::error::ErrorKind {
            sqlx::error::ErrorKind::Other
        }
    }

    fn db_error(code: Option<&'static str>, message: &'static str) -> sqlx::Error {
        sqlx::Error::Database(Box::new(MockDatabaseError { code, message }))
    }

    #[test]
    fn query_timeout_detection_matches_only_statement_timeout() {
        assert!(is_query_timeout_error(&db_error(
            Some("57014"),
            "canceling statement due to statement timeout",
        )));
        assert!(is_query_timeout_error(&db_error(
            Some("57014"),
            "Canceling statement due to STATEMENT TIMEOUT",
        )));
        assert!(!is_query_timeout_error(&db_error(
            Some("57014"),
            "canceling statement due to user request",
        )));
        assert!(!is_query_timeout_error(&db_error(
            Some("42P01"),
            "relation \"statement timeout\" does not exist",
        )));
        assert!(!is_query_timeout_error(&db_error(
            None,
            "canceling statement due to statement timeout",
        )));
        assert!(!is_query_timeout_error(&sqlx::Error::RowNotFound));
    }
}
