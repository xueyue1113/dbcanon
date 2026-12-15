use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use dbcanon_driver::{Driver, DriverFactory};
use dbcanon_types::{ConnectionTarget, DbCanonError, ProfileRequest, ScanSnapshot, TableProfile};
use futures_util::stream::{iter as stream_iter, StreamExt};

pub async fn scan_snapshot(
    target: &ConnectionTarget,
    factories: &[Arc<dyn DriverFactory>],
    profile_columns: bool,
) -> Result<ScanSnapshot, DbCanonError> {
    scan_snapshot_with_password(target, None, factories, profile_columns).await
}

pub async fn scan_snapshot_with_password(
    target: &ConnectionTarget,
    password: Option<&str>,
    factories: &[Arc<dyn DriverFactory>],
    profile_columns: bool,
) -> Result<ScanSnapshot, DbCanonError> {
    let driver = create_driver_with_password(target, password, factories)?;
    scan_with_driver(driver.as_ref(), profile_columns).await
}

const PROFILE_CONCURRENCY: usize = 8;

pub trait ScanProgressSink: Send + Sync {
    fn progress(&self, phase: &str, current: usize, total: usize, detail: Option<&str>);
}

fn emit_progress(
    sink: Option<&dyn ScanProgressSink>,
    phase: &str,
    current: usize,
    total: usize,
    detail: Option<&str>,
) {
    if let Some(sink) = sink {
        sink.progress(phase, current, total, detail);
    }
}

pub async fn scan_with_driver(
    driver: &dyn Driver,
    profile_columns: bool,
) -> Result<ScanSnapshot, DbCanonError> {
    scan_with_driver_observed(driver, profile_columns, None).await
}

pub async fn scan_with_driver_observed(
    driver: &dyn Driver,
    profile_columns: bool,
    sink: Option<&dyn ScanProgressSink>,
) -> Result<ScanSnapshot, DbCanonError> {
    emit_progress(sink, "connect", 0, 1, None);
    driver.test().await?;
    emit_progress(sink, "catalog", 0, 1, None);
    let catalog = driver.catalog().await?;
    emit_progress(sink, "routines", 0, 1, None);
    let routines = driver.routines().await?;
    let requests: Vec<ProfileRequest> = catalog
        .tables
        .iter()
        .map(|table| ProfileRequest {
            table: table.name.clone(),
            columns: if profile_columns {
                table.columns.iter().map(|c| c.name.clone()).collect()
            } else {
                Vec::new()
            },
            low_cardinality_threshold: None,
        })
        .collect();
    let total = requests.len();
    let done = Arc::new(AtomicUsize::new(0));
    if total == 0 {
        emit_progress(sink, "profiles", 0, 0, None);
    }
    let mut indexed = stream_iter(requests.into_iter().enumerate())
        .map(|(index, request)| {
            let done = Arc::clone(&done);
            async move {
                let table_name = request.table.clone();
                let profile = match driver.profile(request).await {
                    Ok(profile) => profile,
                    Err(error) => TableProfile {
                        table: table_name.clone(),
                        columns: Vec::new(),
                        unavailable_reason: Some(format!("profile failed: {error}")),
                    },
                };
                let progress = done.fetch_add(1, Ordering::Relaxed) + 1;
                emit_progress(sink, "profiles", progress, total, Some(&table_name));
                (index, profile)
            }
        })
        .buffer_unordered(PROFILE_CONCURRENCY)
        .collect::<Vec<_>>()
        .await;
    indexed.sort_by_key(|(index, _)| *index);
    let profiles: Vec<TableProfile> = indexed.into_iter().map(|(_, profile)| profile).collect();
    Ok(ScanSnapshot {
        catalog,
        routines,
        profiles,
    })
}

pub async fn scan_metadata_snapshot(
    target: &ConnectionTarget,
    factories: &[Arc<dyn DriverFactory>],
) -> Result<ScanSnapshot, DbCanonError> {
    scan_metadata_snapshot_with_password(target, None, factories).await
}

pub async fn scan_metadata_snapshot_with_password(
    target: &ConnectionTarget,
    password: Option<&str>,
    factories: &[Arc<dyn DriverFactory>],
) -> Result<ScanSnapshot, DbCanonError> {
    let driver = create_driver_with_password(target, password, factories)?;
    scan_metadata_with_driver(driver.as_ref()).await
}

pub async fn scan_metadata_with_driver(driver: &dyn Driver) -> Result<ScanSnapshot, DbCanonError> {
    scan_metadata_with_driver_observed(driver, None).await
}

pub async fn scan_metadata_with_driver_observed(
    driver: &dyn Driver,
    sink: Option<&dyn ScanProgressSink>,
) -> Result<ScanSnapshot, DbCanonError> {
    emit_progress(sink, "connect", 0, 1, None);
    driver.test().await?;
    emit_progress(sink, "catalog", 0, 1, None);
    let catalog = driver.catalog().await?;
    emit_progress(sink, "routines", 0, 1, None);
    let routines = driver.routines().await?;
    Ok(ScanSnapshot {
        catalog,
        routines,
        profiles: Vec::new(),
    })
}

#[cfg(test)]
fn create_driver(
    target: &ConnectionTarget,
    factories: &[Arc<dyn DriverFactory>],
) -> Result<Arc<dyn Driver>, DbCanonError> {
    create_driver_with_password(target, None, factories)
}

fn create_driver_with_password(
    target: &ConnectionTarget,
    password: Option<&str>,
    factories: &[Arc<dyn DriverFactory>],
) -> Result<Arc<dyn Driver>, DbCanonError> {
    dbcanon_driver::create_driver_with_password(target, password, factories)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use dbcanon_driver::{Driver, DriverFactory, DriverInfo};
    use dbcanon_types::{
        Catalog, ConnectionStatus, ConnectionTarget, DriverKind, QueryLimits, TableMeta,
    };
    use dbcanon_types::{ConnectionConfig, DbCanonError, QueryResult, Routine, TableProfile};

    use super::*;

    struct RecordingFactory {
        created_for: Arc<std::sync::Mutex<Option<ConnectionConfig>>>,
    }

    impl DriverFactory for RecordingFactory {
        fn kind(&self) -> DriverKind {
            DriverKind::Sqlite
        }

        fn info(&self) -> DriverInfo {
            DriverInfo {
                kind: DriverKind::Sqlite,
                name: "recording".to_string(),
                description: "test recorder".to_string(),
                default_port: None,
            }
        }

        fn create(&self, target: &ConnectionTarget) -> Result<Arc<dyn Driver>, DbCanonError> {
            let mut created_for = self
                .created_for
                .lock()
                .map_err(|_| DbCanonError::InvalidInput("recorder mutex poisoned".to_string()))?;
            *created_for = Some(target.config.clone());
            Ok(Arc::new(RecordingDriver))
        }
    }

    struct RecordingDriver;

    #[async_trait::async_trait]
    impl Driver for RecordingDriver {
        fn kind(&self) -> DriverKind {
            DriverKind::Sqlite
        }

        fn try_from_config(_target: &ConnectionTarget) -> Result<Self, DbCanonError> {
            Ok(Self)
        }

        fn info(&self) -> DriverInfo {
            DriverInfo {
                kind: DriverKind::Sqlite,
                name: "recording".to_string(),
                description: "test recorder".to_string(),
                default_port: None,
            }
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

    struct ProfilingRecorder {
        profile_calls: Arc<AtomicUsize>,
    }

    impl DriverFactory for ProfilingRecorder {
        fn kind(&self) -> DriverKind {
            DriverKind::Sqlite
        }

        fn info(&self) -> DriverInfo {
            DriverInfo {
                kind: DriverKind::Sqlite,
                name: "profiling-recorder".to_string(),
                description: "profile call counter".to_string(),
                default_port: None,
            }
        }

        fn create(&self, _target: &ConnectionTarget) -> Result<Arc<dyn Driver>, DbCanonError> {
            Ok(Arc::new(ProfilingRecorderDriver {
                profile_calls: Arc::clone(&self.profile_calls),
            }))
        }
    }

    struct ProfilingRecorderDriver {
        profile_calls: Arc<AtomicUsize>,
    }

    #[async_trait::async_trait]
    impl Driver for ProfilingRecorderDriver {
        fn kind(&self) -> DriverKind {
            DriverKind::Sqlite
        }

        fn try_from_config(_target: &ConnectionTarget) -> Result<Self, DbCanonError> {
            Ok(Self {
                profile_calls: Arc::new(AtomicUsize::new(0)),
            })
        }

        fn info(&self) -> DriverInfo {
            DriverInfo {
                kind: DriverKind::Sqlite,
                name: "profiling-recorder".to_string(),
                description: "profile call counter".to_string(),
                default_port: None,
            }
        }

        async fn test(&self) -> Result<ConnectionStatus, DbCanonError> {
            Ok(ConnectionStatus {
                ok: true,
                message: "ok".to_string(),
            })
        }

        async fn catalog(&self) -> Result<Catalog, DbCanonError> {
            Ok(Catalog {
                foreign_keys: Default::default(),
                tables: vec![TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: Vec::new(),
                }],
            })
        }

        async fn routines(&self) -> Result<Vec<Routine>, DbCanonError> {
            Ok(Vec::new())
        }

        async fn profile(&self, _request: ProfileRequest) -> Result<TableProfile, DbCanonError> {
            self.profile_calls.fetch_add(1, Ordering::Relaxed);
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

    fn target_for(database: &str) -> ConnectionTarget {
        ConnectionTarget {
            config: ConnectionConfig {
                name: "test".to_string(),
                db_type: DriverKind::Sqlite,
                database: Some(database.to_string()),
                host: None,
                port: None,
                username: None,
            },
        }
    }

    #[test]
    fn no_registration_means_no_scan_driver() {
        let error = create_driver(&target_for("demo.db"), &[])
            .err()
            .expect("no registered factory must not create a driver");
        assert!(matches!(error, DbCanonError::Unsupported(_)));
    }

    #[test]
    fn dispatch_follows_db_type_and_ignores_the_target_shape() {
        let created_for = Arc::new(std::sync::Mutex::new(None));
        let factories: Vec<Arc<dyn DriverFactory>> = vec![Arc::new(RecordingFactory {
            created_for: Arc::clone(&created_for),
        })];
        let mut config = target_for("fe.internal").config;
        config.db_type = DriverKind::Doris;
        config.host = Some("fe.internal".to_string());
        config.port = Some(9030);
        config.username = Some("reader".to_string());
        let error = create_driver(&ConnectionTarget { config }, &factories)
            .err()
            .expect("a doris target must not reach the sqlite factory");
        assert!(error.to_string().contains("db_type=doris"), "{error}");
        assert!(created_for.lock().unwrap().is_none());
    }

    #[test]
    fn dispatch_ignores_a_connection_name_that_hints_another_database() {
        let created_for = Arc::new(std::sync::Mutex::new(None));
        let factories: Vec<Arc<dyn DriverFactory>> = vec![Arc::new(RecordingFactory {
            created_for: Arc::clone(&created_for),
        })];
        let mut config = target_for("mysql-mirror.db").config;
        config.name = "mysql-mirror".to_string();
        assert!(create_driver(&ConnectionTarget { config }, &factories).is_ok());
    }

    #[tokio::test]
    async fn factory_receives_requested_target() {
        let created_for = Arc::new(std::sync::Mutex::new(None));
        let factories: Vec<Arc<dyn DriverFactory>> = vec![Arc::new(RecordingFactory {
            created_for: Arc::clone(&created_for),
        })];
        let target = target_for("my-database.db");
        scan_snapshot(&target, &factories, false).await.unwrap();
        assert_eq!(
            created_for.lock().unwrap().clone(),
            Some(target.config.clone())
        );
    }

    #[tokio::test]
    async fn scan_uses_real_sqlite_factory_on_temporary_database() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let schema = std::fs::read_to_string(root.join("fixtures/messy-demo/schema.sql")).unwrap();
        let seed = std::fs::read_to_string(root.join("fixtures/messy-demo/seed.sql")).unwrap();
        let (database, _guard) =
            dbcanon_driver_sqlite::build_test_database("core-scan", &schema, &seed);

        let target = ConnectionTarget {
            config: ConnectionConfig {
                name: "messy-demo".to_string(),
                db_type: DriverKind::Sqlite,
                database: Some(database.to_string_lossy().into_owned()),
                host: None,
                port: None,
                username: None,
            },
        };
        let factories: Vec<Arc<dyn DriverFactory>> =
            vec![Arc::new(dbcanon_driver_sqlite::SqliteDriverFactory)];
        let snapshot = scan_snapshot(&target, &factories, true).await.unwrap();
        let names: Vec<&str> = snapshot
            .catalog
            .tables
            .iter()
            .map(|table| table.name.as_str())
            .collect();
        assert!(names.contains(&"customers"), "{names:?}");
        assert!(names.contains(&"orders"), "{names:?}");
        assert!(names.contains(&"v_monthly_sales"), "{names:?}");
        assert!(names.contains(&"v_refund_sales"), "{names:?}");
        assert_eq!(snapshot.routines.len(), 2);
        assert_eq!(snapshot.profiles.len(), snapshot.catalog.tables.len());
    }

    #[tokio::test]
    async fn metadata_scan_skips_every_profile_call() {
        let counter = Arc::new(AtomicUsize::new(0));
        let factories: Vec<Arc<dyn DriverFactory>> = vec![Arc::new(ProfilingRecorder {
            profile_calls: Arc::clone(&counter),
        })];
        let target = target_for("whatever.db");
        let snapshot = scan_metadata_snapshot(&target, &factories).await.unwrap();
        assert_eq!(counter.load(Ordering::Relaxed), 0);
        assert!(snapshot.profiles.is_empty());
        assert_eq!(snapshot.catalog.tables.len(), 1);
    }

    #[tokio::test]
    async fn profiling_scan_calls_profile_once_per_table_when_requested() {
        let counter = Arc::new(AtomicUsize::new(0));
        let factories: Vec<Arc<dyn DriverFactory>> = vec![Arc::new(ProfilingRecorder {
            profile_calls: Arc::clone(&counter),
        })];
        let target = target_for("whatever.db");
        let snapshot = scan_snapshot(&target, &factories, false).await.unwrap();
        assert_eq!(counter.load(Ordering::Relaxed), 1);
        assert_eq!(snapshot.profiles.len(), 1);
    }

    struct DelayedDriver {
        table_count: usize,
    }

    #[async_trait::async_trait]
    impl Driver for DelayedDriver {
        fn kind(&self) -> DriverKind {
            DriverKind::Sqlite
        }
        fn try_from_config(_target: &ConnectionTarget) -> Result<Self, DbCanonError> {
            Ok(Self { table_count: 16 })
        }
        fn info(&self) -> DriverInfo {
            DriverInfo {
                kind: DriverKind::Sqlite,
                name: "delayed".into(),
                description: "delayed profile".into(),
                default_port: None,
            }
        }
        async fn test(&self) -> Result<ConnectionStatus, DbCanonError> {
            Ok(ConnectionStatus {
                ok: true,
                message: "ok".into(),
            })
        }
        async fn catalog(&self) -> Result<Catalog, DbCanonError> {
            Ok(Catalog {
                foreign_keys: Default::default(),
                tables: (0..self.table_count)
                    .map(|i| TableMeta {
                        name: format!("table_{i:02}"),
                        kind: "table".into(),
                        comment: None,
                        columns: Vec::new(),
                    })
                    .collect(),
            })
        }
        async fn routines(&self) -> Result<Vec<Routine>, DbCanonError> {
            Ok(Vec::new())
        }
        async fn profile(&self, request: ProfileRequest) -> Result<TableProfile, DbCanonError> {
            tokio::time::sleep(std::time::Duration::from_millis(60)).await;
            Ok(TableProfile {
                table: request.table,
                columns: Vec::new(),
                unavailable_reason: None,
            })
        }
        async fn execute_readonly(
            &self,
            _sql: &str,
            _limits: QueryLimits,
        ) -> Result<QueryResult, DbCanonError> {
            Ok(QueryResult::default())
        }
    }

    #[tokio::test]
    async fn profile_runs_concurrently_and_keeps_catalog_order() {
        let driver = DelayedDriver { table_count: 16 };
        let start = std::time::Instant::now();
        let snapshot = scan_with_driver(&driver, false).await.unwrap();
        let elapsed = start.elapsed();
        assert_eq!(snapshot.profiles.len(), 16);
        for (i, profile) in snapshot.profiles.iter().enumerate() {
            assert_eq!(profile.table, format!("table_{i:02}"));
        }
        assert!(
            elapsed < std::time::Duration::from_millis(600),
            "profiles should run concurrently (8-way), took {elapsed:?}; serial would be ~960ms"
        );
    }
}
