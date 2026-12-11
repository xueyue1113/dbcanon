use std::sync::Arc;

use async_trait::async_trait;
use dbcanon_driver::{create_driver, DriverFactory, DriverKind, QueryExecutionContext};
use dbcanon_types::{ConnectionTarget as DriverTarget, DbCanonError, QueryLimits, QueryResultView};

#[async_trait]
pub trait QueryExecutor: Send + Sync {
    async fn execute(
        &self,
        target: &DriverTarget,
        sql: &str,
        limits: QueryLimits,
        context: &QueryExecutionContext,
        connection_id: Option<&str>,
    ) -> Result<QueryResultView, DbCanonError>;
}

pub struct DriverQueryExecutor {
    factories: Vec<Arc<dyn DriverFactory>>,
}

impl DriverQueryExecutor {
    pub fn new(factories: Vec<Arc<dyn DriverFactory>>) -> Self {
        Self { factories }
    }

    pub fn driver_kinds(&self) -> Vec<DriverKind> {
        self.factories
            .iter()
            .map(|factory| factory.kind())
            .collect()
    }
}

#[async_trait]
impl QueryExecutor for DriverQueryExecutor {
    async fn execute(
        &self,
        target: &DriverTarget,
        sql: &str,
        limits: QueryLimits,
        context: &QueryExecutionContext,
        connection_id: Option<&str>,
    ) -> Result<QueryResultView, DbCanonError> {
        let _ = connection_id;
        let driver = create_driver(target, &self.factories)?;
        driver.execute_readonly_with(sql, limits, context).await
    }
}
