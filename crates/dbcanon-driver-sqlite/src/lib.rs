use std::env;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use dbcanon_driver::{
    DatabaseCancelFuture, DatabaseCancelHook, Driver, DriverFactory, QueryExecutionContext,
};
use dbcanon_sql::{check_readonly_sql, dialect::SqlDialect};
use dbcanon_types::{
    Catalog, CellValue, ColumnMeta, ColumnProfile, ConnectionConfig, ConnectionStatus,
    ConnectionTarget, DbCanonError, DriverInfo, DriverKind, ProfileRequest, QueryColumn,
    QueryLimits, QueryResult, QueryResultView, Routine, TableMeta, TableProfile, TruncationReason,
};
use rusqlite::{params, types::Value, Connection, OpenFlags, OptionalExtension};

pub fn kind() -> DriverKind {
    DriverKind::Sqlite
}

pub fn database_path(config: &ConnectionConfig) -> Result<String, DbCanonError> {
    let raw = config
        .database
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            DbCanonError::InvalidInput("sqlite database path is required".to_string())
        })?;

    if raw == ":memory:" {
        let diagnostic =
            ":memory: is not a supported scan target: it is writable and each read-only "
                .to_string()
                + "connection would see a different empty database";
        return Err(DbCanonError::InvalidInput(diagnostic));
    }
    if raw.contains("mode=") || raw.starts_with("file:") {
        return Err(DbCanonError::InvalidInput(
            "SQLite URI connection strings are not allowed; use a plain local file path"
                .to_string(),
        ));
    }

    let candidate = Path::new(raw);
    if candidate.is_absolute() {
        return Ok(raw.to_string());
    }
    if candidate.is_file() {
        return Ok(std::fs::canonicalize(candidate)
            .unwrap_or_else(|_| candidate.to_path_buf())
            .to_string_lossy()
            .into_owned());
    }

    let mut relative_candidates = vec![PathBuf::from("fixtures/messy-demo").join(raw)];
    if let Ok(manifest_dir) = env::var("CARGO_MANIFEST_DIR") {
        relative_candidates.push(
            Path::new(&manifest_dir)
                .join("../../fixtures/messy-demo")
                .join(raw),
        );
    } else {
        relative_candidates.push(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/messy-demo")
                .join(raw),
        );
    }
    for candidate in relative_candidates {
        if candidate.is_file() {
            return Ok(std::fs::canonicalize(&candidate)
                .unwrap_or(candidate)
                .to_string_lossy()
                .into_owned());
        }
    }

    Ok(raw.to_string())
}

pub fn open_readonly(config: &ConnectionConfig) -> Result<Connection, DbCanonError> {
    let path = database_path(config)?;
    if !Path::new(&path).is_file() {
        return Err(DbCanonError::InvalidInput(format!(
            "SQLite database file does not exist: {path}"
        )));
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    Connection::open_with_flags(&path, flags).map_err(sqlite_error)
}

fn sqlite_error(error: rusqlite::Error) -> DbCanonError {
    DbCanonError::Database(error.to_string())
}

pub struct SqliteDriver {
    config: ConnectionConfig,
}

impl SqliteDriver {
    pub fn new(config: ConnectionConfig) -> Result<Self, DbCanonError> {
        let resolved = database_path(&config)?;
        let mut config = config;
        config.database = Some(resolved);
        Ok(Self { config })
    }

    pub fn config(&self) -> &ConnectionConfig {
        &self.config
    }

    fn connect(&self) -> Result<Connection, DbCanonError> {
        open_readonly(&self.config)
    }

    pub fn test_connection(&self) -> Result<ConnectionStatus, DbCanonError> {
        let conn = self.connect()?;
        let version: String = conn
            .query_row("SELECT sqlite_version()", [], |row| row.get(0))
            .map_err(sqlite_error)?;
        Ok(ConnectionStatus {
            ok: true,
            message: format!("SQLite {version} opened read-only"),
        })
    }

    pub fn read_catalog(&self) -> Result<Catalog, DbCanonError> {
        let conn = self.connect()?;
        read_catalog_from(&conn)
    }

    pub fn read_routines(&self) -> Result<Vec<Routine>, DbCanonError> {
        let conn = self.connect()?;
        read_routines_from(&conn)
    }

    pub fn read_profile(&self, request: &ProfileRequest) -> Result<TableProfile, DbCanonError> {
        let conn = self.connect()?;
        read_profile_from(&conn, request)
    }

    pub fn read_only_query(
        &self,
        sql: &str,
        limits: QueryLimits,
    ) -> Result<QueryResult, DbCanonError> {
        Ok(self
            .read_only_query_with(sql, limits, &QueryExecutionContext::new())?
            .into_legacy())
    }

    pub fn read_only_query_with(
        &self,
        sql: &str,
        limits: QueryLimits,
        context: &QueryExecutionContext,
    ) -> Result<QueryResultView, DbCanonError> {
        check_readonly_sql(sql, SqlDialect::Sqlite).map_err(|e| {
            DbCanonError::InvalidInput(format!("read-only SQL validation failed: {e}"))
        })?;
        let connection = self.connect()?;
        let lease = Arc::new(SqliteInterrupt::new(connection.get_interrupt_handle()));
        context.register_database_cancel(interrupt_hook(Arc::clone(&lease)));
        let outcome = run_safe_query_with(&connection, sql, limits, context);
        context.clear_database_cancel();
        lease.close();
        outcome
    }
}

#[async_trait]
impl Driver for SqliteDriver {
    fn kind(&self) -> DriverKind {
        DriverKind::Sqlite
    }

    fn try_from_config(config: &ConnectionTarget) -> Result<Self, DbCanonError> {
        Self::new(config.config.clone())
    }

    fn info(&self) -> DriverInfo {
        DriverInfo {
            kind: DriverKind::Sqlite,
            name: "sqlite".to_string(),
            description: "Local SQLite file driver (bundled, read-only)".to_string(),
            default_port: DriverKind::Sqlite.default_port(),
        }
    }

    async fn test(&self) -> Result<ConnectionStatus, DbCanonError> {
        self.test_connection()
    }

    async fn catalog(&self) -> Result<Catalog, DbCanonError> {
        self.read_catalog()
    }

    async fn routines(&self) -> Result<Vec<Routine>, DbCanonError> {
        self.read_routines()
    }

    async fn profile(&self, request: ProfileRequest) -> Result<TableProfile, DbCanonError> {
        self.read_profile(&request)
    }

    async fn execute_readonly(
        &self,
        sql: &str,
        limits: QueryLimits,
    ) -> Result<QueryResult, DbCanonError> {
        self.read_only_query(sql, limits)
    }

    async fn execute_readonly_with(
        &self,
        sql: &str,
        limits: QueryLimits,
        context: &QueryExecutionContext,
    ) -> Result<QueryResultView, DbCanonError> {
        self.read_only_query_with(sql, limits, context)
    }
}

fn identifier(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

fn read_catalog_from(conn: &Connection) -> Result<Catalog, DbCanonError> {
    let mut stmt = conn
        .prepare(
            "SELECT name, type FROM sqlite_master \
             WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%' \
             ORDER BY type, name",
        )
        .map_err(sqlite_error)?;
    let objects: Vec<(String, String)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(sqlite_error)?
        .collect::<Result<_, _>>()
        .map_err(sqlite_error)?;
    drop(stmt);

    let mut tables = Vec::new();
    for (name, object_type) in objects {
        let mut column_stmt = conn
            .prepare(&format!("PRAGMA table_info({})", identifier(&name)))
            .map_err(sqlite_error)?;
        let described: Vec<(String, String, i64, i64)> = column_stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(5)?,
                ))
            })
            .map_err(sqlite_error)?
            .collect::<Result<_, _>>()
            .map_err(sqlite_error)?;
        drop(column_stmt);
        let unique_columns = unique_single_columns(conn, &name)?;
        let primary_key_columns = described.iter().filter(|(_, _, _, pk)| *pk > 0).count();
        let columns: Vec<ColumnMeta> = described
            .into_iter()
            .map(|(column_name, data_type, not_null, pk)| {
                let trimmed = data_type.trim();
                let rowid_alias =
                    primary_key_columns == 1 && pk > 0 && trimmed.eq_ignore_ascii_case("INTEGER");
                let primary_key = pk > 0;
                let unique = unique_columns.iter().any(|column| column == &column_name);
                ColumnMeta {
                    name: column_name,
                    data_type: if trimmed.is_empty() {
                        "UNKNOWN".to_string()
                    } else {
                        data_type
                    },
                    nullable: not_null == 0 && !rowid_alias,
                    comment: None,
                    primary_key,
                    unique,
                    comment_source: None,
                }
            })
            .collect();
        tables.push(TableMeta {
            name,
            kind: object_type,
            comment: None,
            columns,
        });
    }
    Ok(Catalog { tables })
}

fn unique_single_columns(conn: &Connection, table: &str) -> Result<Vec<String>, DbCanonError> {
    let mut unique = Vec::new();
    let mut stmt = conn
        .prepare(&format!("PRAGMA index_list({})", identifier(table)))
        .map_err(sqlite_error)?;
    let indexes: Vec<(String, i64)> = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(1)?, row.get::<_, i64>(2)?))
        })
        .map_err(sqlite_error)?
        .collect::<Result<_, _>>()
        .map_err(sqlite_error)?;
    drop(stmt);
    for (index_name, is_unique) in indexes {
        if is_unique == 0 {
            continue;
        }
        let mut info = conn
            .prepare(&format!("PRAGMA index_info({})", identifier(&index_name)))
            .map_err(sqlite_error)?;
        let columns: Vec<String> = info
            .query_map([], |row| row.get::<_, String>(2))
            .map_err(sqlite_error)?
            .collect::<Result<_, _>>()
            .map_err(sqlite_error)?;
        drop(info);
        if columns.len() == 1 {
            if let Some(column) = columns.into_iter().next() {
                unique.push(column);
            }
        }
    }
    Ok(unique)
}

fn read_routines_from(conn: &Connection) -> Result<Vec<Routine>, DbCanonError> {
    let mut stmt = conn
        .prepare(
            "SELECT name, type, sql FROM sqlite_master \
             WHERE type = 'view' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )
        .map_err(sqlite_error)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(sqlite_error)?;
    let mut routines = Vec::new();
    for row in rows {
        let (name, kind, sql) = row.map_err(sqlite_error)?;
        let unavailable_reason = if sql.is_none() {
            Some("sqlite_master.sql is NULL for this view".to_string())
        } else {
            None
        };
        routines.push(Routine {
            name,
            kind,
            sql,
            unavailable_reason,
        });
    }
    Ok(routines)
}

fn read_profile_from(
    conn: &Connection,
    request: &ProfileRequest,
) -> Result<TableProfile, DbCanonError> {
    let table = &request.table;
    let table_exists: Option<String> = conn
        .query_row(
            "SELECT name FROM sqlite_master WHERE name = ? AND type IN ('table', 'view')",
            params![table],
            |row| row.get(0),
        )
        .optional()
        .map_err(sqlite_error)?;
    if table_exists.is_none() {
        return Ok(TableProfile {
            table: table.clone(),
            columns: Vec::new(),
            unavailable_reason: Some(format!("table or view does not exist: {table}")),
        });
    }

    let requested: Vec<String> = if request.columns.is_empty() {
        let mut stmt = conn
            .prepare(&format!("PRAGMA table_info({})", identifier(table)))
            .map_err(sqlite_error)?;
        let mapped = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(sqlite_error)?;
        mapped
            .collect::<Result<Vec<String>, _>>()
            .map_err(sqlite_error)?
    } else {
        request.columns.clone()
    };

    let mut columns = Vec::new();
    for column in requested {
        let quoted = identifier(&column);
        let sql = format!(
            "SELECT COUNT(*), COUNT({quoted}), COUNT(DISTINCT {quoted}), \
             CAST(MIN({quoted}) AS TEXT), CAST(MAX({quoted}) AS TEXT) FROM {}",
            identifier(table)
        );
        let profile = conn
            .query_row(&sql, [], |row| {
                let total: f64 = row.get(0)?;
                let non_null: f64 = row.get(1)?;
                let distinct: i64 = row.get(2)?;
                Ok(ColumnProfile {
                    column: column.clone(),
                    null_ratio: if total > 0.0 {
                        Some((total - non_null) / total)
                    } else {
                        Some(0.0)
                    },
                    distinct_count: u64::try_from(distinct).ok(),
                    min_value: row.get(3)?,
                    max_value: row.get(4)?,
                    masked_common_values: Vec::new(),
                })
            })
            .map_err(sqlite_error)?;
        columns.push(profile);
    }
    Ok(TableProfile {
        table: table.clone(),
        columns,
        unavailable_reason: None,
    })
}

fn run_safe_query_with(
    conn: &Connection,
    sql: &str,
    limits: QueryLimits,
    context: &QueryExecutionContext,
) -> Result<QueryResultView, DbCanonError> {
    let started = Instant::now();
    let mut stmt = conn.prepare(sql).map_err(sqlite_error)?;
    let column_count = stmt.column_count();
    let mut columns: Vec<QueryColumn> = stmt
        .columns()
        .into_iter()
        .map(|column| QueryColumn {
            name: column.name().to_string(),
            data_type: column
                .decl_type()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_ascii_uppercase)
                .unwrap_or_default(),
        })
        .collect();
    let deadline = started + Duration::from_secs(u64::from(limits.timeout_seconds.max(1)));

    let mut view = QueryResultView::default();
    let mut truncation = TruncationReason::None;
    let mut bytes = 0usize;
    let max_rows = limits.max_rows as usize;
    let max_bytes = usize::try_from(limits.max_result_bytes).unwrap_or(usize::MAX);

    let mut rows = stmt.query([]).map_err(sqlite_error)?;
    loop {
        if context.is_cancelled() {
            return Err(DbCanonError::Cancelled(
                "sqlite statement interrupted by the cancel request".to_string(),
            ));
        }
        if Instant::now() >= deadline {
            truncation = TruncationReason::Timeout;
            break;
        }
        let next = match rows.next() {
            Ok(value) => value,
            Err(error) => {
                return Err(if context.is_cancelled() {
                    DbCanonError::Cancelled(
                        "sqlite statement interrupted by the cancel request".to_string(),
                    )
                } else {
                    sqlite_error(error)
                })
            }
        };
        let Some(row) = next else {
            break;
        };
        if view.rows.len() >= max_rows {
            truncation = TruncationReason::MaxRows;
            break;
        }
        let mut values = Vec::with_capacity(column_count);
        let mut row_bytes = 0usize;
        for (index, column) in columns.iter_mut().enumerate().take(column_count) {
            let value = row.get::<_, Value>(index).map_err(sqlite_error)?;
            if column.data_type.is_empty() {
                column.data_type = value_type_name(&value).to_string();
            }
            let cell = cell_from_value(value, &column.data_type);
            row_bytes += cell.byte_len() + 1;
            values.push(cell);
        }
        if bytes.saturating_add(row_bytes) > max_bytes {
            truncation = TruncationReason::MaxBytes;
            break;
        }
        bytes += row_bytes;
        view.rows.push(values);
    }

    view.columns = columns;
    view.truncation = truncation;
    view.has_more = truncation.has_more();
    view.elapsed_ms = elapsed_ms(started);
    Ok(view)
}

struct SqliteInterrupt {
    handle: std::sync::Mutex<rusqlite::InterruptHandle>,
    closed: std::sync::atomic::AtomicBool,
}

impl SqliteInterrupt {
    fn new(handle: rusqlite::InterruptHandle) -> Self {
        Self {
            handle: std::sync::Mutex::new(handle),
            closed: std::sync::atomic::AtomicBool::new(false),
        }
    }

    fn interrupt(&self) -> Option<bool> {
        let handle = self.handle.lock().ok()?;
        if self.closed.load(std::sync::atomic::Ordering::SeqCst) {
            return None;
        }
        handle.interrupt();
        Some(true)
    }

    fn close(&self) {
        if let Ok(_handle) = self.handle.lock() {
            self.closed.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
}

fn interrupt_hook(lease: Arc<SqliteInterrupt>) -> DatabaseCancelHook {
    Arc::new(move || {
        let lease = Arc::clone(&lease);
        let answer = lease.interrupt();
        let future: DatabaseCancelFuture = Box::pin(async move { answer });
        future
    })
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn cell_from_value(value: Value, data_type: &str) -> CellValue {
    match value {
        Value::Null => CellValue::Null,
        Value::Integer(value) => {
            if is_boolean_type(data_type) {
                CellValue::boolean(value != 0)
            } else {
                CellValue::integer(value)
            }
        }
        Value::Real(value) => CellValue::real(value),
        Value::Text(value) => CellValue::text(value),
        Value::Blob(value) => CellValue::binary(&value),
    }
}

fn is_boolean_type(data_type: &str) -> bool {
    matches!(
        data_type.trim().to_ascii_lowercase().as_str(),
        "boolean" | "bool"
    )
}

fn value_type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "",
        Value::Integer(_) => "INTEGER",
        Value::Real(_) => "REAL",
        Value::Text(_) => "TEXT",
        Value::Blob(_) => "BLOB",
    }
}

pub type SharedSqliteDriver = Arc<SqliteDriver>;

#[cfg(test)]
#[path = "../../../tests/sqlite_driver.rs"]
mod sqlite_driver_integration;

pub struct SqliteDriverFactory;

impl DriverFactory for SqliteDriverFactory {
    fn kind(&self) -> DriverKind {
        DriverKind::Sqlite
    }

    fn info(&self) -> DriverInfo {
        DriverInfo {
            kind: DriverKind::Sqlite,
            name: "sqlite".to_string(),
            description: "Local SQLite file driver (bundled, read-only)".to_string(),
            default_port: DriverKind::Sqlite.default_port(),
        }
    }

    fn create(&self, target: &ConnectionTarget) -> Result<Arc<dyn Driver>, DbCanonError> {
        dbcanon_driver::ensure_target_kind(target, DriverKind::Sqlite)?;
        Ok(Arc::new(SqliteDriver::new(target.config.clone())?))
    }
}

pub struct TestDatabaseGuard {
    directory: PathBuf,
}

impl TestDatabaseGuard {
    pub fn dismiss(&mut self) {
        self.directory = PathBuf::new();
    }
}

impl Drop for TestDatabaseGuard {
    fn drop(&mut self) {
        if !self.directory.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(&self.directory);
        }
    }
}

#[cfg(any(test, feature = "test-fixture-builders"))]
pub fn build_test_database(name: &str, schema: &str, seed: &str) -> (PathBuf, TestDatabaseGuard) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let directory = std::env::temp_dir().join(format!(
        "dbcanon-test-{}-{}-{}",
        std::process::id(),
        name,
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let database = directory.join("demo.db");
    let connection = Connection::open(&database).unwrap();
    connection.execute_batch(schema).unwrap();
    connection.execute_batch(seed).unwrap();
    drop(connection);
    (database, TestDatabaseGuard { directory })
}
