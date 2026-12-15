use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use dbcanon_driver::QueryExecutionContext;
use dbcanon_sql::{check_readonly_sql, dialect::SqlDialect};
use dbcanon_types::{DbCanonError, QueryResultView, TruncationReason};

use crate::digest::{elapsed_ms, iso8601_utc, sql_digest};
use crate::dto::{
    error_kind, QueryAuditEntry, QueryCancelInput, QueryCancelResult, QueryError,
    QueryExecuteInput, QueryOutcome, QueryStatus,
};
use crate::executor::QueryExecutor;

pub struct QueryService {
    executor: Arc<dyn QueryExecutor>,
    executions: Mutex<HashMap<String, QueryExecutionContext>>,
}

impl QueryService {
    pub fn new(executor: Arc<dyn QueryExecutor>) -> Self {
        Self {
            executor,
            executions: Mutex::new(HashMap::new()),
        }
    }

    pub fn executor(&self) -> &Arc<dyn QueryExecutor> {
        &self.executor
    }

    pub async fn execute(&self, input: QueryExecuteInput) -> QueryOutcome {
        let started = Instant::now();
        let execution_id = input.execution_id.trim().to_string();
        let context = QueryExecutionContext::new();
        let (run, registered) = self.run(&input, &execution_id, &context).await;
        if registered {
            self.release(&execution_id);
        }
        let executed_at = iso8601_utc(SystemTime::now());
        let audit = audit_entry(&input, &execution_id, &run, &executed_at, started);
        QueryOutcome {
            execution_id,
            status: run.status,
            result: run.result,
            error: run.error,
            audit,
        }
    }

    pub async fn cancel(&self, input: QueryCancelInput) -> QueryCancelResult {
        let execution_id = input.execution_id.trim().to_string();
        let Some(context) = self.context_of(&execution_id) else {
            return QueryCancelResult {
                requested: false,
                terminal: true,
                database_terminal: None,
            };
        };
        let database_terminal = context.request_cancel().await;
        QueryCancelResult {
            requested: true,
            terminal: false,
            database_terminal,
        }
    }

    pub fn is_running(&self, execution_id: &str) -> bool {
        self.context_of(execution_id.trim()).is_some()
    }

    pub fn running_count(&self) -> usize {
        self.executions.lock().map(|guard| guard.len()).unwrap_or(0)
    }

    async fn run(
        &self,
        input: &QueryExecuteInput,
        execution_id: &str,
        context: &QueryExecutionContext,
    ) -> (RunResult, bool) {
        if execution_id.is_empty() {
            return (
                RunResult::failed(error_kind::INVALID_INPUT, "execution_id is required"),
                false,
            );
        }
        let kind = match input.target.driver_kind() {
            Ok(kind) => kind,
            Err(error) => {
                return (
                    RunResult::failed(error_kind::UNSUPPORTED, error.to_string()),
                    false,
                )
            }
        };
        if input.sql.trim().is_empty() {
            return (
                RunResult::failed(error_kind::INVALID_INPUT, "sql is required"),
                false,
            );
        }
        if let Err(reason) = check_readonly_sql(&input.sql, SqlDialect::for_driver(kind)) {
            return (
                RunResult::failed_with_reason(
                    error_kind::VALIDATION,
                    format!("read-only SQL validation failed: {reason}"),
                    &reason,
                ),
                false,
            );
        }
        let target = match input.target.to_driver_target(kind) {
            Ok(target) => target,
            Err(error) => return (RunResult::failed(kind_of(&error), error.to_string()), false),
        };
        if !self.register(execution_id, context) {
            return (
                RunResult::failed(
                    error_kind::INVALID_INPUT,
                    format!("execution_id is already running: {execution_id}"),
                ),
                false,
            );
        }

        let limits = input.limits;
        let timeout = Duration::from_secs(u64::from(limits.timeout_seconds.max(1)));
        let execution = self.executor.execute(
            &target,
            &input.sql,
            limits,
            context,
            input.target.connection_id.as_deref(),
        );
        let result = match tokio::time::timeout(timeout, execution).await {
            Err(_) => {
                let _ = context.request_cancel().await;
                RunResult::failed(
                    error_kind::TIMEOUT,
                    format!(
                        "query exceeded the timeout of {} seconds",
                        limits.timeout_seconds.max(1)
                    ),
                )
            }
            Ok(Ok(view)) => RunResult::from_view(view),
            Ok(Err(error)) => RunResult::from_error(error),
        };
        (result, true)
    }

    fn register(&self, execution_id: &str, context: &QueryExecutionContext) -> bool {
        match self.executions.lock() {
            Ok(mut guard) => {
                if guard.contains_key(execution_id) {
                    false
                } else {
                    guard.insert(execution_id.to_string(), context.clone());
                    true
                }
            }
            Err(_) => false,
        }
    }

    fn release(&self, execution_id: &str) {
        if let Ok(mut guard) = self.executions.lock() {
            guard.remove(execution_id);
        }
    }

    fn context_of(&self, execution_id: &str) -> Option<QueryExecutionContext> {
        self.executions
            .lock()
            .ok()
            .and_then(|guard| guard.get(execution_id).cloned())
    }
}

pub fn kind_of(error: &DbCanonError) -> &'static str {
    match error {
        DbCanonError::Cancelled(_) => error_kind::CANCELLED,
        DbCanonError::InvalidInput(_) => error_kind::INVALID_INPUT,
        DbCanonError::Unsupported(_) => error_kind::UNSUPPORTED,
        DbCanonError::NotImplemented(_) => error_kind::INTERNAL,
        DbCanonError::Parse(_) => error_kind::PARSE,
        DbCanonError::Database(_) => error_kind::DATABASE,
        DbCanonError::Io(_) => error_kind::IO,
    }
}

struct RunResult {
    status: QueryStatus,
    result: Option<QueryResultView>,
    error: Option<QueryError>,
}

impl RunResult {
    fn failed(kind: &str, message: impl Into<String>) -> Self {
        Self {
            status: QueryStatus::Failed,
            result: None,
            error: Some(QueryError::new(kind, message)),
        }
    }

    fn failed_with_reason(
        kind: &str,
        message: impl Into<String>,
        reason: &dbcanon_sql::UnsafeQueryReason,
    ) -> Self {
        Self {
            status: QueryStatus::Failed,
            result: None,
            error: Some(QueryError::new(kind, message).with_reason(reason)),
        }
    }

    fn from_view(view: QueryResultView) -> Self {
        if view.truncation == TruncationReason::Timeout {
            Self {
                status: QueryStatus::Failed,
                result: Some(view),
                error: Some(QueryError::new(
                    error_kind::TIMEOUT,
                    "the query reached its timeout before all rows were read",
                )),
            }
        } else {
            Self {
                status: QueryStatus::Succeeded,
                result: Some(view),
                error: None,
            }
        }
    }

    fn from_error(error: DbCanonError) -> Self {
        match &error {
            DbCanonError::Cancelled(message) => Self {
                status: QueryStatus::Cancelled,
                result: None,
                error: Some(QueryError::new(error_kind::CANCELLED, message.clone())),
            },
            _ => Self::failed(kind_of(&error), error.to_string()),
        }
    }
}

fn audit_entry(
    input: &QueryExecuteInput,
    execution_id: &str,
    run: &RunResult,
    executed_at: &str,
    started: Instant,
) -> QueryAuditEntry {
    let db_type = input
        .target
        .driver_kind()
        .map(|kind| kind.as_str().to_string())
        .unwrap_or_else(|_| input.target.db_type.trim().to_string());
    let rows_returned = run
        .result
        .as_ref()
        .map(|view| u64::try_from(view.rows.len()).unwrap_or(u64::MAX))
        .unwrap_or(0);
    let truncation = run.result.as_ref().map(|view| view.truncation);
    let elapsed = run
        .result
        .as_ref()
        .map(|view| view.elapsed_ms)
        .unwrap_or_else(|| elapsed_ms(started));
    QueryAuditEntry {
        id: execution_id.to_string(),
        executed_at: executed_at.to_string(),
        execution_id: execution_id.to_string(),
        db_type,
        connection_name: input.target.connection_name.trim().to_string(),
        database: input.target.database.clone(),
        sql: input.sql.clone(),
        sql_digest: sql_digest(&input.sql),
        source: input.source,
        success: run.status == QueryStatus::Succeeded,
        error_kind: run.error.as_ref().map(|error| error.kind.clone()),
        rows_returned,
        truncation,
        elapsed_ms: elapsed,
    }
}
