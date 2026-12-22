use std::env;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use dbcanon_driver::{
    enum_distribution, group_foreign_keys, low_cardinality_threshold, ForeignKeyColumn,
};
use dbcanon_driver::{
    DatabaseCancelFuture, DatabaseCancelHook, Driver, DriverFactory, QueryExecutionContext,
};
use dbcanon_sql::{check_readonly_sql, dialect::SqlDialect};
use dbcanon_types::{
    Catalog, CellValue, ColumnMeta, ColumnProfile, ConnectionConfig, ConnectionStatus,
    ConnectionTarget, DbCanonError, DriverInfo, DriverKind, ForeignKeys, ProfileRequest,
    QueryColumn, QueryLimits, QueryResult, QueryResultView, Routine, TableMeta, TableProfile,
    TruncationReason,
};
use rusqlite::{params, types::Value, Connection, OpenFlags, OptionalExtension};
use std::collections::HashMap;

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
    let conn = Connection::open_with_flags(&path, flags).map_err(sqlite_error)?;
    let _ = conn.busy_timeout(Duration::from_millis(5_000));
    let _ = conn.execute_batch("PRAGMA query_only = ON; PRAGMA temp_store = MEMORY;");
    Ok(conn)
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
    let mut foreign_keys: Vec<ForeignKeyColumn> = Vec::new();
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
        if object_type == "table" {
            foreign_keys.extend(table_foreign_keys(conn, &name)?);
        }
        tables.push(TableMeta {
            name,
            kind: object_type,
            comment: None,
            columns,
        });
    }
    Ok(Catalog {
        tables,
        foreign_keys: ForeignKeys {
            constraints: group_foreign_keys(foreign_keys),
            unavailable_reason: None,
        },
    })
}

fn single_primary_key_column(
    conn: &Connection,
    table: &str,
) -> Result<Option<String>, DbCanonError> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({})", identifier(table)))
        .map_err(sqlite_error)?;
    let keys = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(1)?, row.get::<_, i64>(5)?))
        })
        .map_err(sqlite_error)?
        .filter(|row| row.as_ref().map(|(_, pk)| *pk > 0).unwrap_or(false))
        .map(|row| row.map(|(name, _)| name))
        .collect::<Result<Vec<String>, _>>()
        .map_err(sqlite_error)?;
    Ok(if keys.len() == 1 {
        keys.into_iter().next()
    } else {
        None
    })
}

fn is_identifier_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$'
}

fn ends_with_keyword(text: &str, keyword: &str) -> bool {
    let trimmed = text.trim_end();
    let Some(split) = trimmed.len().checked_sub(keyword.len()) else {
        return false;
    };
    if !trimmed.is_char_boundary(split) || !trimmed[split..].eq_ignore_ascii_case(keyword) {
        return false;
    }
    let before = &trimmed[..split];
    before
        .as_bytes()
        .last()
        .is_none_or(|byte| !is_identifier_byte(*byte))
}

fn trailing_identifier(text: &str) -> Option<(usize, String)> {
    let bytes = text.as_bytes();
    let end = bytes.len();
    let &last = bytes.last()?;
    if last == b'"' || last == b'`' || last == b'[' || last == b'\'' {
        let closing = if last == b']' { b'[' } else { last };
        let mut opening = None;
        let mut index = end - 1;
        while index > 0 {
            index -= 1;
            if bytes[index] == closing {
                if index > 0 && bytes[index - 1] == closing && closing != b'[' {
                    index -= 1;
                    continue;
                }
                opening = Some(index);
                break;
            }
        }
        let opening = opening?;
        let inner = &text[opening + 1..end - 1];
        return Some((
            opening,
            inner.replace(
                &format!("{}{}", closing as char, closing as char),
                &String::from(closing as char),
            ),
        ));
    }
    if !is_identifier_byte(last) {
        return None;
    }
    let mut start = end;
    while start > 0 && is_identifier_byte(bytes[start - 1]) {
        start -= 1;
    }
    Some((start, text[start..end].to_string()))
}

fn foreign_key_names(create_sql: Option<&str>) -> Vec<Option<String>> {
    let Some(sql) = create_sql else {
        return Vec::new();
    };
    let bytes = sql.as_bytes();
    let mut names = Vec::new();
    let mut index = 0;
    let mut quote: Option<u8> = None;
    while index < bytes.len() {
        let byte = bytes[index];
        if let Some(active) = quote {
            if byte == active {
                if bytes.get(index + 1) == Some(&active) && active != b'[' {
                    index += 1;
                } else {
                    quote = None;
                }
            }
        } else if byte == b'\'' || byte == b'"' || byte == b'`' || byte == b'[' {
            quote = Some(if byte == b'[' { b']' } else { byte });
        } else if bytes[index..]
            .get(..7)
            .is_some_and(|head| head.eq_ignore_ascii_case(b"FOREIGN"))
            && (index == 0 || !is_identifier_byte(bytes[index - 1]))
        {
            let name = trailing_identifier(sql[..index].trim_end())
                .filter(|(start, _)| ends_with_keyword(&sql[..*start], "CONSTRAINT"));
            names.push(name.map(|(_, name)| name));
        }
        index += 1;
    }
    names
}

fn table_foreign_keys(
    conn: &Connection,
    table: &str,
) -> Result<Vec<ForeignKeyColumn>, DbCanonError> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA foreign_key_list({})", identifier(table)))
        .map_err(sqlite_error)?;
    let mut rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(sqlite_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sqlite_error)?;
    drop(stmt);
    let create_sql = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?",
            params![table],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()
        .map_err(sqlite_error)?
        .flatten();
    let names = foreign_key_names(create_sql.as_deref());
    rows.sort_by_key(|row| (row.0, row.1));
    let mut columns = Vec::new();
    for (id, _seq, from_column, to_column, to_table) in rows {
        let to_column = match to_column {
            Some(column) => column,
            None => match single_primary_key_column(conn, &to_table)? {
                Some(column) => column,
                None => continue,
            },
        };
        columns.push(ForeignKeyColumn {
            group: id.to_string(),
            name: names
                .get(usize::try_from(id).unwrap_or(usize::MAX))
                .cloned()
                .flatten(),
            from_table: table.to_string(),
            from_column,
            to_table,
            to_column,
        });
    }
    Ok(columns)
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

    let mut declared: HashMap<String, String> = HashMap::new();
    let mut info = conn
        .prepare(&format!("PRAGMA table_info({})", identifier(table)))
        .map_err(sqlite_error)?;
    let described = info
        .query_map([], |row| {
            Ok((row.get::<_, String>(1)?, row.get::<_, String>(2)?))
        })
        .map_err(sqlite_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sqlite_error)?;
    drop(info);
    let table_columns = described
        .iter()
        .map(|(name, _)| name.clone())
        .collect::<Vec<_>>();
    declared.extend(described);
    let requested: Vec<String> = if request.columns.is_empty() {
        table_columns
    } else {
        request.columns.clone()
    };

    let mut columns = Vec::new();
    for column in requested {
        let quoted = identifier(&column);
        let sql = format!(
            "SELECT COUNT(*), COUNT({quoted}), COUNT(DISTINCT {quoted}) FROM {}",
            identifier(table)
        );
        let mut profile = conn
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
                    min_value: None,
                    max_value: None,
                    masked_common_values: Vec::new(),
                    enum_values: Vec::new(),
                })
            })
            .map_err(sqlite_error)?;
        if let Some(kind) = declared
            .get(&column)
            .and_then(|data_type| dbcanon_driver::bounds_kind(data_type))
        {
            let (min_value, max_value) =
                bounds_from(conn, table, &column, kind).unwrap_or_default();
            profile.min_value = min_value;
            profile.max_value = max_value;
        }
        let threshold = low_cardinality_threshold(request);
        if profile
            .distinct_count
            .is_some_and(|count| count <= u64::from(threshold))
        {
            profile.enum_values =
                enum_values_from(conn, table, &column, threshold).unwrap_or_default();
        }
        columns.push(profile);
    }
    Ok(TableProfile {
        table: table.clone(),
        columns,
        unavailable_reason: None,
    })
}

fn is_datetime_like(value: &str) -> bool {
    let bytes = value.trim().as_bytes();
    let digits = |slice: &[u8]| slice.iter().all(u8::is_ascii_digit);
    let number = |slice: &[u8]| {
        std::str::from_utf8(slice)
            .ok()
            .and_then(|text| text.parse::<u32>().ok())
    };
    let (year, month, day, rest): (&[u8], &[u8], &[u8], &[u8]) =
        if bytes.len() >= 8 && digits(&bytes[..8]) {
            (&bytes[..4], &bytes[4..6], &bytes[6..8], &bytes[8..])
        } else if bytes.len() >= 8 && digits(&bytes[..4]) && matches!(bytes[4], b'-' | b'/') {
            let separator = bytes[4];
            let month_len = if bytes[6] == separator { 1 } else { 2 };
            let day_start = 6 + month_len;
            if bytes[day_start - 1] != separator || !bytes[day_start].is_ascii_digit() {
                return false;
            }
            let day_len = if bytes
                .get(day_start + 1)
                .is_some_and(|byte| byte.is_ascii_digit())
            {
                2
            } else {
                1
            };
            (
                &bytes[..4],
                &bytes[5..5 + month_len],
                &bytes[day_start..day_start + day_len],
                &bytes[day_start + day_len..],
            )
        } else {
            return false;
        };
    if number(year).is_none_or(|value| value < 1000)
        || number(month).is_none_or(|value| !(1..=12).contains(&value))
        || number(day).is_none_or(|value| !(1..=31).contains(&value))
    {
        return false;
    }
    if rest.is_empty() {
        return true;
    }
    let time = if matches!(rest[0], b' ' | b'T') {
        &rest[1..]
    } else if digits(rest) && rest.len() == 6 {
        return number(&rest[..2]).is_some_and(|value| value < 24)
            && number(&rest[2..4]).is_some_and(|value| value < 60)
            && number(&rest[4..]).is_some_and(|value| value < 61);
    } else if digits(rest) {
        rest
    } else {
        return false;
    };
    let time = time.strip_suffix(b"Z").unwrap_or(time);
    let time = if time.len() > 6 && matches!(time[time.len() - 6], b'+' | b'-') {
        &time[..time.len() - 6]
    } else {
        time
    };
    let (clock, fraction) = match time.iter().position(|byte| *byte == b'.') {
        Some(at) => (&time[..at], &time[at + 1..]),
        None => (time, &time[time.len()..]),
    };
    if !fraction.is_empty() && !digits(fraction) {
        return false;
    }
    let parts = clock.split(|byte| *byte == b':').collect::<Vec<_>>();
    let clock_ok = |hour: &[u8], minute: &[u8]| {
        number(hour).is_some_and(|value| value < 24)
            && number(minute).is_some_and(|value| value < 60)
    };
    match parts.as_slice() {
        [hour] => digits(hour) && hour.len() <= 2,
        [hour, minute] => clock_ok(hour, minute),
        [hour, minute, second] => {
            clock_ok(hour, minute) && number(second).is_some_and(|value| value < 61)
        }
        _ => false,
    }
}

fn bounds_from(
    conn: &Connection,
    table: &str,
    column: &str,
    kind: dbcanon_driver::BoundsKind,
) -> Result<(Option<String>, Option<String>), DbCanonError> {
    let quoted = identifier(column);
    let filter = match kind {
        dbcanon_driver::BoundsKind::Numeric => {
            format!("typeof({quoted}) IN ('integer', 'real')")
        }
        dbcanon_driver::BoundsKind::DateTime => format!(
            "typeof({quoted}) = 'text' AND {quoted} GLOB '[0-9][0-9][0-9][0-9]*' AND {quoted} NOT GLOB '*[^0123456789/:. T-]*'"
        ),
    };
    let sql = format!(
        "SELECT CAST(MIN({quoted}) AS TEXT), CAST(MAX({quoted}) AS TEXT) FROM {} WHERE {filter}",
        identifier(table)
    );
    let bounds: (Option<String>, Option<String>) = conn
        .query_row(&sql, [], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(sqlite_error)?;
    let accept = |value: Option<String>| {
        value.filter(|value| match kind {
            dbcanon_driver::BoundsKind::Numeric => value.trim().parse::<f64>().is_ok(),
            dbcanon_driver::BoundsKind::DateTime => is_datetime_like(value),
        })
    };
    Ok((accept(bounds.0), accept(bounds.1)))
}

fn enum_values_from(
    conn: &Connection,
    table: &str,
    column: &str,
    threshold: u32,
) -> Result<Vec<dbcanon_types::EnumValue>, DbCanonError> {
    let quoted = identifier(column);
    let limit = threshold.saturating_add(1);
    let sql = format!(
        "SELECT CAST({quoted} AS TEXT), COUNT(*) FROM {} WHERE {quoted} IS NOT NULL \
         GROUP BY {quoted} ORDER BY COUNT(*) DESC, 1 LIMIT {limit}",
        identifier(table)
    );
    let mut stmt = conn.prepare(&sql).map_err(sqlite_error)?;
    let rows = stmt
        .query_map([], |row| {
            Ok(vec![
                row.get::<_, Option<String>>(0)?,
                row.get::<_, Option<i64>>(1)?.map(|count| count.to_string()),
            ])
        })
        .map_err(sqlite_error)?
        .collect::<Result<Vec<Vec<Option<String>>>, _>>()
        .map_err(sqlite_error)?;
    Ok(enum_distribution(
        Some(u64::from(threshold)),
        threshold,
        &rows,
    ))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn driver_for(path: &Path) -> SqliteDriver {
        SqliteDriver::new(ConnectionConfig {
            name: "fixture".to_string(),
            db_type: DriverKind::Sqlite,
            database: Some(path.to_string_lossy().into_owned()),
            host: None,
            port: None,
            username: None,
        })
        .unwrap()
    }

    #[test]
    fn constraint_names_come_from_the_create_statement_only() {
        let names = foreign_key_names(Some(
            "CREATE TABLE t (a TEXT DEFAULT 'FOREIGN', CONSTRAINT \"fk odd\"\"x\" FOREIGN KEY (a) REFERENCES p (x), b TEXT, foreign key (b) references q (y), CONSTRAINT fk_c FOREIGN KEY (b) REFERENCES q (y))",
        ));
        assert_eq!(
            names,
            vec![
                Some("fk odd\"x".to_string()),
                None,
                Some("fk_c".to_string())
            ]
        );
        assert!(foreign_key_names(None).is_empty());
        assert_eq!(
            foreign_key_names(Some("CREATE TABLE t (note TEXT DEFAULT 'FOREIGN KEY')")),
            Vec::<Option<String>>::new()
        );
    }

    #[test]
    fn text_columns_never_expose_raw_values_as_bounds() {
        let name_one = "张三丰 sentinel-name";
        let name_two = "李四 sentinel-name";
        let phone_one = "13900001234";
        let phone_two = "13800005678";
        let note_one = "sentinel free text 13.10.10";
        let note_two = "second sentinel free text";
        let (path, _guard) = build_test_database(
            "bounds-guard",
            "CREATE TABLE people (
               id INTEGER PRIMARY KEY, full_name TEXT, phone VARCHAR(20), amount DECIMAL(10, 2),
               born DATE, logged_at DATETIME, compact DATE, mixed DATE, badge CHAR(8), flag BOOLEAN, note TEXT);
             INSERT INTO people VALUES
               (1, '张三丰 sentinel-name', '13900001234', 10.50, '1990-01-01', '2026-01-02 03:04:05', '20210506', '2021-05-06', 'A1001', 1, 'sentinel free text 13.10.10'),
               (2, '李四 sentinel-name', '13800005678', 99.99, '1992-12-31', '2026-01-03T03:04:05.500', '20211231', 'not a date at all', 'B2002', 0, 'second sentinel free text'),
               (3, '王五 sentinel-name', '13700009090', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL);",
            "",
        );
        let profile = driver_for(&path)
            .read_profile(&ProfileRequest {
                table: "people".to_string(),
                columns: Vec::new(),
                low_cardinality_threshold: Some(1),
            })
            .unwrap();
        assert!(profile.unavailable_reason.is_none());
        for column in &profile.columns {
            assert!(
                column.enum_values.is_empty(),
                "{} must stay above the enum threshold",
                column.column
            );
        }
        let text = serde_json::to_string(&profile).unwrap();
        for raw in [
            name_one,
            name_two,
            "王五",
            phone_one,
            phone_two,
            "13700009090",
            note_one,
            note_two,
            "A1001",
            "B2002",
        ] {
            assert!(!text.contains(raw), "profile leaked {raw:?}: {text}");
        }
        let column = |name: &str| {
            profile
                .columns
                .iter()
                .find(|column| column.column == name)
                .unwrap()
        };
        for text_column in ["full_name", "phone", "badge", "flag", "note"] {
            assert_eq!(column(text_column).min_value, None, "{text_column} min");
            assert_eq!(column(text_column).max_value, None, "{text_column} max");
        }
        assert_eq!(column("note").null_ratio, Some(1.0 / 3.0));
        assert_eq!(column("note").distinct_count, Some(2));
        let bounds = |name: &str| {
            (
                column(name).min_value.clone(),
                column(name).max_value.clone(),
            )
        };
        assert_eq!(
            bounds("amount"),
            (Some("10.5".to_string()), Some("99.99".to_string()))
        );
        assert_eq!(
            bounds("born"),
            (
                Some("1990-01-01".to_string()),
                Some("1992-12-31".to_string())
            )
        );
        assert_eq!(
            bounds("logged_at"),
            (
                Some("2026-01-02 03:04:05".to_string()),
                Some("2026-01-03T03:04:05.500".to_string())
            )
        );
        assert_eq!(
            bounds("compact"),
            (None, None),
            "numbers stored by SQLite in a date column are not read as dates"
        );
        assert_eq!(bounds("mixed").0, Some("2021-05-06".to_string()));
        assert_eq!(
            bounds("mixed"),
            (
                Some("2021-05-06".to_string()),
                Some("2021-05-06".to_string())
            ),
            "a value that is not a date must not be output"
        );
    }

    #[test]
    fn date_time_check_rejects_anything_that_is_not_a_date() {
        for value in [
            "2026-01-02",
            "2026/1/2",
            "2026-01-02 03:04",
            "2026-01-02T03:04:05.5Z",
            "20260102",
            "20260102030405",
        ] {
            assert!(is_datetime_like(value), "{value}");
        }
        for value in [
            "",
            "2026-13-02",
            "2026-01-02 24:00",
            "13900001234",
            "not a date at all",
            "2026-01-02 hello",
            "2026-01-02 03:04:05.abc",
            "sentinel free text 13.10.10",
        ] {
            assert!(!is_datetime_like(value), "{value}");
        }
    }

    fn values(column: &ColumnProfile) -> Vec<(&str, u64)> {
        column
            .enum_values
            .iter()
            .map(|value| (value.value.as_str(), value.count))
            .collect()
    }

    #[test]
    fn catalog_reads_named_composite_and_implicit_foreign_keys() {
        let (path, _guard) = build_test_database(
            "fk-catalog",
            "CREATE TABLE customers (id INTEGER PRIMARY KEY, code TEXT UNIQUE);
             CREATE TABLE orders (
               id INTEGER PRIMARY KEY, customer_id INTEGER, region_id INTEGER,
               CONSTRAINT fk_order_customer FOREIGN KEY (customer_id) REFERENCES customers (id));
             CREATE TABLE items (a TEXT, b TEXT, PRIMARY KEY (a, b));
             CREATE TABLE lines (a TEXT, b TEXT, FOREIGN KEY (a, b) REFERENCES items (a, b));
             CREATE TABLE staff (id INTEGER PRIMARY KEY, manager_id INTEGER REFERENCES staff);
             CREATE VIEW open_orders AS SELECT id FROM orders;",
            "",
        );
        let catalog = driver_for(&path).read_catalog().unwrap();
        assert!(catalog.foreign_keys.unavailable_reason.is_none());
        let keys = &catalog.foreign_keys.constraints;
        assert_eq!(keys.len(), 3);
        assert_eq!(keys[0].from_table, "lines");
        assert_eq!(keys[0].from_columns, vec!["a", "b"]);
        assert_eq!(keys[0].to_table, "items");
        assert_eq!(keys[0].to_columns, vec!["a", "b"]);
        assert_eq!(keys[1].from_table, "orders");
        assert_eq!(keys[1].name.as_deref(), Some("fk_order_customer"));
        assert_eq!(keys[1].to_columns, vec!["id"]);
        assert!(keys.iter().all(|key| key.from_table != "open_orders"));
        assert_eq!(keys[2].from_table, "staff");
        assert!(keys[2].name.is_none());
        assert_eq!(keys[2].to_table, "staff");
        assert_eq!(keys[2].to_columns, vec!["id"]);
    }

    #[test]
    fn profile_lists_only_low_cardinality_columns_without_raw_rows() {
        let (path, _guard) = build_test_database(
            "enum-profile",
            "CREATE TABLE orders (
               id INTEGER PRIMARY KEY, status TEXT, memo TEXT, flag INTEGER);",
            "INSERT INTO orders (status, memo, flag) VALUES
               ('paid', 'note one', 1), ('paid', 'note two', 0), ('paid', 'note three', 1),
               ('new', 'note four', 0), ('paid', 'note five', 1), ('new', NULL, NULL),
               ('void', 'free text that is far too long to be an enum label', NULL), ('paid', 'x', 1);",
        );
        let driver = driver_for(&path);
        let profile = driver
            .read_profile(&ProfileRequest {
                table: "orders".to_string(),
                columns: Vec::new(),
                low_cardinality_threshold: Some(2),
            })
            .unwrap();
        assert!(profile.unavailable_reason.is_none());
        let column = |name: &str| {
            profile
                .columns
                .iter()
                .find(|column| column.column == name)
                .unwrap()
        };
        assert!(values(column("status")).is_empty());
        assert_eq!(values(column("flag")), vec![("1", 4), ("0", 2)]);
        assert_eq!(column("flag").null_ratio, Some(0.25));
        assert!(values(column("memo")).is_empty());
        assert!(values(column("id")).is_empty());
        let relaxed = driver
            .read_profile(&ProfileRequest {
                table: "orders".to_string(),
                columns: vec!["status".to_string()],
                low_cardinality_threshold: Some(3),
            })
            .unwrap();
        assert_eq!(
            values(&relaxed.columns[0]),
            vec![("paid", 5), ("new", 2), ("void", 1)]
        );
        for column in &profile.columns {
            for value in &column.enum_values {
                assert!(
                    !value.value.contains("note ") && !value.value.contains("free text"),
                    "{}",
                    value.value
                );
            }
        }
    }
}
