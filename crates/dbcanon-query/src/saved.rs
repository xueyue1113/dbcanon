use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_sql::{check_readonly_sql, dialect::SqlDialect};
use dbcanon_types::{DbCanonError, DriverKind, SourceKind, SqlDocument};
use serde::{Deserialize, Serialize};

use crate::digest::{iso8601_utc, normalize_sql, now_iso8601, sha256_hex};
use crate::dto::{
    ConnectionTarget, SavedSqlEntry, SavedSqlListInput, SavedSqlOpenInput, SavedSqlOpenResult,
    SavedSqlSaveInput, SavedSqlSaveResult,
};

pub const QUERIES_DIR: &str = "queries";
pub const SAVED_METADATA_DIR: &str = ".saved";
pub const CONNECTION_FILE: &str = "connection.json";
const SQL_EXTENSION: &str = "sql";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedSqlSaveOutcome {
    pub result: SavedSqlSaveResult,
    pub title: String,
    pub governance: Option<SqlDocument>,
}

#[derive(Debug, Clone, Default)]
pub struct SavedSqlStore;

impl SavedSqlStore {
    pub fn list(&self, input: &SavedSqlListInput) -> Result<Vec<SavedSqlEntry>, DbCanonError> {
        let root = project_root(&input.project_root)?;
        let queries = root.join(QUERIES_DIR);
        if !queries.is_dir() {
            return Ok(Vec::new());
        }
        let mut files: Vec<PathBuf> = fs::read_dir(&queries)
            .map_err(|error| {
                DbCanonError::Io(format!(
                    "cannot read the project queries directory {}: {error}",
                    queries.display()
                ))
            })?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.is_file() && is_sql_file(path))
            .collect();
        files.sort();
        let mut entries = Vec::with_capacity(files.len());
        for path in files {
            let Some(target) = self.target_for(&root, &path) else {
                continue;
            };
            entries.push(SavedSqlEntry {
                path: relative_path(&path)?,
                title: title_of(&path),
                updated_at: updated_at(&path),
                target,
            });
        }
        Ok(entries)
    }

    pub fn save(&self, input: &SavedSqlSaveInput) -> Result<SavedSqlSaveOutcome, DbCanonError> {
        let root = project_root(&input.project_root)?;
        let kind = input.target.driver_kind()?;
        check_readonly_sql(&input.sql, SqlDialect::for_driver(kind)).map_err(|reason| {
            DbCanonError::InvalidInput(format!("read-only SQL validation failed: {reason}"))
        })?;
        let queries = root.join(QUERIES_DIR);
        fs::create_dir_all(&queries).map_err(|error| {
            DbCanonError::Io(format!(
                "cannot create the project queries directory {}: {error}",
                queries.display()
            ))
        })?;
        let file_name = match input.path.as_deref().map(str::trim) {
            Some(value) if !value.is_empty() => safe_file_name(value)?,
            _ => generated_file_name(&input.sql),
        };
        let path = queries.join(&file_name);
        write_file_atomically(&path, &input.sql, "saved SQL")?;
        let title = title_of(&path);
        let relative = format!("{QUERIES_DIR}/{file_name}");
        self.write_metadata(&root, &relative, &title, &input.target)?;
        let governance = if input.include_in_governance {
            Some(SqlDocument {
                source_kind: SourceKind::SqlFile,
                source_name: title.clone(),
                relative_path: Some(relative.clone()),
                dialect: SqlDialect::for_driver(kind).as_str().to_string(),
                text: input.sql.clone(),
            })
        } else {
            None
        };
        Ok(SavedSqlSaveOutcome {
            result: SavedSqlSaveResult { path: relative },
            title,
            governance,
        })
    }

    pub fn open(&self, input: &SavedSqlOpenInput) -> Result<SavedSqlOpenResult, DbCanonError> {
        let root = project_root(&input.project_root)?;
        let file_name = safe_file_name(&input.path)?;
        let path = root.join(QUERIES_DIR).join(&file_name);
        if !path.is_file() {
            return Err(DbCanonError::Io(format!(
                "saved SQL not found in the project queries directory: {}",
                input.path.trim()
            )));
        }
        let sql = fs::read_to_string(&path).map_err(|error| {
            DbCanonError::Io(format!("cannot read saved SQL {}: {error}", path.display()))
        })?;
        let target = self.target_for(&root, &path).ok_or_else(|| {
            DbCanonError::InvalidInput(format!(
                "saved SQL has no recorded target: {}; save it through the query workbench so the database type is stored",
                input.path.trim()
            ))
        })?;
        Ok(SavedSqlOpenResult {
            path: relative_path(&path)?,
            title: title_of(&path),
            sql,
            target,
        })
    }

    fn target_for(&self, root: &Path, path: &Path) -> Option<ConnectionTarget> {
        self.read_metadata(root, path)
            .map(|metadata| metadata.target)
            .or_else(|| project_connection_target(root))
    }

    fn metadata_path(&self, root: &Path, path: &Path) -> PathBuf {
        root.join(QUERIES_DIR)
            .join(SAVED_METADATA_DIR)
            .join(format!("{}.json", title_of(path)))
    }

    fn read_metadata(&self, root: &Path, path: &Path) -> Option<StoredSavedSql> {
        let text = fs::read_to_string(self.metadata_path(root, path)).ok()?;
        serde_json::from_str(&text).ok()
    }

    fn write_metadata(
        &self,
        root: &Path,
        relative: &str,
        title: &str,
        target: &ConnectionTarget,
    ) -> Result<(), DbCanonError> {
        let path = root
            .join(QUERIES_DIR)
            .join(SAVED_METADATA_DIR)
            .join(format!("{title}.json"));
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                DbCanonError::Io(format!(
                    "cannot create the saved SQL metadata directory {}: {error}",
                    parent.display()
                ))
            })?;
        }
        let metadata = StoredSavedSql {
            path: relative.to_string(),
            title: title.to_string(),
            target: target.clone(),
            saved_at: now_iso8601(),
        };
        let content = serde_json::to_string_pretty(&metadata).map_err(|error| {
            DbCanonError::Parse(format!("saved SQL metadata serialization failed: {error}"))
        })?;
        write_file_atomically(&path, &content, "saved SQL metadata")
    }
}

fn write_file_atomically(path: &Path, content: &str, label: &str) -> Result<(), DbCanonError> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or(0);
    let temp = path.with_extension(format!("tmp.{}.{}", std::process::id(), nanos));
    fs::write(&temp, content).map_err(|error| {
        DbCanonError::Io(format!("cannot write {label} {}: {error}", path.display()))
    })?;
    if let Err(first_err) = fs::rename(&temp, path) {
        if path.exists() {
            let _ = fs::remove_file(path);
            if let Err(second_err) = fs::rename(&temp, path) {
                let _ = fs::remove_file(&temp);
                return Err(DbCanonError::Io(format!(
                    "cannot write {label} {}: {second_err}",
                    path.display()
                )));
            }
        } else {
            let _ = fs::remove_file(&temp);
            return Err(DbCanonError::Io(format!(
                "cannot write {label} {}: {first_err}",
                path.display()
            )));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredSavedSql {
    path: String,
    title: String,
    target: ConnectionTarget,
    saved_at: String,
}

#[derive(Debug, Deserialize)]
struct StoredConnection {
    #[serde(default)]
    db_type: Option<String>,
    #[serde(default)]
    config: Option<StoredConnectionConfig>,
}

#[derive(Debug, Deserialize)]
struct StoredConnectionConfig {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    db_type: Option<String>,
    #[serde(default)]
    database: Option<String>,
    #[serde(default)]
    host: Option<String>,
    #[serde(default)]
    port: Option<u16>,
    #[serde(default)]
    username: Option<String>,
}

fn project_connection_target(root: &Path) -> Option<ConnectionTarget> {
    let text = fs::read_to_string(root.join(CONNECTION_FILE)).ok()?;
    let stored: StoredConnection = serde_json::from_str(&text).ok()?;
    let config = stored.config?;
    let db_type = stored.db_type.or(config.db_type)?;
    let kind = DriverKind::parse(&db_type).ok()?;
    let name = config.name.unwrap_or_default();
    Some(match kind {
        DriverKind::Sqlite => ConnectionTarget {
            db_type: kind.as_str().to_string(),
            connection_name: config.database.clone().unwrap_or(name),
            connection_id: None,
            database: None,
            sqlite_path: config.database,
            host: None,
            port: None,
            username: None,
        },
        DriverKind::Mysql
        | DriverKind::Postgres
        | DriverKind::Doris
        | DriverKind::StarRocks
        | DriverKind::ClickHouse
        | DriverKind::Mssql => ConnectionTarget {
            db_type: kind.as_str().to_string(),
            connection_name: name,
            connection_id: None,
            database: config.database,
            sqlite_path: None,
            host: config.host,
            port: config.port,
            username: config.username,
        },
    })
}

fn project_root(value: &str) -> Result<PathBuf, DbCanonError> {
    let root = value.trim();
    if root.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "project_root is required".to_string(),
        ));
    }
    Ok(PathBuf::from(root))
}

fn is_sql_file(path: &Path) -> bool {
    path.extension()
        .map(|extension| extension.eq_ignore_ascii_case(SQL_EXTENSION))
        .unwrap_or(false)
}

fn title_of(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "query".to_string())
}

fn relative_path(path: &Path) -> Result<String, DbCanonError> {
    let file_name = path.file_name().ok_or_else(|| {
        DbCanonError::InvalidInput(format!(
            "saved SQL path has no file name: {}",
            path.display()
        ))
    })?;
    Ok(format!("{QUERIES_DIR}/{}", file_name.to_string_lossy()))
}

fn updated_at(path: &Path) -> String {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .map(iso8601_utc)
        .unwrap_or_else(|_| now_iso8601())
}

fn generated_file_name(sql: &str) -> String {
    let digest = sha256_hex(normalize_sql(sql).as_bytes());
    format!("query-{}.sql", &digest[..8])
}

fn safe_file_name(raw: &str) -> Result<String, DbCanonError> {
    let normalized = raw.trim().replace('\\', "/");
    let relative = normalized
        .strip_prefix(&format!("{QUERIES_DIR}/"))
        .unwrap_or(&normalized);
    if relative.is_empty() || relative == "." || relative == ".." || relative.starts_with('.') {
        return Err(DbCanonError::InvalidInput(format!(
            "saved SQL path must be a plain file name inside the project queries directory: {raw}"
        )));
    }
    if relative.contains('/')
        || relative.contains(':')
        || relative.contains("..")
        || Path::new(relative).is_absolute()
        || relative
            .chars()
            .any(|character| matches!(character, '*' | '?' | '"' | '<' | '>' | '|' | '\0'))
    {
        return Err(DbCanonError::InvalidInput(format!(
            "saved SQL path cannot leave the project queries directory: {raw}"
        )));
    }
    if relative
        .to_ascii_lowercase()
        .ends_with(&format!(".{SQL_EXTENSION}"))
    {
        Ok(relative.to_string())
    } else {
        Ok(format!("{relative}.{SQL_EXTENSION}"))
    }
}
