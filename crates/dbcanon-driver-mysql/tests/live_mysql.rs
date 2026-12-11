use std::sync::Arc;
use std::time::Duration;

use dbcanon_driver::{Driver, DriverFactory, QueryExecutionContext};
use dbcanon_driver_mysql::{MysqlDriverFactory, PASSWORD_ENV};
use dbcanon_types::{
    ConnectionConfig, ConnectionTarget, DbCanonError, DriverKind, ProfileRequest, QueryLimits,
    TruncationReason,
};

fn required_env(name: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| panic!("{name} must be set for live MySQL tests"))
}

fn live_target() -> ConnectionTarget {
    ConnectionTarget {
        config: ConnectionConfig {
            name: "live-mysql".to_string(),
            db_type: DriverKind::Mysql,
            database: Some(required_env("DBCANON_MYSQL_DATABASE")),
            host: Some(required_env("DBCANON_MYSQL_HOST")),
            port: Some(
                std::env::var("DBCANON_MYSQL_PORT")
                    .ok()
                    .filter(|value| !value.trim().is_empty())
                    .map(|value| value.parse().expect("DBCANON_MYSQL_PORT must be a port"))
                    .unwrap_or(3306),
            ),
            username: Some(required_env("DBCANON_MYSQL_USERNAME")),
        },
    }
}

fn live_driver() -> Arc<dyn Driver> {
    assert!(
        std::env::var(PASSWORD_ENV).is_ok(),
        "{PASSWORD_ENV} must be set for live MySQL tests"
    );
    MysqlDriverFactory
        .create(&live_target())
        .expect("live mysql driver should be created")
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime")
}

#[test]
#[ignore]
fn live_test_reports_server_version() {
    let runtime = runtime();
    let status = runtime.block_on(live_driver().test()).expect("test()");
    assert!(status.ok);
    assert!(!status.message.is_empty());
}

#[test]
#[ignore]
fn live_catalog_and_routines_are_readable() {
    let runtime = runtime();
    let driver = live_driver();
    let catalog = runtime.block_on(driver.catalog()).expect("catalog()");
    for pair in catalog.tables.windows(2) {
        assert!(pair[0].name <= pair[1].name);
    }
    let routines = runtime.block_on(driver.routines()).expect("routines()");
    for routine in &routines {
        assert!(routine.sql.is_some() || routine.unavailable_reason.is_some());
    }
}

#[test]
#[ignore]
fn live_profile_uses_aggregate_queries() {
    let runtime = runtime();
    let driver = live_driver();
    let catalog = runtime.block_on(driver.catalog()).expect("catalog()");
    let Some(table) = catalog.tables.first() else {
        return;
    };
    let profile = runtime
        .block_on(driver.profile(ProfileRequest {
            table: table.name.clone(),
            columns: Vec::new(),
            low_cardinality_threshold: None,
        }))
        .expect("profile()");
    for column in &profile.columns {
        assert!(column.masked_common_values.is_empty());
    }
}

#[test]
#[ignore]
fn live_query_respects_limits_and_read_only() {
    let runtime = runtime();
    let driver = live_driver();
    let result = runtime
        .block_on(driver.execute_readonly(
            "SELECT 1 AS one, 'two' AS two",
            QueryLimits {
                max_rows: 1,
                timeout_seconds: 10,
                max_result_bytes: 1024,
            },
        ))
        .expect("execute_readonly()");
    assert_eq!(result.columns.len(), 2);
    assert_eq!(result.rows.len(), 1);
    let rejected = runtime.block_on(driver.execute_readonly(
        "DELETE FROM information_schema.tables",
        QueryLimits::default(),
    ));
    assert!(matches!(rejected, Err(DbCanonError::InvalidInput(_))));
}

#[test]
#[ignore]
fn live_cancel_kills_running_query() {
    let runtime = runtime();
    let driver = live_driver();
    let context = QueryExecutionContext::new();
    let started = std::time::Instant::now();
    let running = runtime.spawn({
        let context = context.clone();
        async move {
            driver
                .execute_readonly_with(
                    "SELECT COUNT(*) FROM information_schema.columns AS c1, information_schema.columns AS c2, information_schema.columns AS c3",
                    QueryLimits {
                        max_rows: 100,
                        timeout_seconds: 120,
                        max_result_bytes: 1024 * 1024,
                    },
                    &context,
                )
                .await
        }
    });
    while !context.has_database_cancel() && started.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(context.has_database_cancel());
    let terminal = runtime.block_on(context.request_cancel());
    assert!(terminal.is_some());
    let outcome = runtime.block_on(running).expect("task must not panic");
    assert!(matches!(outcome, Err(DbCanonError::Cancelled(_))));
}

#[test]
#[ignore]
fn live_query_timeout_reports_timeout_reason() {
    let runtime = runtime();
    let driver = live_driver();
    let view = runtime
        .block_on(driver.execute_readonly_with(
            "SELECT COUNT(*) FROM information_schema.columns AS c1, information_schema.columns AS c2, information_schema.columns AS c3",
            QueryLimits {
                max_rows: 10,
                timeout_seconds: 1,
                max_result_bytes: 1024 * 1024,
            },
            &QueryExecutionContext::new(),
        ))
        .expect("timeout returns partial result with TruncationReason::Timeout");
    assert_eq!(view.truncation, TruncationReason::Timeout);
}
