mod context;

use std::sync::Arc;

use async_trait::async_trait;
use dbcanon_types::{
    Catalog, ConnectionStatus, ConnectionTarget, DbCanonError, ProfileRequest, QueryLimits,
    QueryResult, QueryResultView, Routine, TableProfile,
};

pub use context::{DatabaseCancelFuture, DatabaseCancelHook, QueryExecutionContext};
pub use dbcanon_types::{DriverInfo, DriverKind};
#[async_trait]
pub trait Driver: Send + Sync {
    fn kind(&self) -> DriverKind;

    fn try_from_config(config: &ConnectionTarget) -> Result<Self, DbCanonError>
    where
        Self: Sized;

    fn info(&self) -> DriverInfo;
    async fn test(&self) -> Result<ConnectionStatus, DbCanonError>;
    async fn catalog(&self) -> Result<Catalog, DbCanonError>;
    async fn routines(&self) -> Result<Vec<Routine>, DbCanonError>;
    async fn profile(&self, request: ProfileRequest) -> Result<TableProfile, DbCanonError>;
    async fn execute_readonly(
        &self,
        sql: &str,
        limits: QueryLimits,
    ) -> Result<QueryResult, DbCanonError>;

    async fn execute_readonly_with(
        &self,
        sql: &str,
        limits: QueryLimits,
        context: &QueryExecutionContext,
    ) -> Result<QueryResultView, DbCanonError> {
        let _ = context;
        let legacy = self.execute_readonly(sql, limits).await?;
        Ok(QueryResultView::from_legacy(legacy))
    }
}

pub trait DriverFactory: Send + Sync {
    fn kind(&self) -> DriverKind;

    fn info(&self) -> DriverInfo;

    fn create(&self, target: &ConnectionTarget) -> Result<Arc<dyn Driver>, DbCanonError>;

    fn create_with_password(
        &self,
        target: &ConnectionTarget,
        password: Option<&str>,
    ) -> Result<Arc<dyn Driver>, DbCanonError> {
        let _ = password;
        self.create(target)
    }
}

pub fn factory_for_kind<'a>(
    factories: &'a [Arc<dyn DriverFactory>],
    kind: DriverKind,
) -> Result<&'a Arc<dyn DriverFactory>, DbCanonError> {
    let mut candidates = factories
        .iter()
        .filter(|factory| factory.kind() == kind)
        .collect::<Vec<_>>();
    match candidates.len() {
        0 => Err(DbCanonError::Unsupported(format!(
            "no registered driver for db_type={}: registered {}",
            kind.as_str(),
            registered_kinds(factories)
        ))),
        1 => Ok(candidates.remove(0)),
        _ => Err(DbCanonError::InvalidInput(format!(
            "duplicate driver registration for db_type={}: {}",
            kind.as_str(),
            registered_kinds(factories)
        ))),
    }
}

pub fn ensure_target_kind(target: &ConnectionTarget, kind: DriverKind) -> Result<(), DbCanonError> {
    if target.config.db_type == kind {
        return Ok(());
    }
    Err(DbCanonError::Unsupported(format!(
        "the {} driver cannot create a driver for db_type={}",
        kind.as_str(),
        target.config.db_type.as_str()
    )))
}

pub fn factory_for_target<'a>(
    target: &ConnectionTarget,
    factories: &'a [Arc<dyn DriverFactory>],
) -> Result<&'a Arc<dyn DriverFactory>, DbCanonError> {
    factory_for_kind(factories, target.config.db_type)
}

pub fn create_driver(
    target: &ConnectionTarget,
    factories: &[Arc<dyn DriverFactory>],
) -> Result<Arc<dyn Driver>, DbCanonError> {
    factory_for_target(target, factories)?.create(target)
}

pub fn create_driver_with_password(
    target: &ConnectionTarget,
    password: Option<&str>,
    factories: &[Arc<dyn DriverFactory>],
) -> Result<Arc<dyn Driver>, DbCanonError> {
    factory_for_target(target, factories)?.create_with_password(target, password)
}

fn registered_kinds(factories: &[Arc<dyn DriverFactory>]) -> String {
    if factories.is_empty() {
        return "none".to_string();
    }
    factories
        .iter()
        .map(|factory| factory.kind().as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use dbcanon_types::ConnectionConfig;
    use dbcanon_types::{CellValue, QueryColumn, TruncationReason};

    use super::*;

    struct StubDriver(DriverKind);

    #[async_trait]
    impl Driver for StubDriver {
        fn kind(&self) -> DriverKind {
            self.0
        }

        fn try_from_config(config: &ConnectionTarget) -> Result<Self, DbCanonError> {
            Ok(Self(config.config.db_type))
        }

        fn info(&self) -> DriverInfo {
            info_for(self.0)
        }

        async fn test(&self) -> Result<ConnectionStatus, DbCanonError> {
            Ok(ConnectionStatus {
                ok: true,
                message: "ok".to_string(),
            })
        }

        async fn catalog(&self) -> Result<Catalog, DbCanonError> {
            Ok(Catalog::default())
        }

        async fn routines(&self) -> Result<Vec<Routine>, DbCanonError> {
            Ok(Vec::new())
        }

        async fn profile(&self, _request: ProfileRequest) -> Result<TableProfile, DbCanonError> {
            Ok(TableProfile::default())
        }

        async fn execute_readonly(
            &self,
            _sql: &str,
            _limits: QueryLimits,
        ) -> Result<QueryResult, DbCanonError> {
            Ok(QueryResult::default())
        }
    }

    struct StubFactory {
        kind: DriverKind,
        created: Arc<Mutex<Vec<DriverKind>>>,
    }

    impl DriverFactory for StubFactory {
        fn kind(&self) -> DriverKind {
            self.kind
        }

        fn info(&self) -> DriverInfo {
            info_for(self.kind)
        }

        fn create(&self, target: &ConnectionTarget) -> Result<Arc<dyn Driver>, DbCanonError> {
            let mut created = self
                .created
                .lock()
                .map_err(|_| DbCanonError::InvalidInput("stub mutex poisoned".to_string()))?;
            created.push(target.config.db_type);
            Ok(Arc::new(StubDriver(self.kind)))
        }
    }

    fn info_for(kind: DriverKind) -> DriverInfo {
        DriverInfo {
            kind,
            name: kind.as_str().to_string(),
            description: "stub read-only driver".to_string(),
            default_port: kind.default_port(),
        }
    }

    fn config(
        db_type: DriverKind,
        database: &str,
        host: Option<&str>,
        port: Option<u16>,
    ) -> ConnectionConfig {
        ConnectionConfig {
            name: "target".to_string(),
            db_type,
            database: Some(database.to_string()),
            host: host.map(str::to_string),
            port,
            username: host.map(|_| "reader".to_string()),
        }
    }

    fn target(config: ConnectionConfig) -> ConnectionTarget {
        ConnectionTarget { config }
    }

    fn factories(created: &Arc<Mutex<Vec<DriverKind>>>) -> Vec<Arc<dyn DriverFactory>> {
        vec![
            Arc::new(StubFactory {
                kind: DriverKind::Sqlite,
                created: Arc::clone(created),
            }),
            Arc::new(StubFactory {
                kind: DriverKind::Doris,
                created: Arc::clone(created),
            }),
        ]
    }

    #[test]
    fn dispatch_follows_db_type_in_any_registration_order() {
        let forward = factories(&Arc::new(Mutex::new(Vec::new())));
        let mut reversed = forward.clone();
        reversed.reverse();
        let doris = target(config(
            DriverKind::Doris,
            "sales",
            Some("fe.internal"),
            Some(9030),
        ));
        let sqlite = target(config(DriverKind::Sqlite, "demo.db", None, None));
        assert_eq!(
            factory_for_target(&doris, &forward).unwrap().kind(),
            DriverKind::Doris
        );
        assert_eq!(
            factory_for_target(&doris, &reversed).unwrap().kind(),
            DriverKind::Doris
        );
        assert_eq!(
            factory_for_target(&sqlite, &forward).unwrap().kind(),
            DriverKind::Sqlite
        );
        assert_eq!(
            factory_for_target(&sqlite, &reversed).unwrap().kind(),
            DriverKind::Sqlite
        );
    }

    #[test]
    fn doris_target_on_the_mysql_port_is_still_doris() {
        let factories = factories(&Arc::new(Mutex::new(Vec::new())));
        let doris = target(config(
            DriverKind::Doris,
            "sales",
            Some("fe.internal"),
            Some(3306),
        ));
        assert_eq!(
            factory_for_target(&doris, &factories).unwrap().kind(),
            DriverKind::Doris
        );
    }

    #[test]
    fn port_and_connection_name_never_change_the_dispatch() {
        let factories = factories(&Arc::new(Mutex::new(Vec::new())));
        let mut doris = config(DriverKind::Doris, "sales", Some("fe.internal"), Some(3306));
        doris.name = "mysql-mirror".to_string();
        let mut sqlite = config(DriverKind::Sqlite, "demo.db", Some("localhost"), Some(9030));
        sqlite.name = "doris-mirror".to_string();
        assert_eq!(
            factory_for_target(&target(doris), &factories)
                .unwrap()
                .kind(),
            DriverKind::Doris
        );
        assert_eq!(
            factory_for_target(&target(sqlite), &factories)
                .unwrap()
                .kind(),
            DriverKind::Sqlite
        );
    }

    #[test]
    fn an_unregistered_db_type_is_reported_with_the_registered_list() {
        let factories = factories(&Arc::new(Mutex::new(Vec::new())));
        let error = factory_for_target(
            &target(config(DriverKind::Mysql, "sales", Some("db"), Some(3306))),
            &factories,
        )
        .err()
        .expect("mysql must not be dispatched");
        let message = error.to_string();
        assert!(message.contains("db_type=mysql"), "{message}");
        assert!(message.contains("sqlite"), "{message}");
        assert!(message.contains("doris"), "{message}");
    }

    #[test]
    fn an_empty_registry_never_creates_a_driver() {
        let error = create_driver(
            &target(config(DriverKind::Sqlite, "demo.db", None, None)),
            &[],
        )
        .err()
        .expect("no factory must not create a driver");
        assert!(error.to_string().contains("registered none"), "{error}");
    }

    #[test]
    fn duplicate_registrations_are_rejected_instead_of_picking_one() {
        let created = Arc::new(Mutex::new(Vec::new()));
        let mut duplicated = factories(&created);
        duplicated.push(Arc::new(StubFactory {
            kind: DriverKind::Doris,
            created: Arc::clone(&created),
        }));
        let error = factory_for_target(
            &target(config(DriverKind::Doris, "sales", Some("fe"), Some(9030))),
            &duplicated,
        )
        .err()
        .expect("duplicate registration must be rejected");
        assert!(
            error.to_string().contains("duplicate driver registration"),
            "{error}"
        );
        assert!(created.lock().unwrap().is_empty());
    }

    #[test]
    fn create_hands_the_original_target_to_the_matching_factory() {
        let created = Arc::new(Mutex::new(Vec::new()));
        let factories = factories(&created);
        let driver = create_driver(
            &target(config(DriverKind::Doris, "sales", Some("fe"), Some(9030))),
            &factories,
        )
        .unwrap();
        assert_eq!(driver.kind(), DriverKind::Doris);
        assert_eq!(*created.lock().unwrap(), vec![DriverKind::Doris]);
        let driver = create_driver(
            &target(config(DriverKind::Sqlite, "demo.db", None, None)),
            &factories,
        )
        .unwrap();
        assert_eq!(driver.kind(), DriverKind::Sqlite);
        assert_eq!(
            *created.lock().unwrap(),
            vec![DriverKind::Doris, DriverKind::Sqlite]
        );
    }

    struct RowDriver;

    #[async_trait]
    impl Driver for RowDriver {
        fn kind(&self) -> DriverKind {
            DriverKind::Sqlite
        }

        fn try_from_config(_config: &ConnectionTarget) -> Result<Self, DbCanonError> {
            Ok(Self)
        }

        fn info(&self) -> DriverInfo {
            info_for(DriverKind::Sqlite)
        }

        async fn test(&self) -> Result<ConnectionStatus, DbCanonError> {
            Ok(ConnectionStatus {
                ok: true,
                message: "ok".to_string(),
            })
        }

        async fn catalog(&self) -> Result<Catalog, DbCanonError> {
            Ok(Catalog::default())
        }

        async fn routines(&self) -> Result<Vec<Routine>, DbCanonError> {
            Ok(Vec::new())
        }

        async fn profile(&self, _request: ProfileRequest) -> Result<TableProfile, DbCanonError> {
            Ok(TableProfile::default())
        }

        async fn execute_readonly(
            &self,
            _sql: &str,
            _limits: QueryLimits,
        ) -> Result<QueryResult, DbCanonError> {
            Ok(QueryResult {
                columns: vec!["id".to_string()],
                rows: vec![vec!["1".to_string()]],
                truncated: true,
            })
        }
    }

    #[tokio::test]
    async fn legacy_drivers_keep_working_through_the_execution_context_bridge() {
        let view = RowDriver
            .execute_readonly_with(
                "SELECT 1",
                QueryLimits::default(),
                &QueryExecutionContext::new(),
            )
            .await
            .unwrap();
        assert_eq!(view.columns, vec![QueryColumn::new("id", "UNKNOWN")]);
        assert_eq!(view.rows, vec![vec![CellValue::text("1")]]);
        assert_eq!(view.truncation, TruncationReason::MaxRows);
        assert!(view.has_more);
    }
}
