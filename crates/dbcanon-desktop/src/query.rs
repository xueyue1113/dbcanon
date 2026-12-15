use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use dbcanon_driver::{create_driver_with_password, DriverFactory, QueryExecutionContext};
use dbcanon_query::{
    FileQueryHistoryStore, QueryCancelInput, QueryCancelResult, QueryExecuteInput, QueryExecutor,
    QueryHistoryListInput, QueryHistoryListResult, QueryHistoryStore, QueryOutcome, QueryService,
    SavedSqlEntry, SavedSqlListInput, SavedSqlOpenInput, SavedSqlOpenResult, SavedSqlSaveInput,
    SavedSqlSaveResult, SavedSqlStore,
};
use dbcanon_types::{
    ConnectionTarget as DriverTarget, DbCanonError, DriverKind, QueryLimits, QueryResultView,
};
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
}
