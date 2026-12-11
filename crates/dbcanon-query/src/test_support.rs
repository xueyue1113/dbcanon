use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use dbcanon_driver::{DatabaseCancelFuture, DatabaseCancelHook, QueryExecutionContext};
use dbcanon_types::{ConnectionTarget as DriverTarget, DbCanonError, QueryLimits, QueryResultView};

use crate::dto::ConnectionTarget;
use crate::executor::QueryExecutor;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutorCall {
    pub sql: String,
    pub limits: QueryLimits,
    pub connection_name: String,
    pub database: Option<String>,
}

#[derive(Debug, Clone)]
pub enum MockPlan {
    Succeed(QueryResultView),
    FailDatabase(String),
    FailInput(String),
    CancelWhenAsked,
    Sleep(Duration, QueryResultView),
    Hang,
}

pub struct MockQueryExecutor {
    calls: Mutex<Vec<ExecutorCall>>,
    plan: Mutex<MockPlan>,
    database_terminal: Option<bool>,
}

impl Default for MockQueryExecutor {
    fn default() -> Self {
        Self::new()
    }
}

impl MockQueryExecutor {
    pub fn new() -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            plan: Mutex::new(MockPlan::Succeed(QueryResultView::default())),
            database_terminal: None,
        }
    }

    pub fn with_plan(plan: MockPlan) -> Self {
        Self {
            plan: Mutex::new(plan),
            ..Self::new()
        }
    }

    pub fn with_database_cancel(mut self, answer: Option<bool>) -> Self {
        self.database_terminal = answer;
        self
    }

    pub fn calls(&self) -> Vec<ExecutorCall> {
        self.calls
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    pub fn call_count(&self) -> usize {
        self.calls.lock().map(|guard| guard.len()).unwrap_or(0)
    }
}

#[async_trait]
impl QueryExecutor for MockQueryExecutor {
    async fn execute(
        &self,
        target: &DriverTarget,
        sql: &str,
        limits: QueryLimits,
        context: &QueryExecutionContext,
        connection_id: Option<&str>,
    ) -> Result<QueryResultView, DbCanonError> {
        let _ = connection_id;
        if let Ok(mut guard) = self.calls.lock() {
            guard.push(ExecutorCall {
                sql: sql.to_string(),
                limits,
                connection_name: target.config.name.clone(),
                database: target.config.database.clone(),
            });
        }
        if let Some(answer) = self.database_terminal {
            let hook: DatabaseCancelHook = Arc::new(move || {
                let future: DatabaseCancelFuture = Box::pin(async move { Some(answer) });
                future
            });
            context.register_database_cancel(hook);
        }
        let plan = match self.plan.lock() {
            Ok(guard) => guard.clone(),
            Err(_) => MockPlan::FailDatabase("mock plan is poisoned".to_string()),
        };
        match plan {
            MockPlan::Succeed(view) => Ok(view),
            MockPlan::FailDatabase(message) => Err(DbCanonError::Database(message)),
            MockPlan::FailInput(message) => Err(DbCanonError::InvalidInput(message)),
            MockPlan::CancelWhenAsked => {
                context.cancelled().await;
                Err(DbCanonError::Cancelled("mock query cancelled".to_string()))
            }
            MockPlan::Sleep(duration, view) => {
                tokio::time::sleep(duration).await;
                Ok(view)
            }
            MockPlan::Hang => loop {
                std::future::pending::<()>().await;
            },
        }
    }
}

pub fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "dbcanon-query-{label}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&path).unwrap();
    path
}

pub fn sqlite_target(path: &str) -> ConnectionTarget {
    ConnectionTarget {
        db_type: "sqlite".to_string(),
        connection_name: path.to_string(),
        connection_id: None,
        database: None,
        sqlite_path: Some(path.to_string()),
        host: None,
        port: None,
        username: None,
    }
}

pub fn doris_target() -> ConnectionTarget {
    ConnectionTarget {
        db_type: "doris".to_string(),
        connection_name: "warehouse".to_string(),
        connection_id: None,
        database: Some("sales".to_string()),
        sqlite_path: None,
        host: Some("fe.internal".to_string()),
        port: Some(9030),
        username: Some("reader".to_string()),
    }
}
