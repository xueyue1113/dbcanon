use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use dbcanon_driver::{create_driver_with_password, DriverFactory, QueryExecutionContext};
use dbcanon_query::{
    FileQueryHistoryStore, QueryCancelInput, QueryCancelResult, QueryExecuteInput, QueryExecutor,
    QueryHistoryListInput, QueryHistoryListResult, QueryHistoryStore, QueryOutcome, QueryService,
    SavedSqlEntry, SavedSqlListInput, SavedSqlOpenInput, SavedSqlOpenResult, SavedSqlSaveInput,
    SavedSqlSaveResult, SavedSqlStore, QUERIES_DIR, SAVED_METADATA_DIR,
};
use dbcanon_types::{
    ConnectionTarget as DriverTarget, DbCanonError, DriverKind, QueryLimits, QueryResultView,
};
use serde::Deserialize;
use tauri::State;

use crate::connections::app_data_dir;
use crate::{command_result, password_for_connection};

pub struct KeyringQueryExecutor {
    factories: Vec<Arc<dyn DriverFactory>>,
}

impl KeyringQueryExecutor {
    pub fn new(factories: Vec<Arc<dyn DriverFactory>>) -> Self {
        Self { factories }
    }

    fn password_for(
        &self,
        kind: DriverKind,
        connection_id: Option<&str>,
    ) -> Result<Option<String>, DbCanonError> {
        match connection_id
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(id) => password_for_connection(id, kind),
            None => Ok(None),
        }
    }
}

#[async_trait]
impl QueryExecutor for KeyringQueryExecutor {
    async fn execute(
        &self,
        target: &DriverTarget,
        sql: &str,
        limits: QueryLimits,
        context: &QueryExecutionContext,
        connection_id: Option<&str>,
    ) -> Result<QueryResultView, DbCanonError> {
        let password = self.password_for(target.config.db_type, connection_id)?;
        let driver = create_driver_with_password(target, password.as_deref(), &self.factories)?;
        driver.execute_readonly_with(sql, limits, context).await
    }
}

pub struct QueryRuntime {
    service: Arc<QueryService>,
    history: FileQueryHistoryStore,
}

impl QueryRuntime {
    pub fn new() -> Self {
        let factories = crate::registered_driver_factories();
        Self {
            service: Arc::new(QueryService::new(Arc::new(KeyringQueryExecutor::new(
                factories,
            )))),
            history: FileQueryHistoryStore::new(history_path()),
        }
    }
}

impl Default for QueryRuntime {
    fn default() -> Self {
        Self::new()
    }
}

fn history_path() -> PathBuf {
    app_data_dir().join("query-history.jsonl")
}

#[tauri::command]
pub async fn query_execute(
    input: QueryExecuteInput,
    runtime: State<'_, QueryRuntime>,
) -> Result<QueryOutcome, String> {
    let outcome = runtime.service.execute(input).await;
    runtime
        .history
        .append(&outcome.audit)
        .map_err(|error| error.to_string())?;
    Ok(outcome)
}

#[tauri::command]
pub async fn query_cancel(
    input: QueryCancelInput,
    runtime: State<'_, QueryRuntime>,
) -> Result<QueryCancelResult, String> {
    Ok(runtime.service.cancel(input).await)
}

#[tauri::command]
pub fn query_history_list(
    input: QueryHistoryListInput,
    runtime: State<'_, QueryRuntime>,
) -> Result<QueryHistoryListResult, String> {
    command_result(|| runtime.history.list(input.limit, input.cursor.as_deref()))
}

#[tauri::command]
pub fn saved_sql_list(input: SavedSqlListInput) -> Result<Vec<SavedSqlEntry>, String> {
    command_result(|| SavedSqlStore.list(&input))
}

#[tauri::command]
pub fn saved_sql_save(input: SavedSqlSaveInput) -> Result<SavedSqlSaveResult, String> {
    command_result(|| SavedSqlStore.save(&input).map(|outcome| outcome.result))
}

#[tauri::command]
pub fn saved_sql_open(input: SavedSqlOpenInput) -> Result<SavedSqlOpenResult, String> {
    command_result(|| SavedSqlStore.open(&input))
}

#[derive(Debug, Clone, Deserialize)]
pub struct SavedSqlRenameInput {
    pub project_root: String,
    pub path: String,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SavedSqlDeleteInput {
    pub project_root: String,
    pub path: String,
}

fn sanitize_saved_sql_name(raw: &str) -> Result<String, DbCanonError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains("..") {
        return Err(DbCanonError::InvalidInput(
            "saved SQL name is invalid".to_string(),
        ));
    }
    let stem = trimmed
        .len()
        .checked_sub(4)
        .filter(|&idx| idx > 0 && trimmed.is_char_boundary(idx))
        .and_then(|idx| {
            trimmed[idx..]
                .eq_ignore_ascii_case(".sql")
                .then_some(&trimmed[..idx])
        })
        .unwrap_or(trimmed);
    let sanitized: String = stem
        .chars()
        .map(|ch| {
            if matches!(
                ch,
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0'
            ) || ch.is_control()
            {
                '_'
            } else {
                ch
            }
        })
        .collect();
    let cleaned = sanitized.trim().trim_end_matches('.').trim();
    if cleaned.is_empty() || cleaned.starts_with('.') {
        return Err(DbCanonError::InvalidInput(
            "saved SQL name is invalid".to_string(),
        ));
    }
    Ok(format!("{cleaned}.sql"))
}

fn resolve_saved_sql_path(
    project_root: &str,
    raw_path: &str,
) -> Result<(PathBuf, PathBuf), DbCanonError> {
    let root_text = project_root.trim();
    let path_text = raw_path.trim();
    if root_text.is_empty() || path_text.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "project_root and path are required".to_string(),
        ));
    }
    if path_text.contains('\0') || path_text.contains("..") {
        return Err(DbCanonError::InvalidInput(
            "saved SQL path cannot leave the project queries directory".to_string(),
        ));
    }
    let root = PathBuf::from(root_text);
    let queries_dir = root.join(QUERIES_DIR);
    let queries_canon = fs::canonicalize(&queries_dir).map_err(|error| {
        DbCanonError::Io(format!(
            "cannot resolve project queries directory {}: {error}",
            queries_dir.display()
        ))
    })?;
    let candidate = if Path::new(path_text).is_absolute() {
        PathBuf::from(path_text)
    } else {
        let normalized = path_text.replace('\\', "/");
        if normalized.starts_with(&format!("{QUERIES_DIR}/")) {
            root.join(normalized)
        } else {
            queries_dir.join(normalized)
        }
    };
    let target_canon = fs::canonicalize(&candidate).map_err(|error| {
        DbCanonError::Io(format!(
            "saved SQL not found in project queries directory: {error}"
        ))
    })?;
    let inside = target_canon.starts_with(&queries_canon)
        && target_canon.parent() == Some(queries_canon.as_path());
    if !inside || !target_canon.is_file() {
        return Err(DbCanonError::InvalidInput(
            "saved SQL path cannot leave the project queries directory".to_string(),
        ));
    }
    let is_sql = target_canon
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("sql"));
    if !is_sql {
        return Err(DbCanonError::InvalidInput(
            "saved SQL path must point to a .sql file".to_string(),
        ));
    }
    Ok((queries_canon, target_canon))
}

fn stem_of(path: &Path) -> Option<String> {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
}

fn move_saved_sql_metadata(
    queries_dir: &Path,
    old_stem: &str,
    new_stem: &str,
    new_relative: &str,
) -> Result<(), DbCanonError> {
    let meta_dir = queries_dir.join(SAVED_METADATA_DIR);
    let old_meta = meta_dir.join(format!("{old_stem}.json"));
    if !old_meta.is_file() {
        return Ok(());
    }
    let new_meta = meta_dir.join(format!("{new_stem}.json"));
    let text = fs::read_to_string(&old_meta).map_err(|error| {
        DbCanonError::Io(format!(
            "cannot read saved SQL metadata {}: {error}",
            old_meta.display()
        ))
    })?;
    let mut value: serde_json::Value = serde_json::from_str(&text).map_err(|error| {
        DbCanonError::Parse(format!("saved SQL metadata parse failed: {error}"))
    })?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert(
            "path".to_string(),
            serde_json::Value::String(new_relative.to_string()),
        );
        obj.insert(
            "title".to_string(),
            serde_json::Value::String(new_stem.to_string()),
        );
    }
    let content = serde_json::to_string_pretty(&value).map_err(|error| {
        DbCanonError::Parse(format!("saved SQL metadata serialization failed: {error}"))
    })?;
    fs::write(&new_meta, content).map_err(|error| {
        DbCanonError::Io(format!(
            "cannot write saved SQL metadata {}: {error}",
            new_meta.display()
        ))
    })?;
    let same_meta = old_meta == new_meta
        || fs::canonicalize(&old_meta).ok() == fs::canonicalize(&new_meta).ok();
    if !same_meta {
        let _ = fs::remove_file(&old_meta);
    }
    Ok(())
}

fn remove_saved_sql_metadata(queries_dir: &Path, stem: &str) {
    let meta = queries_dir
        .join(SAVED_METADATA_DIR)
        .join(format!("{stem}.json"));
    if meta.is_file() {
        let _ = fs::remove_file(meta);
    }
}

#[tauri::command]
pub fn saved_sql_rename(input: SavedSqlRenameInput) -> Result<SavedSqlEntry, String> {
    command_result(|| {
        let (queries_canon, source_canon) =
            resolve_saved_sql_path(&input.project_root, &input.path)?;
        let new_file_name = sanitize_saved_sql_name(&input.name)?;
        let dest_path = queries_canon.join(&new_file_name);
        if dest_path.parent() != Some(queries_canon.as_path())
            || !dest_path.starts_with(&queries_canon)
        {
            return Err(DbCanonError::InvalidInput(
                "saved SQL target path cannot leave the project queries directory".to_string(),
            ));
        }
        let same_file = dest_path == source_canon
            || fs::canonicalize(&dest_path).ok().as_ref() == Some(&source_canon);
        if !same_file && dest_path.exists() {
            return Err(DbCanonError::InvalidInput(format!(
                "saved SQL already exists: {new_file_name}"
            )));
        }
        let old_stem = stem_of(&source_canon)
            .ok_or_else(|| DbCanonError::InvalidInput("saved SQL file has no name".to_string()))?;
        let new_stem = stem_of(&dest_path)
            .ok_or_else(|| DbCanonError::InvalidInput("saved SQL name is invalid".to_string()))?;
        let new_relative = format!("{QUERIES_DIR}/{new_file_name}");
        if dest_path != source_canon {
            fs::rename(&source_canon, &dest_path).map_err(|error| {
                DbCanonError::Io(format!("cannot rename saved SQL file: {error}"))
            })?;
        }
        move_saved_sql_metadata(&queries_canon, &old_stem, &new_stem, &new_relative)?;
        let list = SavedSqlStore.list(&SavedSqlListInput {
            project_root: input.project_root.clone(),
        })?;
        list.into_iter()
            .find(|entry| entry.path == new_relative)
            .ok_or_else(|| {
                DbCanonError::InvalidInput(
                    "saved SQL has no recorded target after rename".to_string(),
                )
            })
    })
}

#[tauri::command]
pub fn saved_sql_delete(input: SavedSqlDeleteInput) -> Result<bool, String> {
    command_result(|| {
        let (queries_canon, source_canon) =
            resolve_saved_sql_path(&input.project_root, &input.path)?;
        let stem = stem_of(&source_canon);
        fs::remove_file(&source_canon)
            .map_err(|error| DbCanonError::Io(format!("cannot delete saved SQL file: {error}")))?;
        if let Some(stem) = stem {
            remove_saved_sql_metadata(&queries_canon, &stem);
        }
        Ok(true)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_query::{ConnectionTarget, QueryExecuteInput, QuerySource};
    use std::fs;
    use std::path::{Path, PathBuf};

    fn demo_db(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dbcanon-query-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("demo.db");
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection
            .execute_batch("create table orders (id integer primary key, code text); insert into orders values (1, 'A');")
            .unwrap();
        path
    }

    fn target(path: &Path) -> ConnectionTarget {
        ConnectionTarget {
            db_type: "sqlite".to_string(),
            connection_name: "demo".to_string(),
            connection_id: None,
            database: None,
            sqlite_path: Some(path.to_string_lossy().into_owned()),
            host: None,
            port: None,
            username: None,
        }
    }

    fn service() -> QueryService {
        QueryService::new(Arc::new(KeyringQueryExecutor::new(
            crate::registered_driver_factories(),
        )))
    }

    #[tokio::test]
    async fn execute_reaches_the_real_driver_and_returns_rows() {
        let path = demo_db("select");
        let outcome = service()
            .execute(QueryExecuteInput {
                execution_id: "exec-1".to_string(),
                target: target(&path),
                sql: "select id, code from orders".to_string(),
                limits: QueryLimits::default(),
                source: QuerySource::Adhoc,
                project_root: None,
                sql_file: None,
            })
            .await;
        assert_eq!(outcome.status, dbcanon_query::QueryStatus::Succeeded);
        let result = outcome.result.expect("result");
        assert_eq!(result.rows.len(), 1);
        assert_eq!(outcome.audit.rows_returned, 1);
    }

    #[tokio::test]
    async fn write_statements_are_blocked_before_the_driver() {
        let path = demo_db("write");
        let outcome = service()
            .execute(QueryExecuteInput {
                execution_id: "exec-2".to_string(),
                target: target(&path),
                sql: "delete from orders".to_string(),
                limits: QueryLimits::default(),
                source: QuerySource::Adhoc,
                project_root: None,
                sql_file: None,
            })
            .await;
        assert_eq!(outcome.status, dbcanon_query::QueryStatus::Failed);
        let error = outcome.error.expect("error");
        assert_eq!(error.kind, dbcanon_query::error_kind::VALIDATION);
        assert!(error.message.contains("read-only"));
        assert_eq!(error.code, None);
        assert_eq!(error.suggestion, None);
        let serialized = serde_json::to_value(&error).unwrap();
        assert!(serialized.get("code").is_none());
        assert!(serialized.get("suggestion").is_none());
        let connection = rusqlite::Connection::open(&path).unwrap();
        let count: i64 = connection
            .query_row("select count(*) from orders", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn subquery_limit_failure_carries_code_and_suggestion() {
        let path = demo_db("subquery-limit");
        let outcome = service()
            .execute(QueryExecuteInput {
                execution_id: "exec-3".to_string(),
                target: target(&path),
                sql: "select * from (select id from orders limit 1) x".to_string(),
                limits: QueryLimits::default(),
                source: QuerySource::Adhoc,
                project_root: None,
                sql_file: None,
            })
            .await;
        assert_eq!(outcome.status, dbcanon_query::QueryStatus::Failed);
        let error = outcome.error.expect("error");
        assert_eq!(error.kind, dbcanon_query::error_kind::VALIDATION);
        assert!(error.message.contains("read-only"));
        assert_eq!(error.code.as_deref(), Some("limit_in_subquery"));
        assert!(error
            .suggestion
            .as_deref()
            .unwrap_or_default()
            .contains("ROW_NUMBER() OVER"));
        let serialized = serde_json::to_value(&error).unwrap();
        assert_eq!(serialized["code"], "limit_in_subquery");
        assert!(serialized["suggestion"]
            .as_str()
            .unwrap()
            .contains("ROW_NUMBER()"));
        let connection = rusqlite::Connection::open(&path).unwrap();
        let count: i64 = connection
            .query_row("select count(*) from orders", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn cancel_of_unknown_execution_is_terminal() {
        let result = service()
            .cancel(QueryCancelInput {
                execution_id: "missing".to_string(),
            })
            .await;
        assert!(!result.requested);
        assert!(result.terminal);
    }

    fn saved_sql_fixture(tag: &str) -> (PathBuf, String) {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-saved-sql-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let db = dir.join("demo.db");
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute("create table t (id integer primary key)", [])
            .unwrap();
        let saved = saved_sql_save(SavedSqlSaveInput {
            project_root: dir.to_string_lossy().to_string(),
            path: Some("first.sql".to_string()),
            sql: "select id from t".to_string(),
            target: target(&db),
            include_in_governance: false,
        })
        .unwrap();
        (dir, saved.path)
    }

    #[test]
    fn saved_sql_rename_moves_file_and_metadata_and_blocks_overwrite() {
        let (dir, first_path) = saved_sql_fixture("rename");
        let root = dir.to_string_lossy().to_string();
        let db = dir.join("demo.db");
        let second = saved_sql_save(SavedSqlSaveInput {
            project_root: root.clone(),
            path: Some("second.sql".to_string()),
            sql: "select id from t limit 1".to_string(),
            target: target(&db),
            include_in_governance: false,
        })
        .unwrap();

        let renamed = saved_sql_rename(SavedSqlRenameInput {
            project_root: root.clone(),
            path: first_path,
            name: "renamed_query".to_string(),
        })
        .unwrap();
        assert_eq!(renamed.path, "queries/renamed_query.sql");
        assert_eq!(renamed.title, "renamed_query");
        assert!(dir.join("queries/renamed_query.sql").is_file());
        assert!(!dir.join("queries/first.sql").exists());
        assert!(dir.join("queries/.saved/renamed_query.json").is_file());
        assert!(!dir.join("queries/.saved/first.json").exists());

        let overwrite_err = saved_sql_rename(SavedSqlRenameInput {
            project_root: root,
            path: second.path,
            name: "renamed_query.sql".to_string(),
        });
        assert!(overwrite_err.is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_sql_delete_removes_file_and_metadata() {
        let (dir, path) = saved_sql_fixture("delete");
        let root = dir.to_string_lossy().to_string();
        let deleted = saved_sql_delete(SavedSqlDeleteInput {
            project_root: root.clone(),
            path,
        })
        .unwrap();
        assert!(deleted);
        assert!(!dir.join("queries/first.sql").exists());
        assert!(!dir.join("queries/.saved/first.json").exists());
        let remaining = saved_sql_list(SavedSqlListInput { project_root: root }).unwrap();
        assert!(remaining.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_sql_rename_and_delete_reject_path_traversal() {
        let (dir, _path) = saved_sql_fixture("traversal");
        let root = dir.to_string_lossy().to_string();
        let outside = dir.join("secret.sql");
        fs::write(&outside, "select 1").unwrap();

        let rename_err = saved_sql_rename(SavedSqlRenameInput {
            project_root: root.clone(),
            path: "../secret.sql".to_string(),
            name: "pwned".to_string(),
        });
        assert!(rename_err.is_err());

        let delete_err = saved_sql_delete(SavedSqlDeleteInput {
            project_root: root.clone(),
            path: "../secret.sql".to_string(),
        });
        assert!(delete_err.is_err());
        assert!(outside.is_file());

        let abs_err = saved_sql_delete(SavedSqlDeleteInput {
            project_root: root,
            path: outside.to_string_lossy().to_string(),
        });
        assert!(abs_err.is_err());
        assert!(outside.is_file());
        let _ = fs::remove_dir_all(&dir);
    }
}
