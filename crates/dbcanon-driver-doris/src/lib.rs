mod config;
pub mod ident;
pub mod sql;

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
use sqlx::mysql::{MySqlConnection, MySqlRow};
use sqlx::{Column, Connection, Row, TypeInfo, ValueRef};

pub use config::{
    DorisConnectSettings, DorisSslMode, DORIS_FE_PORT, LEGACY_PASSWORD_ENV, LEGACY_SSL_MODE_ENV,
    MYSQL_DEFAULT_PORT, MYSQL_X_PROTOCOL_PORT, PASSWORD_ENV, SSL_MODE_ENV,
};
pub use ident::{qualified, quote_identifier, string_literal};

pub const CONNECT_TIMEOUT_SECONDS: u64 = 15;
pub const METADATA_TIMEOUT_SECONDS: u32 = 30;
pub const METADATA_ROW_LIMIT: u32 = 500_000;
pub const BOUND_VALUE_MAX_CHARS: usize = 128;

pub fn kind() -> DriverKind {
    DriverKind::Doris
}

pub fn driver_info() -> DriverInfo {
    DriverInfo {
        kind: DriverKind::Doris,
        name: "doris".to_string(),
        description: "Apache Doris via the MySQL protocol (read-only catalog, view definitions, \
                      aggregate profiles and guarded queries)"
            .to_string(),
        default_port: DriverKind::Doris.default_port(),
    }
}

#[derive(Clone)]
pub struct DorisDriver {
    settings: DorisConnectSettings,
}

pub type SharedDorisDriver = Arc<DorisDriver>;

impl DorisDriver {
    pub fn new(settings: DorisConnectSettings) -> Self {
        Self { settings }
    }

    pub fn settings(&self) -> &DorisConnectSettings {
        &self.settings
    }

    pub fn describe(&self) -> String {
        self.settings.describe()
    }

    async fn connect(&self) -> Result<MySqlConnection, DbCanonError> {
        let options = self.settings.connect_options();
        let attempt = MySqlConnection::connect_with(&options);
        match tokio::time::timeout(Duration::from_secs(CONNECT_TIMEOUT_SECONDS), attempt).await {
            Ok(Ok(connection)) => Ok(connection),
            Ok(Err(error)) => Err(self.database_error("doris connection failed", error)),
            Err(_) => Err(DbCanonError::Database(format!(
                "doris connection to {} timed out after {CONNECT_TIMEOUT_SECONDS} seconds",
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
        connection: &mut MySqlConnection,
        statement: &str,
    ) -> Result<Vec<Vec<Option<String>>>, DbCanonError> {
        let work = async {
            let mut stream = sqlx::raw_sql(statement).fetch(&mut *connection);
            let mut rows: Vec<Vec<Option<String>>> = Vec::new();
            while let Some(row) = stream
                .try_next()
                .await
                .map_err(|error| self.database_error("doris metadata query failed", error))?
            {
                if rows.len() >= METADATA_ROW_LIMIT as usize {
                    return Err(DbCanonError::Database(format!(
                        "doris metadata query returned more than {METADATA_ROW_LIMIT} rows and was refused instead of truncated"
                    )));
                }
                rows.push(row_cells(&row)?);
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
                "doris metadata query exceeded {METADATA_TIMEOUT_SECONDS} seconds"
            ))
        })?
    }

    async fn connection_id(
        &self,
        connection: &mut MySqlConnection,
    ) -> Result<Option<u64>, DbCanonError> {
        let rows = self
            .collect_metadata(connection, sql::CONNECTION_ID_SQL)
            .await?;
        Ok(rows
            .first()
            .and_then(|row| field(row, 0))
            .and_then(parse_count))
    }

    async fn kill_query(&self, connection_id: u64) -> Option<bool> {
        let settings = self.settings.clone();
        let statement = sql::kill_query_sql(connection_id);
        let attempt = kill_on_separate_connection(settings, statement);
        match tokio::time::timeout(Duration::from_secs(CONNECT_TIMEOUT_SECONDS), attempt).await {
            Ok(Ok(())) => Some(true),
            Ok(Err(_)) => Some(false),
            Err(_) => Some(false),
        }
    }

    async fn collect_view(
        &self,
        connection: &mut MySqlConnection,
        statement: &str,
        limits: QueryLimits,
        context: &QueryExecutionContext,
    ) -> Result<QueryResultView, DbCanonError> {
        let started = tokio::time::Instant::now();
        let max_rows = limits.max_rows as usize;
        let max_bytes = usize::try_from(limits.max_result_bytes).unwrap_or(usize::MAX);
        let timeout_secs = u64::from(limits.timeout_seconds.max(1));
        let deadline = started + Duration::from_secs(timeout_secs);
        let _ = sqlx::query(&format!("SET query_timeout = {timeout_secs}"))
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
                        "doris query cancelled by the cancel request".to_string(),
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
                    Err(error) => return Err(self.database_error("doris query failed", error)),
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
                "doris FE at {} answered SELECT VERSION() with an empty value",
                self.settings.endpoint()
            )));
        }
        Ok(ConnectionStatus {
            ok: true,
            message: format!(
                "doris FE at {} responded read-only: {version}",
                self.settings.endpoint()
            ),
        })
    }

    pub async fn read_catalog(&self) -> Result<Catalog, DbCanonError> {
        let database = self.settings.database().to_string();
        let mut connection = self.connect().await?;
        let table_rows = self
            .collect_metadata(&mut connection, &sql::catalog_tables_sql(&database)?)
            .await?;
        if table_rows.is_empty() {
            let schema_rows = self
                .collect_metadata(&mut connection, &sql::schema_exists_sql(&database)?)
                .await?;
            let exists = schema_rows
                .first()
                .and_then(|row| field(row, 0))
                .and_then(parse_count)
                .map(|count| count > 0)
                .unwrap_or(false);
            let _ = connection.close().await;
            if !exists {
                return Err(DbCanonError::InvalidInput(format!(
                    "doris database does not exist or is not visible to user {}: {database}",
                    self.settings.username()
                )));
            }
            return Ok(Catalog::default());
        }
        let column_rows = self
            .collect_metadata(&mut connection, &sql::catalog_columns_sql(&database)?)
            .await?;
        let foreign_keys = foreign_keys_from_rows(
            self.collect_metadata(&mut connection, &sql::catalog_foreign_keys_sql(&database)?)
                .await,
        );
        let _ = connection.close().await;

        let mut grouped: HashMap<String, Vec<ColumnMeta>> = HashMap::new();
        for row in &column_rows {
            let Some(table_name) = non_empty(field(row, 0)) else {
                continue;
            };
            let Some(column_name) = non_empty(field(row, 1)) else {
                continue;
            };
            let data_type = field(row, 2).map(str::trim).unwrap_or("");
            let nullable = field(row, 3)
                .map(|value| value.trim().eq_ignore_ascii_case("yes"))
                .unwrap_or(false);
            grouped
                .entry(table_name.to_string())
                .or_default()
                .push(ColumnMeta {
                    name: column_name.to_string(),
                    data_type: if data_type.is_empty() {
                        "UNKNOWN".to_string()
                    } else {
                        data_type.to_string()
                    },
                    nullable,
                    comment: optional_text(row, 4),
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                });
        }

        let mut tables = Vec::with_capacity(table_rows.len());
        for row in &table_rows {
            let Some(table_name) = non_empty(field(row, 0)) else {
                continue;
            };
            let columns = grouped.remove(table_name).unwrap_or_default();
            tables.push(TableMeta {
                name: table_name.to_string(),
                kind: table_kind(field(row, 1).unwrap_or("")),
                comment: optional_text(row, 2),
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
        let view_rows = match self
            .collect_metadata(&mut connection, &sql::views_sql(&database)?)
            .await
        {
            Ok(rows) => rows,
            Err(error) => {
                let _ = connection.close().await;
                return Ok(vec![Routine {
                    name: format!("{database}.views"),
                    kind: "unavailable".to_string(),
                    sql: None,
                    unavailable_reason: Some(format!(
                        "information_schema.views could not be read, so no view definition was collected: {error}"
                    )),
                }]);
            }
        };

        let mut routines = Vec::with_capacity(view_rows.len());
        for row in &view_rows {
            let Some(view) = non_empty(field(row, 0)) else {
                continue;
            };
            match optional_text(row, 1) {
                Some(definition) => routines.push(Routine {
                    name: view.to_string(),
                    kind: "view".to_string(),
                    sql: Some(definition),
                    unavailable_reason: None,
                }),
                None => routines.push(
                    self.view_definition_fallback(&mut connection, &database, view)
                        .await,
                ),
            }
        }
        let _ = connection.close().await;
        routines.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(routines)
    }

    async fn view_definition_fallback(
        &self,
        connection: &mut MySqlConnection,
        database: &str,
        view: &str,
    ) -> Routine {
        let statement = match sql::show_create_view_sql(database, view) {
            Ok(statement) => statement,
            Err(error) => {
                return Routine {
                    name: view.to_string(),
                    kind: "view".to_string(),
                    sql: None,
                    unavailable_reason: Some(format!(
                        "information_schema.views.VIEW_DEFINITION is empty and SHOW CREATE VIEW could not be built for {database}.{view}: {error}"
                    )),
                }
            }
        };
        match self.collect_metadata(connection, &statement).await {
            Ok(rows) => {
                let definition = rows.first().and_then(|row| optional_text(row, 1));
                let reason = if definition.is_some() {
                    None
                } else {
                    Some(format!(
                        "information_schema.views.VIEW_DEFINITION is empty and SHOW CREATE VIEW returned no definition for {database}.{view}"
                    ))
                };
                Routine {
                    name: view.to_string(),
                    kind: "view".to_string(),
                    sql: definition,
                    unavailable_reason: reason,
                }
            }
            Err(error) => Routine {
                name: view.to_string(),
                kind: "view".to_string(),
                sql: None,
                unavailable_reason: Some(format!(
                    "information_schema.views.VIEW_DEFINITION is empty and SHOW CREATE VIEW failed for {database}.{view}: {error}"
                )),
            },
        }
    }

    pub async fn read_profile(
        &self,
        request: &ProfileRequest,
    ) -> Result<TableProfile, DbCanonError> {
        let database = self.settings.database().to_string();
        let table = request.table.trim().to_string();
        if table.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "profile request requires a table name".to_string(),
            ));
        }
        let mut connection = self.connect().await?;
        let kind_rows = self
            .collect_metadata(&mut connection, &sql::table_kind_sql(&database, &table)?)
            .await?;
        if kind_rows.is_empty() {
            let _ = connection.close().await;
            return Ok(TableProfile {
                unavailable_reason: Some(format!(
                    "table or view {database}.{table} does not exist in this database or is not visible to the current user"
                )),
                table,
                columns: Vec::new(),
            });
        }

        let column_rows = self
            .collect_metadata(&mut connection, &sql::table_columns_sql(&database, &table)?)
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
                        "column {column} does not exist in {database}.{table}"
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
                format!("no column to profile in {database}.{table}")
            } else {
                reasons.join("; ")
            };
            return Ok(TableProfile {
                table,
                columns: Vec::new(),
                unavailable_reason: Some(reason),
            });
        }

        let total_rows = match self
            .collect_metadata(&mut connection, &sql::row_count_sql(&database, &table)?)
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
                        "row count for {database}.{table} failed: {error}"
                    )),
                    table,
                    columns: Vec::new(),
                });
            }
        };
        let Some(total_rows) = total_rows else {
            let _ = connection.close().await;
            return Ok(TableProfile {
                unavailable_reason: Some(format!(
                    "row count for {database}.{table} returned no readable value"
                )),
                table,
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
                    &sql::column_aggregate_sql(&database, &table, column, with_bounds)?,
                )
                .await;
            if attempt.is_err() && with_bounds {
                attempt = self
                    .collect_metadata(
                        &mut connection,
                        &sql::column_aggregate_sql(&database, &table, column, false)?,
                    )
                    .await;
            }
            match attempt {
                Ok(rows) => {
                    let row = rows.first();
                    let non_null = row.and_then(|row| field(row, 0)).and_then(parse_count);
                    let distinct_count = row.and_then(|row| field(row, 1)).and_then(parse_count);
                    let (min_value, max_value) = if with_bounds {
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
                        self.read_enum_values(&mut connection, &database, &table, column, threshold)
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
        connection: &mut MySqlConnection,
        database: &str,
        table: &str,
        column: &str,
        threshold: u32,
    ) -> Result<Vec<EnumValue>, DbCanonError> {
        let rows = self
            .collect_metadata(
                connection,
                &sql::column_enum_sql(database, table, column, threshold)?,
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
        check_readonly_sql(statement, SqlDialect::Doris).map_err(|reason| {
            DbCanonError::InvalidInput(format!("read-only SQL validation failed: {reason}"))
        })?;
        if !ident::starts_with_read_keyword(statement) {
            return Err(DbCanonError::InvalidInput(
                "only a single read-only SELECT statement is accepted".to_string(),
            ));
        }
        let mut connection = self.connect().await?;
        if let Ok(Some(connection_id)) = self.connection_id(&mut connection).await {
            context.register_database_cancel(cancel_hook(self.clone(), connection_id));
        }
        let result = self
            .collect_view(&mut connection, statement, limits, context)
            .await;
        let _ = connection.close().await;
        context.clear_database_cancel();
        result
    }
}

#[async_trait]
impl Driver for DorisDriver {
    fn kind(&self) -> DriverKind {
        DriverKind::Doris
    }

    fn try_from_config(config: &ConnectionTarget) -> Result<Self, DbCanonError> {
        Ok(Self::new(DorisConnectSettings::from_target(config)?))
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

pub struct DorisDriverFactory;

impl DriverFactory for DorisDriverFactory {
    fn kind(&self) -> DriverKind {
        DriverKind::Doris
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
        dbcanon_driver::ensure_target_kind(target, DriverKind::Doris)?;
        Ok(Arc::new(DorisDriver::new(
            DorisConnectSettings::from_target_with_password(target, password)?,
        )))
    }
}

fn row_cells(row: &MySqlRow) -> Result<Vec<Option<String>>, DbCanonError> {
    let width = row.columns().len();
    let mut cells = Vec::with_capacity(width);
    for index in 0..width {
        cells.push(cell_value(row, index)?);
    }
    Ok(cells)
}

fn cell_value(row: &MySqlRow, index: usize) -> Result<Option<String>, DbCanonError> {
    let is_null = row
        .try_get_raw(index)
        .map_err(|error| {
            DbCanonError::Database(format!("cannot read doris result column {index}: {error}"))
        })?
        .is_null();
    if is_null {
        return Ok(None);
    }
    if let Ok(text) = row.try_get_unchecked::<String, _>(index) {
        return Ok(Some(text));
    }
    match row.try_get_unchecked::<Vec<u8>, _>(index) {
        Ok(bytes) => Ok(Some(format!("<binary:{} bytes>", bytes.len()))),
        Err(error) => Err(DbCanonError::Database(format!(
            "cannot convert doris result column {index} to text: {error}"
        ))),
    }
}
fn cancel_hook(driver: DorisDriver, connection_id: u64) -> DatabaseCancelHook {
    Arc::new(move || {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let driver = driver.clone();
        tokio::spawn(async move {
            let _ = sender.send(driver.kill_query(connection_id).await);
        });
        let future: DatabaseCancelFuture = Box::pin(async move { receiver.await.ok().flatten() });
        future
    })
}

async fn kill_on_separate_connection(
    settings: DorisConnectSettings,
    statement: String,
) -> Result<(), DbCanonError> {
    let options = settings.connect_options();
    let mut connection = MySqlConnection::connect_with(&options)
        .await
        .map_err(|error| DbCanonError::Database(error.to_string()))?;
    let outcome = run_statement(&mut connection, statement).await;
    let _ = connection.close().await;
    outcome
}

async fn run_statement(
    connection: &mut MySqlConnection,
    statement: String,
) -> Result<(), DbCanonError> {
    let mut stream = sqlx::raw_sql(statement.as_str()).fetch(&mut *connection);
    while stream
        .try_next()
        .await
        .map_err(|error| DbCanonError::Database(error.to_string()))?
        .is_some()
    {}
    Ok(())
}

fn row_cells_typed(row: &MySqlRow) -> Result<Vec<CellValue>, DbCanonError> {
    let width = row.columns().len();
    let mut cells = Vec::with_capacity(width);
    for index in 0..width {
        cells.push(typed_cell(row, index)?);
    }
    Ok(cells)
}

fn typed_cell(row: &MySqlRow, index: usize) -> Result<CellValue, DbCanonError> {
    let is_null = row
        .try_get_raw(index)
        .map_err(|error| {
            DbCanonError::Database(format!("cannot read doris result column {index}: {error}"))
        })?
        .is_null();
    if is_null {
        return Ok(CellValue::Null);
    }
    let type_name = row.column(index).type_info().name().to_ascii_uppercase();
    if is_binary_type(&type_name) {
        return match row.try_get_unchecked::<Vec<u8>, _>(index) {
            Ok(bytes) => Ok(CellValue::binary(&bytes)),
            Err(error) => Err(DbCanonError::Database(format!(
                "cannot read doris binary column {index}: {error}"
            ))),
        };
    }
    let text = match row.try_get_unchecked::<String, _>(index) {
        Ok(text) => text,
        Err(_) => {
            return match row.try_get_unchecked::<Vec<u8>, _>(index) {
                Ok(bytes) => Ok(CellValue::binary(&bytes)),
                Err(error) => Err(DbCanonError::Database(format!(
                    "cannot convert doris result column {index} to text: {error}"
                ))),
            }
        }
    };
    if is_boolean_type(&type_name) {
        return Ok(CellValue::boolean(matches!(
            text.trim().to_ascii_lowercase().as_str(),
            "1" | "true"
        )));
    }
    if is_numeric_type(&type_name) {
        return Ok(CellValue::number(text));
    }
    Ok(CellValue::text(text))
}

fn is_binary_type(type_name: &str) -> bool {
    type_name.contains("BLOB")
        || type_name.contains("BINARY")
        || type_name.contains("GEOMETRY")
        || type_name == "BIT"
}

fn is_boolean_type(type_name: &str) -> bool {
    matches!(type_name, "BOOLEAN" | "BOOL")
}

fn is_numeric_type(type_name: &str) -> bool {
    matches!(
        type_name,
        "TINYINT"
            | "SMALLINT"
            | "MEDIUMINT"
            | "INT"
            | "INTEGER"
            | "BIGINT"
            | "LARGEINT"
            | "FLOAT"
            | "DOUBLE"
            | "DECIMAL"
            | "DECIMALV2"
            | "DECIMALV3"
    )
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

pub const FOREIGN_KEYS_UNAVAILABLE: &str = "this engine exposes no foreign key metadata: information_schema returned none, which does not prove the database has none";

fn foreign_keys_from_rows(result: Result<Vec<Vec<Option<String>>>, DbCanonError>) -> ForeignKeys {
    match result {
        Ok(rows) if !rows.is_empty() => ForeignKeys {
            constraints: extract_foreign_keys(&rows),
            unavailable_reason: None,
        },
        Ok(_) => ForeignKeys {
            constraints: Vec::new(),
            unavailable_reason: Some(FOREIGN_KEYS_UNAVAILABLE.to_string()),
        },
        Err(error) => ForeignKeys {
            constraints: Vec::new(),
            unavailable_reason: Some(format!("{FOREIGN_KEYS_UNAVAILABLE} ({error})")),
        },
    }
}

fn extract_foreign_keys(rows: &[Vec<Option<String>>]) -> Vec<ForeignKey> {
    let columns = rows
        .iter()
        .filter_map(|row| {
            let from_table = non_empty(field(row, 0))?;
            let name = non_empty(field(row, 4))?.to_string();
            Some(ForeignKeyColumn {
                group: name.clone(),
                name: Some(name),
                from_table: from_table.to_string(),
                from_column: non_empty(field(row, 1))?.to_string(),
                to_table: non_empty(field(row, 2)).unwrap_or(from_table).to_string(),
                to_column: non_empty(field(row, 3))?.to_string(),
            })
        })
        .collect();
    group_foreign_keys(columns)
}

fn table_kind(value: &str) -> String {
    if value.to_ascii_lowercase().contains("view") {
        "view".to_string()
    } else {
        "table".to_string()
    }
}

fn is_query_timeout_error(error: &sqlx::Error) -> bool {
    let sqlx::Error::Database(db) = error else {
        return false;
    };
    let message = db.message().to_ascii_lowercase();
    message.contains("query timeout")
        || message.contains("reached timeout")
        || message.contains("exceeded timeout")
        || message.contains("execute timeout")
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{ConnectionConfig, ConnectionTarget};

    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn network_target(db_type: DriverKind, name: &str, port: Option<u16>) -> ConnectionTarget {
        ConnectionTarget {
            config: ConnectionConfig {
                db_type,
                name: name.to_string(),
                database: Some("sales".to_string()),
                host: Some("fe.internal".to_string()),
                port,
                username: Some("reader".to_string()),
            },
        }
    }

    fn settings() -> DorisConnectSettings {
        DorisConnectSettings::new("fe.internal", DORIS_FE_PORT, "sales", "reader", "t0psecret")
            .unwrap()
    }

    #[test]
    fn reports_doris_identity() {
        assert_eq!(kind(), DriverKind::Doris);
        let info = driver_info();
        assert_eq!(info.kind, DriverKind::Doris);
        assert_eq!(info.name, "doris");
        assert!(info.description.contains("read-only"));
    }

    #[test]
    fn driver_exposes_identity_without_connecting() {
        let driver = DorisDriver::new(settings());
        assert_eq!(driver.kind(), DriverKind::Doris);
        assert_eq!(driver.info().kind, DriverKind::Doris);
        assert!(driver.describe().contains("fe.internal:9030/sales"));
        assert!(!driver.describe().contains("t0psecret"));
    }

    #[test]
    fn factory_keeps_doris_identity_for_every_port() {
        let factory = DorisDriverFactory;
        assert_eq!(factory.kind(), DriverKind::Doris);
        assert_eq!(factory.info().default_port, Some(DORIS_FE_PORT));
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::set_var(PASSWORD_ENV, "test-password");
        for port in [
            Some(DORIS_FE_PORT),
            Some(MYSQL_DEFAULT_PORT),
            Some(9031),
            None,
        ] {
            assert_eq!(
                factory
                    .create(&network_target(DriverKind::Doris, "warehouse", port))
                    .unwrap()
                    .kind(),
                DriverKind::Doris
            );
        }
        std::env::remove_var(PASSWORD_ENV);
    }

    #[test]
    fn factory_refuses_a_target_that_is_not_doris() {
        let factory = DorisDriverFactory;
        let error = factory
            .create(&network_target(
                DriverKind::Sqlite,
                "warehouse",
                Some(DORIS_FE_PORT),
            ))
            .err()
            .expect("a sqlite target must not reach the Doris driver");
        assert!(error.to_string().contains("db_type=sqlite"), "{error}");
    }

    #[tokio::test]
    async fn read_only_query_rejects_writes_before_connecting() {
        let driver = DorisDriver::new(settings());
        for statement in [
            "DELETE FROM `sales`.`orders`",
            "UPDATE `sales`.`orders` SET amount = 0",
            "INSERT INTO `sales`.`orders` VALUES (1)",
            "SELECT 1; DROP TABLE `sales`.`orders`",
            "CREATE TABLE `sales`.`x` (id INT)",
        ] {
            let error = driver
                .read_only_query(statement, QueryLimits::default())
                .await
                .expect_err("write statement must be rejected");
            assert!(
                matches!(error, DbCanonError::InvalidInput(_)),
                "unexpected error for {statement}: {error}"
            );
        }
    }

    #[test]
    fn parses_aggregate_counts() {
        assert_eq!(parse_count("0"), Some(0));
        assert_eq!(parse_count(" 12 "), Some(12));
        assert_eq!(parse_count("-1"), None);
        assert_eq!(parse_count("3.0000"), Some(3));
        assert_eq!(parse_count(""), None);
        assert_eq!(parse_count("n/a"), None);
    }

    #[test]
    fn truncates_long_bound_values() {
        assert_eq!(truncate("short", 8), "short");
        assert_eq!(truncate("0123456789", 4), "0123");
    }

    #[test]
    fn normalizes_table_kind() {
        assert_eq!(table_kind("BASE TABLE"), "table");
        assert_eq!(table_kind("VIEW"), "view");
        assert_eq!(table_kind(""), "table");
    }

    #[test]
    fn keeps_metadata_helpers_null_aware() {
        let row = vec![Some("orders".to_string()), None, Some("  ".to_string())];
        assert_eq!(field(&row, 0), Some("orders"));
        assert_eq!(field(&row, 1), None);
        assert_eq!(field(&row, 9), None);
        assert_eq!(optional_text(&row, 0), Some("orders".to_string()));
        assert_eq!(optional_text(&row, 1), None);
        assert_eq!(optional_text(&row, 2), None);
        assert_eq!(non_empty(field(&row, 2)), None);
    }

    #[test]
    fn classifies_result_column_types_for_typed_cells() {
        assert!(is_numeric_type("BIGINT"));
        assert!(is_numeric_type("DECIMALV3"));
        assert!(is_numeric_type("DOUBLE"));
        assert!(!is_numeric_type("VARCHAR"));
        assert!(!is_numeric_type("DATETIMEV2"));
        assert!(is_boolean_type("BOOLEAN"));
        assert!(is_boolean_type("BOOL"));
        assert!(!is_boolean_type("TINYINT"));
        assert!(is_binary_type("BLOB"));
        assert!(is_binary_type("VARBINARY"));
        assert!(is_binary_type("BIT"));
        assert!(!is_binary_type("VARCHAR"));
    }

    #[tokio::test]
    async fn a_query_without_a_registered_hook_reports_no_database_cancel() {
        let context = QueryExecutionContext::new();
        assert_eq!(context.request_cancel().await, None);
        assert!(matches!(
            DorisDriver::new(settings())
                .read_only_query_with(
                    "DELETE FROM `sales`.`orders`",
                    QueryLimits::default(),
                    &context
                )
                .await,
            Err(DbCanonError::InvalidInput(_))
        ));
    }

    #[test]
    fn create_with_password_uses_supplied_password_without_env() {
        let _guard = ENV_LOCK.lock().unwrap();
        let saved = std::env::var(PASSWORD_ENV).ok();
        let saved_legacy = std::env::var(LEGACY_PASSWORD_ENV).ok();
        std::env::remove_var(PASSWORD_ENV);
        std::env::remove_var(LEGACY_PASSWORD_ENV);

        let target = ConnectionTarget {
            config: dbcanon_types::ConnectionConfig {
                name: "url-doris".to_string(),
                db_type: DriverKind::Doris,
                database: Some("sales".to_string()),
                host: Some("fe.internal".to_string()),
                port: Some(9030),
                username: Some("reader".to_string()),
            },
        };
        let created = DorisDriverFactory.create_with_password(&target, Some("url_s3cr3t"));
        let err_without_pw = DorisDriverFactory
            .create(&target)
            .err()
            .unwrap()
            .to_string();

        if let Some(value) = saved {
            std::env::set_var(PASSWORD_ENV, value);
        }
        if let Some(value) = saved_legacy {
            std::env::set_var(LEGACY_PASSWORD_ENV, value);
        }

        assert!(created.is_ok());
        assert!(err_without_pw.contains(PASSWORD_ENV), "{err_without_pw}");
    }

    fn fk_row(
        table: &str,
        column: &str,
        target: Option<&str>,
        target_column: &str,
        name: &str,
    ) -> Vec<Option<String>> {
        vec![
            Some(table.to_string()),
            Some(column.to_string()),
            target.map(str::to_string),
            Some(target_column.to_string()),
            Some(name.to_string()),
        ]
    }

    #[test]
    fn foreign_key_rows_group_by_constraint_and_resolve_self_references() {
        let keys = extract_foreign_keys(&[
            fk_row(
                "order_items",
                "order_id",
                Some("orders"),
                "id",
                "fk_item_order",
            ),
            fk_row(
                "order_items",
                "line_no",
                Some("orders"),
                "line_no",
                "fk_item_order",
            ),
            fk_row("staff", "manager_id", None, "id", "fk_staff_manager"),
            vec![Some("broken".to_string()), None, None, None, None],
        ]);
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0].name.as_deref(), Some("fk_item_order"));
        assert_eq!(keys[0].from_columns, vec!["order_id", "line_no"]);
        assert_eq!(keys[0].to_columns, vec!["id", "line_no"]);
        assert_eq!(keys[1].to_table, "staff");
    }

    #[test]
    fn missing_foreign_key_metadata_is_labelled_instead_of_read_as_none() {
        let empty = foreign_keys_from_rows(Ok(Vec::new()));
        assert!(empty.constraints.is_empty());
        assert_eq!(
            empty.unavailable_reason.as_deref(),
            Some(FOREIGN_KEYS_UNAVAILABLE)
        );
        let failed = foreign_keys_from_rows(Err(DbCanonError::Database("timed out".to_string())));
        assert!(failed.constraints.is_empty());
        let reason = failed.unavailable_reason.expect("a reason");
        assert!(reason.starts_with(FOREIGN_KEYS_UNAVAILABLE), "{reason}");
        assert!(reason.contains("timed out"), "{reason}");
        let found = foreign_keys_from_rows(Ok(vec![fk_row(
            "orders",
            "customer_id",
            Some("customers"),
            "id",
            "fk_order_customer",
        )]));
        assert!(found.unavailable_reason.is_none());
        assert_eq!(found.constraints.len(), 1);
        assert_eq!(found.constraints[0].to_table, "customers");
    }

    #[test]
    fn foreign_key_statement_joins_referential_constraints() {
        let statement = sql::catalog_foreign_keys_sql("sa'les").unwrap();
        assert!(statement.contains("FROM information_schema.key_column_usage AS kcu"));
        assert!(statement.contains("JOIN information_schema.referential_constraints AS rc"));
        assert!(statement.contains("kcu.TABLE_SCHEMA = 'sa''les'"));
        assert!(statement
            .ends_with("ORDER BY kcu.TABLE_NAME, kcu.CONSTRAINT_NAME, kcu.ORDINAL_POSITION"));
        assert!(!statement.contains("SELECT *"));
        assert_eq!(
            sql::column_enum_sql("sales", "orders", "status", 20).unwrap(),
            "SELECT CAST(`status` AS STRING), COUNT(*) FROM `sales`.`orders` WHERE `status` IS NOT NULL GROUP BY `status` ORDER BY COUNT(*) DESC, 1 LIMIT 21"
        );
        assert!(sql::column_enum_sql("sales", "orders", "status`", 20).is_err());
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
    fn query_timeout_detection_matches_doris_timeout_errors() {
        assert!(is_query_timeout_error(&db_error(
            Some("1105"),
            "errCode = 2, detailMessage = Query timeout",
        )));
        assert!(is_query_timeout_error(&db_error(None, "Reached timeout")));
        assert!(is_query_timeout_error(&db_error(
            Some("1105"),
            "exceeded timeout",
        )));
        assert!(is_query_timeout_error(&db_error(
            Some("1105"),
            "Execute timeout",
        )));
        assert!(!is_query_timeout_error(&db_error(
            Some("1105"),
            "Query cancelled by user",
        )));
        assert!(!is_query_timeout_error(&db_error(
            Some("1064"),
            "Syntax error",
        )));
        assert!(!is_query_timeout_error(&sqlx::Error::RowNotFound));
    }
}
