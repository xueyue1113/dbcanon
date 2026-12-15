use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::{build_test_database, database_path, open_readonly, SqliteDriver, TestDatabaseGuard};
use dbcanon_driver::QueryExecutionContext;
use dbcanon_types::{
    Catalog, CellValue, ColumnMeta, ColumnProfile, ConnectionConfig, DbCanonError, DriverKind,
    ProfileRequest, QueryColumn, QueryLimits, TableProfile, TruncationReason,
};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn build_fixture_database(tag: &str) -> (PathBuf, TestDatabaseGuard) {
    let root = workspace_root();
    let schema = std::fs::read_to_string(root.join("fixtures/messy-demo/schema.sql")).unwrap();
    let seed = std::fs::read_to_string(root.join("fixtures/messy-demo/seed.sql")).unwrap();
    build_test_database(tag, &schema, &seed)
}

struct Fixture {
    config: ConnectionConfig,
    _guard: TestDatabaseGuard,
}

fn fixture_config() -> Fixture {
    let (database, guard) = build_fixture_database("driver");
    Fixture {
        config: ConnectionConfig {
            name: "messy-demo".to_string(),
            db_type: DriverKind::Sqlite,
            database: Some(database.to_string_lossy().into_owned()),
            host: None,
            port: None,
            username: None,
        },
        _guard: guard,
    }
}

fn config_with_database(database: String) -> ConnectionConfig {
    ConnectionConfig {
        name: "messy-demo".to_string(),
        db_type: DriverKind::Sqlite,
        database: Some(database),
        host: None,
        port: None,
        username: None,
    }
}

fn catalog_column<'a>(catalog: &'a Catalog, table: &str, column: &str) -> &'a ColumnMeta {
    catalog
        .tables
        .iter()
        .find(|candidate| candidate.name == table)
        .unwrap_or_else(|| panic!("missing table {table}"))
        .columns
        .iter()
        .find(|candidate| candidate.name == column)
        .unwrap_or_else(|| panic!("missing column {table}.{column}"))
}

fn profile_column<'a>(profile: &'a TableProfile, column: &str) -> &'a ColumnProfile {
    profile
        .columns
        .iter()
        .find(|candidate| candidate.column == column)
        .unwrap_or_else(|| panic!("missing profile column {column}"))
}

fn fixture_from_sql(tag: &str, schema: &str, seed: &str) -> Fixture {
    let (database, guard) = build_test_database(tag, schema, seed);
    Fixture {
        config: ConnectionConfig {
            name: "custom".to_string(),
            db_type: DriverKind::Sqlite,
            database: Some(database.to_string_lossy().into_owned()),
            host: None,
            port: None,
            username: None,
        },
        _guard: guard,
    }
}
#[test]
fn reads_four_tables_and_two_views() {
    let fixture = fixture_config();
    let driver = SqliteDriver::new(fixture.config).unwrap();
    let catalog = driver.read_catalog().unwrap();
    let tables: Vec<_> = catalog
        .tables
        .iter()
        .map(|table| table.name.as_str())
        .collect();
    for expected in [
        "customers",
        "orders",
        "order_refunds",
        "customer_snapshot",
        "v_monthly_sales",
        "v_refund_sales",
    ] {
        assert!(
            tables.contains(&expected),
            "missing object {expected}: {tables:?}"
        );
    }
    let customers = catalog
        .tables
        .iter()
        .find(|table| table.name == "customers")
        .unwrap();
    assert_eq!(customers.kind, "table");
    let cust_id = customers
        .columns
        .iter()
        .find(|column| column.name == "cust_id")
        .unwrap();
    assert_eq!(cust_id.data_type, "INTEGER");
    assert!(!cust_id.nullable);
    assert_eq!(cust_id.comment, None);
    assert!(!catalog_column(&catalog, "customers", "cust_name").nullable);
    assert!(catalog_column(&catalog, "customers", "status").nullable);
    assert!(catalog_column(&catalog, "customer_snapshot", "amount").nullable);
    assert_eq!(
        catalog_column(&catalog, "orders", "amount").data_type,
        "REAL"
    );
    let monthly_sales = catalog
        .tables
        .iter()
        .find(|table| table.name == "v_monthly_sales")
        .unwrap();
    assert_eq!(monthly_sales.kind, "view");
    assert!(catalog_column(&catalog, "v_monthly_sales", "sales_amount").nullable);
}

#[test]
fn reads_view_sql_as_routines() {
    let fixture = fixture_config();
    let driver = SqliteDriver::new(fixture.config).unwrap();
    let routines = driver.read_routines().unwrap();
    assert_eq!(routines.len(), 2);
    for routine in &routines {
        assert_eq!(routine.kind, "view");
        let sql = routine.sql.as_deref().unwrap();
        assert!(sql.to_ascii_lowercase().contains("create view"));
        assert_eq!(routine.unavailable_reason, None);
    }
    let sales = routines
        .iter()
        .find(|routine| routine.name == "v_monthly_sales")
        .unwrap();
    assert!(sales.sql.as_ref().unwrap().contains("sales_amount"));
}

#[test]
fn profiles_with_aggregate_queries_only() {
    let fixture = fixture_config();
    let driver = SqliteDriver::new(fixture.config).unwrap();
    let profile = driver
        .read_profile(&ProfileRequest {
            table: "orders".to_string(),
            columns: vec!["customer_no".to_string(), "amount".to_string()],
            low_cardinality_threshold: None,
        })
        .unwrap();
    assert_eq!(profile.unavailable_reason, None);
    assert_eq!(profile.columns.len(), 2);
    let amount = profile_column(&profile, "amount");
    assert_eq!(amount.null_ratio, Some(0.0));
    assert_eq!(amount.distinct_count, Some(2));
    assert_eq!(amount.min_value.as_deref(), Some("100.0"));
    assert_eq!(amount.max_value.as_deref(), Some("200.0"));
    assert!(amount.masked_common_values.is_empty());
    let customer_no = profile_column(&profile, "customer_no");
    assert_eq!(customer_no.distinct_count, Some(2));
    assert_eq!(customer_no.min_value.as_deref(), Some("1"));
    assert_eq!(customer_no.max_value.as_deref(), Some("2"));
}

#[test]
fn executes_only_validated_readonly_sql() {
    let fixture = fixture_config();
    let driver = SqliteDriver::new(fixture.config).unwrap();
    let limits = QueryLimits {
        max_rows: 10,
        timeout_seconds: 5,
        max_result_bytes: 1024 * 1024,
    };
    let result = driver
        .read_only_query(
            "SELECT cust_id, cust_name FROM customers ORDER BY cust_id",
            limits,
        )
        .unwrap();
    assert_eq!(result.columns, vec!["cust_id", "cust_name"]);
    assert_eq!(result.rows.len(), 2);
    assert!(!result.truncated);

    let rejected = driver
        .read_only_query("DELETE FROM customers", limits)
        .unwrap_err();
    assert!(rejected
        .to_string()
        .contains("read-only SQL validation failed"));
}

#[test]
fn rejects_uri_memory_and_missing_paths() {
    for invalid in [":memory:", "file:demo.db?mode=rw"] {
        assert!(
            database_path(&config_with_database(invalid.to_string())).is_err(),
            "expected {invalid} to be rejected"
        );
    }
    assert!(open_readonly(&config_with_database("definitely-missing.db".to_string())).is_err());
}

#[test]
fn resolves_relative_fixture_path_to_existing_file() {
    let source = "schema.sql";
    let original = std::env::current_dir().unwrap();
    std::env::set_current_dir(workspace_root()).unwrap();
    let resolved = database_path(&config_with_database(source.to_string()));
    std::env::set_current_dir(&original).unwrap();

    let resolved = resolved.expect("relative fixture path must resolve from workspace root");
    let path = PathBuf::from(&resolved);
    assert!(path.is_file(), "resolved path is not a file: {resolved}");
    assert!(path.ends_with("fixtures/messy-demo/schema.sql"));
    assert_eq!(
        SqliteDriver::new(config_with_database(source.to_string()))
            .unwrap()
            .config()
            .database
            .as_deref(),
        Some(resolved.as_str())
    );
}

#[test]
fn fixture_source_files_are_present() {
    let root = workspace_root().join("fixtures/messy-demo");
    for name in ["schema.sql", "seed.sql", "expected.yaml"] {
        assert!(root.join(name).is_file(), "missing fixture file {name}");
    }
}

#[test]
fn primary_key_nullability_follows_sqlite_semantics() {
    let schema = "
CREATE TABLE alias_key (id INTEGER PRIMARY KEY, note TEXT);
CREATE TABLE int_key (id INT PRIMARY KEY, note TEXT);
CREATE TABLE text_key (code TEXT PRIMARY KEY, note TEXT);
CREATE TABLE composite_rowid (a INTEGER, b TEXT, PRIMARY KEY (a, b));
CREATE TABLE without_rowid (a INTEGER, b TEXT, PRIMARY KEY (a, b)) WITHOUT ROWID;
CREATE TABLE required (id INTEGER NOT NULL, optional TEXT, omitted);
CREATE TABLE with_unique (code TEXT UNIQUE, other TEXT);
";
    let fixture = fixture_from_sql("primary-key", schema, "");
    let driver = SqliteDriver::new(fixture.config).unwrap();
    let catalog = driver.read_catalog().unwrap();

    assert!(!catalog_column(&catalog, "alias_key", "id").nullable);
    assert!(catalog_column(&catalog, "alias_key", "note").nullable);
    assert!(catalog_column(&catalog, "int_key", "id").nullable);
    assert!(catalog_column(&catalog, "text_key", "code").nullable);
    assert!(catalog_column(&catalog, "composite_rowid", "a").nullable);
    assert!(catalog_column(&catalog, "composite_rowid", "b").nullable);
    assert!(!catalog_column(&catalog, "without_rowid", "a").nullable);
    assert!(!catalog_column(&catalog, "without_rowid", "b").nullable);
    assert!(!catalog_column(&catalog, "required", "id").nullable);
    assert!(catalog_column(&catalog, "required", "optional").nullable);
    assert!(catalog_column(&catalog, "required", "omitted").nullable);
    assert_eq!(
        catalog_column(&catalog, "required", "omitted").data_type,
        "UNKNOWN"
    );
    assert_eq!(
        catalog_column(&catalog, "alias_key", "id").data_type,
        "INTEGER"
    );
    assert!(catalog_column(&catalog, "alias_key", "id").primary_key);
    assert!(!catalog_column(&catalog, "alias_key", "note").primary_key);
    assert!(catalog_column(&catalog, "composite_rowid", "a").primary_key);
    assert!(catalog_column(&catalog, "composite_rowid", "b").primary_key);
    assert!(catalog_column(&catalog, "without_rowid", "a").primary_key);
    assert!(catalog_column(&catalog, "with_unique", "code").unique);
    assert!(!catalog_column(&catalog, "with_unique", "other").unique);
}

#[test]
fn profile_reports_storage_class_text_and_nulls() {
    let schema = "
CREATE TABLE probe (
    amount REAL NOT NULL,
    ratio REAL,
    label TEXT,
    empty TEXT,
    whole INTEGER NOT NULL
);
";
    let seed = "
INSERT INTO probe VALUES
    (100.0, NULL, 'b', NULL, 7),
    (200.5, 0.25, 'a', NULL, 9);
";
    let fixture = fixture_from_sql("profile-types", schema, seed);
    let driver = SqliteDriver::new(fixture.config).unwrap();
    let profile = driver
        .read_profile(&ProfileRequest {
            table: "probe".to_string(),
            columns: Vec::new(),
            low_cardinality_threshold: None,
        })
        .unwrap();
    assert_eq!(profile.unavailable_reason, None);
    assert_eq!(profile.columns.len(), 5);

    let amount = profile_column(&profile, "amount");
    assert_eq!(amount.null_ratio, Some(0.0));
    assert_eq!(amount.distinct_count, Some(2));
    assert_eq!(amount.min_value.as_deref(), Some("100.0"));
    assert_eq!(amount.max_value.as_deref(), Some("200.5"));

    let ratio = profile_column(&profile, "ratio");
    assert_eq!(ratio.null_ratio, Some(0.5));
    assert_eq!(ratio.min_value.as_deref(), Some("0.25"));
    assert_eq!(ratio.max_value.as_deref(), Some("0.25"));

    let label = profile_column(&profile, "label");
    assert_eq!(label.null_ratio, Some(0.0));
    assert_eq!(label.min_value, None, "text columns never expose bounds");
    assert_eq!(label.max_value, None, "text columns never expose bounds");

    let empty = profile_column(&profile, "empty");
    assert_eq!(empty.null_ratio, Some(1.0));
    assert_eq!(empty.distinct_count, Some(0));
    assert_eq!(empty.min_value, None);
    assert_eq!(empty.max_value, None);

    let whole = profile_column(&profile, "whole");
    assert_eq!(whole.min_value.as_deref(), Some("7"));
    assert_eq!(whole.max_value.as_deref(), Some("9"));

    let subset = driver
        .read_profile(&ProfileRequest {
            table: "probe".to_string(),
            columns: vec!["whole".to_string()],
            low_cardinality_threshold: None,
        })
        .unwrap();
    assert_eq!(subset.columns.len(), 1);
    assert_eq!(subset.columns[0].column, "whole");
}

fn typed_row_database() -> (PathBuf, TestDatabaseGuard) {
    build_test_database(
        "typed-rows",
        "CREATE TABLE rows (id INTEGER, label TEXT, active BOOLEAN, ratio REAL, payload BLOB);",
        "INSERT INTO rows VALUES (1, '', 1, 1.5, X'0102'), (2, 'x', 0, NULL, NULL);",
    )
}

fn typed_row_driver() -> (SqliteDriver, TestDatabaseGuard) {
    let (database, guard) = typed_row_database();
    let driver = SqliteDriver::new(config_with_database(
        database.to_string_lossy().into_owned(),
    ))
    .unwrap();
    (driver, guard)
}

#[test]
fn typed_query_keeps_null_empty_text_numbers_booleans_blobs_and_column_types() {
    let (driver, _guard) = typed_row_driver();
    let view = driver
        .read_only_query_with(
            "SELECT id, label, active, ratio, payload FROM rows ORDER BY id",
            QueryLimits::default(),
            &QueryExecutionContext::new(),
        )
        .unwrap();
    assert_eq!(
        view.columns,
        vec![
            QueryColumn::new("id", "INTEGER"),
            QueryColumn::new("label", "TEXT"),
            QueryColumn::new("active", "BOOLEAN"),
            QueryColumn::new("ratio", "REAL"),
            QueryColumn::new("payload", "BLOB"),
        ]
    );
    assert_eq!(
        view.rows[0],
        vec![
            CellValue::integer(1),
            CellValue::text(""),
            CellValue::boolean(true),
            CellValue::real(1.5),
            CellValue::binary(&[0x01, 0x02]),
        ]
    );
    assert_eq!(view.rows[1][3], CellValue::Null);
    assert_eq!(view.rows[1][4], CellValue::Null);
    assert_ne!(view.rows[0][1], CellValue::Null);
    assert_eq!(view.truncation, TruncationReason::None);
    assert!(!view.has_more);
}

#[test]
fn legacy_query_still_returns_text_rows() {
    let (driver, _guard) = typed_row_driver();
    let result = driver
        .read_only_query(
            "SELECT id, label FROM rows ORDER BY id",
            QueryLimits::default(),
        )
        .unwrap();
    assert_eq!(result.columns, vec!["id", "label"]);
    assert_eq!(
        result.rows,
        vec![
            vec!["1".to_string(), String::new()],
            vec!["2".to_string(), "x".to_string()],
        ]
    );
    assert!(!result.truncated);
}

#[test]
fn row_and_byte_limits_report_distinct_truncation_reasons() {
    let (driver, _guard) = typed_row_driver();
    let by_rows = driver
        .read_only_query_with(
            "SELECT id, label FROM rows ORDER BY id",
            QueryLimits {
                max_rows: 1,
                timeout_seconds: 5,
                max_result_bytes: 1024 * 1024,
            },
            &QueryExecutionContext::new(),
        )
        .unwrap();
    assert_eq!(by_rows.rows.len(), 1);
    assert_eq!(by_rows.truncation, TruncationReason::MaxRows);
    assert!(by_rows.has_more);

    let by_bytes = driver
        .read_only_query_with(
            "SELECT id, label FROM rows ORDER BY id",
            QueryLimits {
                max_rows: 100,
                timeout_seconds: 5,
                max_result_bytes: 2,
            },
            &QueryExecutionContext::new(),
        )
        .unwrap();
    assert!(by_bytes.rows.is_empty());
    assert_eq!(by_bytes.truncation, TruncationReason::MaxBytes);
    assert!(by_bytes.has_more);
}

fn slow_readonly_select() -> String {
    let tables: Vec<String> = (0..25)
        .map(|index| format!("customers AS c{index}"))
        .collect();
    format!("SELECT 1 FROM {}", tables.join(", "))
}

#[test]
fn a_cancel_request_interrupts_the_running_statement() {
    let fixture = fixture_config();
    let driver = SqliteDriver::new(fixture.config).unwrap();
    let context = QueryExecutionContext::new();
    let running = {
        let context = context.clone();
        std::thread::spawn(move || {
            let statement = slow_readonly_select();
            driver.read_only_query_with(
                &statement,
                QueryLimits {
                    max_rows: 5_000_000,
                    timeout_seconds: 60,
                    max_result_bytes: 512 * 1024 * 1024,
                },
                &context,
            )
        })
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while !context.has_database_cancel() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    assert_eq!(runtime.block_on(context.request_cancel()), Some(true));
    let error = running.join().unwrap().unwrap_err();
    assert!(matches!(error, DbCanonError::Cancelled(_)), "{error}");
}

#[test]
fn a_timeout_returns_partial_rows_with_the_timeout_reason() {
    let fixture = fixture_config();
    let driver = SqliteDriver::new(fixture.config).unwrap();
    let view = driver
        .read_only_query_with(
            &slow_readonly_select(),
            QueryLimits {
                max_rows: 5_000_000,
                timeout_seconds: 1,
                max_result_bytes: 512 * 1024 * 1024,
            },
            &QueryExecutionContext::new(),
        )
        .unwrap();
    assert_eq!(view.truncation, TruncationReason::Timeout);
    assert!(!view.has_more);
}
