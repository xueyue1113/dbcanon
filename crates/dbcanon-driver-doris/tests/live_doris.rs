use std::sync::Arc;
use std::time::Duration;

use dbcanon_driver::{Driver, DriverFactory, QueryExecutionContext};
use dbcanon_driver_doris::{DorisDriverFactory, PASSWORD_ENV};
use dbcanon_types::{
    ConnectionConfig, ConnectionTarget, DbCanonError, DriverKind, ProfileRequest, QueryLimits,
    TruncationReason,
};

fn env_with_fallback(primary: &str, legacy: &str) -> String {
    std::env::var(primary)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            std::env::var(legacy)
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
        .unwrap_or_else(|| panic!("{primary} (or {legacy}) must be set for live Doris tests"))
}

fn live_target() -> ConnectionTarget {
    ConnectionTarget {
        config: ConnectionConfig {
            name: "live-doris".to_string(),
            db_type: DriverKind::Doris,
            database: Some(env_with_fallback(
                "DBCANON_DORIS_DATABASE",
                "GOV_DORIS_DATABASE",
            )),
            host: Some(env_with_fallback("DBCANON_DORIS_HOST", "GOV_DORIS_HOST")),
            port: Some(
                env_with_fallback("DBCANON_DORIS_PORT", "GOV_DORIS_PORT")
                    .parse()
                    .expect("DBCANON_DORIS_PORT must be a port number"),
            ),
            username: Some(env_with_fallback(
                "DBCANON_DORIS_USERNAME",
                "GOV_DORIS_USERNAME",
            )),
        },
    }
}

fn live_driver() -> Arc<dyn Driver> {
    assert!(
        std::env::var(PASSWORD_ENV).is_ok() || std::env::var("GOV_DORIS_PASSWORD").is_ok(),
        "{PASSWORD_ENV} must be set for live Doris tests"
    );
    DorisDriverFactory
        .create(&live_target())
        .expect("live doris driver should be created")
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
    println!("{}", status.message);
    assert!(status.ok);
    assert!(!status.message.is_empty());
}

#[test]
#[ignore]
fn live_catalog_and_routines_are_readable() {
    let runtime = runtime();
    let driver = live_driver();
    let catalog = runtime.block_on(driver.catalog()).expect("catalog()");
    println!("tables: {}", catalog.tables.len());
    println!(
        "foreign_keys: {} reason={:?}",
        catalog.foreign_keys.constraints.len(),
        catalog.foreign_keys.unavailable_reason
    );
    for key in catalog.foreign_keys.constraints.iter().take(20) {
        println!(
            "  {:?} {}.{:?} -> {}.{:?}",
            key.name, key.from_table, key.from_columns, key.to_table, key.to_columns
        );
    }
    for table in &catalog.tables {
        println!(
            "  {} [{}] columns={} comment={:?}",
            table.name,
            table.kind,
            table.columns.len(),
            table.comment
        );
        for column in &table.columns {
            println!(
                "    {} {} nullable={} comment={:?}",
                column.name, column.data_type, column.nullable, column.comment
            );
        }
    }
    for pair in catalog.tables.windows(2) {
        assert!(
            pair[0].name <= pair[1].name,
            "catalog must be returned in a stable name order"
        );
    }

    let routines = runtime.block_on(driver.routines()).expect("routines()");
    println!("routines: {}", routines.len());
    for routine in &routines {
        println!(
            "  {} [{}] sql={} reason={:?}",
            routine.name,
            routine.kind,
            routine.sql.is_some(),
            routine.unavailable_reason
        );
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
        println!("no table to profile in the live database");
        return;
    };
    let profile = runtime
        .block_on(driver.profile(ProfileRequest {
            table: table.name.clone(),
            columns: Vec::new(),
            low_cardinality_threshold: None,
        }))
        .expect("profile()");
    println!(
        "profile {}: columns={} reason={:?}",
        profile.table,
        profile.columns.len(),
        profile.unavailable_reason
    );
    for column in &profile.columns {
        println!(
            "  {} null_ratio={:?} distinct={:?} min={:?} max={:?} enum_values={:?}",
            column.column,
            column.null_ratio,
            column.distinct_count,
            column.min_value,
            column.max_value,
            column.enum_values
        );
        assert_eq!(column.masked_common_values.len(), 0);
    }
    assert!(!profile.columns.is_empty() || profile.unavailable_reason.is_some());
}

#[test]
#[ignore]
fn live_query_respects_limits() {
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
    println!("columns={:?} rows={:?}", result.columns, result.rows);
    assert_eq!(result.columns.len(), 2);
    assert_eq!(result.rows.len(), 1);
    assert!(!result.truncated);

    let rejected = runtime.block_on(driver.execute_readonly(
        "DELETE FROM information_schema.tables",
        QueryLimits::default(),
    ));
    assert!(matches!(rejected, Err(DbCanonError::InvalidInput(_))));
}

#[test]
#[ignore]
fn live_cancel_kills_the_running_query_on_the_database() {
    let runtime = runtime();
    let driver = live_driver();
    let context = QueryExecutionContext::new();
    let started = std::time::Instant::now();
    let running = runtime.spawn({
        let context = context.clone();
        let statement = "SELECT COUNT(*) FROM information_schema.columns AS c1, information_schema.columns AS c2, information_schema.columns AS c3".to_string();
        async move {
            driver
                .execute_readonly_with(
                    &statement,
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
    assert!(
        context.has_database_cancel(),
        "the Doris driver must register a CONNECTION_ID based KILL QUERY hook"
    );
    let terminal = runtime.block_on(context.request_cancel());
    assert!(
        terminal.is_some(),
        "Doris must answer whether KILL QUERY reached the database, not fall back to null"
    );
    let outcome = runtime.block_on(running).expect("the task must not panic");
    match outcome {
        Err(DbCanonError::Cancelled(message)) => println!("cancelled: {message}"),
        other => panic!("expected a cancellation, got {other:?}"),
    }
}

#[test]
#[ignore]
fn live_query_timeout_reports_the_timeout_reason() {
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
        .expect("a timeout must return partial data instead of a driver error");
    assert_eq!(view.truncation, TruncationReason::Timeout);
    println!("rows={} elapsed_ms={}", view.rows.len(), view.elapsed_ms);
}
