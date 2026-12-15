use dbcanon_driver::{Driver, DriverFactory};
use dbcanon_driver_doris::ident::{
    qualified, quote_identifier, starts_with_read_keyword, statement_head, string_literal,
};
use dbcanon_driver_doris::sql::{
    catalog_columns_sql, catalog_foreign_keys_sql, catalog_tables_sql, column_aggregate_sql,
    column_enum_sql, kill_query_sql, row_count_sql, schema_exists_sql, show_create_view_sql,
    supports_bounds, table_columns_sql, table_kind_sql, views_sql, CONNECTION_ID_SQL, TEST_SQL,
};
use dbcanon_driver_doris::{
    DorisConnectSettings, DorisDriver, DorisDriverFactory, DorisSslMode, DORIS_FE_PORT,
    FOREIGN_KEYS_UNAVAILABLE, PASSWORD_ENV,
};
use dbcanon_types::{ConnectionConfig, ConnectionTarget, DbCanonError, DriverKind, QueryLimits};

fn target(port: Option<u16>) -> ConnectionTarget {
    ConnectionTarget {
        config: ConnectionConfig {
            name: "contract".to_string(),
            db_type: DriverKind::Doris,
            database: Some("dbcanon_live".to_string()),
            host: Some("127.0.0.1".to_string()),
            port,
            username: Some("dbcanon".to_string()),
        },
    }
}

struct EnvGuard {
    saved: Vec<(&'static str, Option<String>)>,
}

impl EnvGuard {
    fn new(keys: &[&'static str]) -> Self {
        let saved = keys
            .iter()
            .map(|key| (*key, std::env::var(key).ok()))
            .collect();
        Self { saved }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        for (key, value) in &self.saved {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
    }
}

#[test]
fn information_schema_catalog_queries_match_the_doris_metadata_contract() {
    let tables = catalog_tables_sql("dbcanon_live").unwrap();
    assert!(tables.contains("FROM information_schema.tables AS t"));
    assert!(tables.contains("t.TABLE_COMMENT"));
    assert!(tables.contains("t.TABLE_SCHEMA = 'dbcanon_live'"));
    assert!(tables.contains("ORDER BY t.TABLE_NAME"));

    let columns = catalog_columns_sql("dbcanon_live").unwrap();
    assert!(columns.contains("FROM information_schema.columns AS c"));
    assert!(columns.contains("c.COLUMN_COMMENT"));
    assert!(columns.contains("c.IS_NULLABLE"));
    assert!(columns.contains("ORDER BY c.TABLE_NAME, c.ORDINAL_POSITION"));

    let exists = schema_exists_sql("dbcanon_live").unwrap();
    assert!(exists.contains("FROM information_schema.schemata"));
    assert!(exists.contains("SCHEMA_NAME = 'dbcanon_live'"));

    let keys = catalog_foreign_keys_sql("dbcanon_live").unwrap();
    assert!(keys.contains("information_schema.key_column_usage AS kcu"));
    assert!(keys.contains("JOIN information_schema.referential_constraints AS rc"));
    assert!(keys.contains("kcu.REFERENCED_COLUMN_NAME IS NOT NULL"));
    assert!(keys.contains("ORDER BY kcu.TABLE_NAME, kcu.CONSTRAINT_NAME, kcu.ORDINAL_POSITION"));

    let views = views_sql("dbcanon_live").unwrap();
    assert!(views.contains("information_schema.views AS v"));
    assert!(views.contains("v.VIEW_DEFINITION"));
    assert!(views.contains("ORDER BY v.TABLE_NAME"));

    let kind = table_kind_sql("dbcanon_live", "orders").unwrap();
    assert!(kind.contains("t.TABLE_TYPE"));
    assert!(kind.contains("t.TABLE_SCHEMA = 'dbcanon_live' AND t.TABLE_NAME = 'orders'"));

    let table_columns = table_columns_sql("dbcanon_live", "orders").unwrap();
    assert!(table_columns.contains("c.COLUMN_NAME, c.DATA_TYPE"));
    assert!(table_columns.contains("ORDER BY c.ORDINAL_POSITION"));
    assert!(FOREIGN_KEYS_UNAVAILABLE.contains("foreign key metadata"));
}

#[test]
fn profile_and_routine_queries_use_doris_string_casts_and_quoted_targets() {
    assert_eq!(
        show_create_view_sql("dbcanon_live", "v_orders").unwrap(),
        "SHOW CREATE VIEW `dbcanon_live`.`v_orders`"
    );
    assert_eq!(
        row_count_sql("dbcanon_live", "orders").unwrap(),
        "SELECT COUNT(*) FROM `dbcanon_live`.`orders`"
    );

    let bounded = column_aggregate_sql("dbcanon_live", "orders", "amount", true).unwrap();
    assert!(bounded.contains("CAST(MIN(`amount`) AS STRING)"));
    assert!(bounded.contains("CAST(MAX(`amount`) AS STRING)"));
    assert!(bounded.contains("FROM `dbcanon_live`.`orders`"));
    let unbounded = column_aggregate_sql("dbcanon_live", "orders", "member_code", false).unwrap();
    assert!(!unbounded.contains("AS STRING"));
    assert!(unbounded.contains("COUNT(DISTINCT `member_code`)"));

    let enum_sql = column_enum_sql("dbcanon_live", "orders", "status", 20).unwrap();
    assert!(enum_sql.contains("SELECT CAST(`status` AS STRING), COUNT(*)"));
    assert!(enum_sql.contains("WHERE `status` IS NOT NULL"));
    assert!(enum_sql.contains("LIMIT 21"));
    assert!(supports_bounds("DECIMAL(12,2)"));
    assert!(supports_bounds("BIGINT"));
    assert!(!supports_bounds("VARCHAR(32)"));
    assert!(supports_bounds("DATETIME"));

    assert_eq!(kill_query_sql(42), "KILL QUERY 42");
    assert_eq!(TEST_SQL, "SELECT VERSION()");
    assert_eq!(CONNECTION_ID_SQL, "SELECT CONNECTION_ID()");
}

#[test]
fn special_table_and_database_names_are_escaped_or_rejected_before_reaching_doris() {
    assert_eq!(
        qualified("sales_2024", "order-detail").unwrap(),
        "`sales_2024`.`order-detail`"
    );
    assert_eq!(
        qualified("销售库", "订单明细").unwrap(),
        "`销售库`.`订单明细`"
    );
    assert_eq!(quote_identifier(" spaced name ").unwrap(), "`spaced name`");

    assert!(quote_identifier("bad`name").is_err());
    assert!(quote_identifier("bad\0name").is_err());
    assert!(quote_identifier("bad\tname").is_err());
    assert!(qualified("sales", "bad`name").is_err());

    assert_eq!(string_literal("o'brien\\db").unwrap(), "'o''brien\\\\db'");
    assert!(string_literal("line1\nline2").is_err());
    assert!(string_literal("   ").is_err());

    let escaped = catalog_tables_sql("sa'les\\db").unwrap();
    assert!(
        escaped.contains("t.TABLE_SCHEMA = 'sa''les\\\\db'"),
        "{escaped}"
    );
    assert!(catalog_columns_sql("sa'les\\db")
        .unwrap()
        .contains("c.TABLE_SCHEMA = 'sa''les\\\\db'"));

    let quoted = table_columns_sql("db's", "or--ders").unwrap();
    assert!(quoted.contains("c.TABLE_NAME = 'or--ders'"), "{quoted}");
    let select_prefix = format!("{} note\nSELECT 1", concat!("-", "-"));
    assert!(starts_with_read_keyword(&select_prefix));
    assert_eq!(statement_head(&select_prefix), "SELECT 1");
    let write_prefix = format!("{} note\nDELETE FROM orders", concat!("-", "-"));
    assert!(!starts_with_read_keyword(&write_prefix));
    let block = format!(
        "{} note {} INSERT INTO orders VALUES (1)",
        concat!("/", "*"),
        concat!("*", "/")
    );
    assert_eq!(statement_head(&block), "INSERT INTO orders VALUES (1)");
    assert!(starts_with_read_keyword(
        "WITH recent AS (SELECT 1) SELECT * FROM recent"
    ));
    assert!(!starts_with_read_keyword(
        "SHOW CREATE VIEW `dbcanon_live`.`v_orders`"
    ));
}

#[test]
fn settings_default_to_port_9030_and_never_expose_the_password() {
    assert_eq!(DORIS_FE_PORT, 9030);
    let settings =
        DorisConnectSettings::from_target_with_password(&target(None), Some("top-secret"))
            .unwrap()
            .with_ssl_mode(DorisSslMode::VerifyCa);
    assert_eq!(settings.port(), 9030);
    assert_eq!(settings.host(), "127.0.0.1");
    assert_eq!(settings.database(), "dbcanon_live");
    assert_eq!(settings.username(), "dbcanon");
    assert_eq!(settings.ssl_mode().as_str(), "verify_ca");
    assert_eq!(settings.endpoint(), "127.0.0.1:9030/dbcanon_live");
    assert!(settings.describe().contains("127.0.0.1:9030/dbcanon_live"));
    assert!(!settings.describe().contains("top-secret"));
    assert!(!format!("{settings:?}").contains("top-secret"));
    assert!(format!("{settings:?}").contains("***"));
    assert_eq!(
        settings.redact("connect failed for top-secret at 9030"),
        "connect failed for *** at 9030"
    );

    let explicit =
        DorisConnectSettings::from_target_with_password(&target(Some(19030)), Some("pw")).unwrap();
    assert_eq!(explicit.port(), 19030);
    assert!(DorisConnectSettings::from_target_with_password(&target(Some(0)), Some("pw")).is_err());
    let mut blank = target(None);
    blank.config.database = Some("   ".to_string());
    assert!(DorisConnectSettings::from_target_with_password(&blank, Some("pw")).is_err());
    let mut no_host = target(None);
    no_host.config.host = None;
    assert!(DorisConnectSettings::from_target_with_password(&no_host, Some("pw")).is_err());
}

#[test]
fn password_comes_from_environment_and_errors_are_redacted() {
    let _guard = EnvGuard::new(&[
        PASSWORD_ENV,
        "GOV_DORIS_PASSWORD",
        "DBCANON_DORIS_SSL_MODE",
        "GOV_DORIS_SSL_MODE",
    ]);
    std::env::remove_var(PASSWORD_ENV);
    std::env::remove_var("GOV_DORIS_PASSWORD");
    std::env::remove_var("DBCANON_DORIS_SSL_MODE");
    std::env::remove_var("GOV_DORIS_SSL_MODE");

    let missing = DorisConnectSettings::from_target(&target(None)).unwrap_err();
    assert!(missing.to_string().contains(PASSWORD_ENV), "{missing}");

    std::env::set_var(PASSWORD_ENV, "env-secret");
    let from_primary = DorisConnectSettings::from_target(&target(None)).unwrap();
    assert_eq!(from_primary.port(), 9030);
    let debug = format!("{from_primary:?}");
    assert!(!debug.contains("env-secret"), "{debug}");
    assert_eq!(from_primary.redact("env-secret leaked"), "*** leaked");

    std::env::remove_var(PASSWORD_ENV);
    std::env::set_var("GOV_DORIS_PASSWORD", "legacy-secret");
    let from_legacy = DorisConnectSettings::from_target(&target(Some(9031))).unwrap();
    assert_eq!(from_legacy.port(), 9031);
    assert!(format!("{from_legacy:?}").contains("***"));
    assert!(!format!("{from_legacy:?}").contains("legacy-secret"));

    std::env::set_var(PASSWORD_ENV, "  ");
    std::env::set_var("DBCANON_DORIS_SSL_MODE", "preferred");
    let trimmed = DorisConnectSettings::from_target(&target(None)).unwrap();
    assert_eq!(trimmed.ssl_mode().as_str(), "preferred");
    assert!(trimmed.redact("legacy-secret").contains("***"));
}

#[tokio::test]
async fn read_only_queries_are_rejected_before_any_connection_is_opened() {
    let target = target(Some(1));
    let driver = DorisDriverFactory
        .create_with_password(&target, Some("contract-secret"))
        .unwrap();
    assert_eq!(Driver::kind(driver.as_ref()), DriverKind::Doris);
    assert!(driver.info().name.to_lowercase().contains("doris"));

    for statement in [
        "DELETE FROM `dbcanon_live`.`orders`",
        "UPDATE `dbcanon_live`.`orders` SET amount = 0",
        "INSERT INTO `dbcanon_live`.`orders` VALUES (1)",
        "CREATE TABLE `dbcanon_live`.`x` (id INT)",
        "DROP TABLE `dbcanon_live`.`orders`",
        "SELECT 1; DROP TABLE `dbcanon_live`.`orders`",
        "EXPLAIN SELECT * FROM `dbcanon_live`.`orders`",
        "WITH RECURSIVE t(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM t) SELECT * FROM t",
        "SELECT pg_sleep(1) IN (SELECT 1)",
        "SELECT 1 WHERE pg_sleep(1) = ANY (SELECT 1)",
    ] {
        let error = driver
            .execute_readonly(statement, QueryLimits::default())
            .await
            .expect_err("unsafe SQL must be rejected before connecting");
        assert!(
            matches!(error, DbCanonError::InvalidInput(_)),
            "unexpected error for {statement}: {error}"
        );
    }

    let driver = DorisDriver::new(
        DorisConnectSettings::from_target_with_password(&target, Some("contract-secret")).unwrap(),
    );
    let error = driver
        .read_only_query("SELECT 1", QueryLimits::default())
        .await
        .expect_err("port 1 has no Doris server; connecting must fail instead of succeeding");
    assert!(
        !matches!(error, DbCanonError::InvalidInput(_)),
        "unexpected rejection for a safe SELECT: {error}"
    );
}
