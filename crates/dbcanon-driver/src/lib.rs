mod context;

use std::sync::Arc;

use async_trait::async_trait;
use dbcanon_types::{
    Catalog, ConnectionStatus, ConnectionTarget, DbCanonError, EnumValue, ForeignKey,
    ProfileRequest, QueryLimits, QueryResult, QueryResultView, Routine, TableProfile,
    DEFAULT_LOW_CARDINALITY_THRESHOLD, MAX_ENUM_VALUE_CHARS,
};

pub use context::{DatabaseCancelFuture, DatabaseCancelHook, QueryExecutionContext};
pub use dbcanon_types::{DriverInfo, DriverKind};

/// Default per-query execution timeout applied across drivers when unspecified.
pub const DEFAULT_QUERY_TIMEOUT_SECS: u64 = 15;

/// Normalizes a configured query timeout in seconds to a positive safe duration.
pub fn effective_query_timeout_secs(configured: u64) -> u64 {
    if configured == 0 {
        DEFAULT_QUERY_TIMEOUT_SECS
    } else {
        configured
    }
}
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

pub fn factory_for_kind(
    factories: &[Arc<dyn DriverFactory>],
    kind: DriverKind,
) -> Result<&Arc<dyn DriverFactory>, DbCanonError> {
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

pub struct ForeignKeyColumn {
    pub group: String,
    pub name: Option<String>,
    pub from_table: String,
    pub from_column: String,
    pub to_table: String,
    pub to_column: String,
}

pub fn group_foreign_keys(mut rows: Vec<ForeignKeyColumn>) -> Vec<ForeignKey> {
    rows.sort_by(|left, right| {
        (&left.from_table, &left.group).cmp(&(&right.from_table, &right.group))
    });
    let mut keys: Vec<ForeignKey> = Vec::new();
    let mut open: Option<(String, String)> = None;
    for row in rows {
        let group = (row.from_table.clone(), row.group);
        if open.as_ref() != Some(&group) {
            keys.push(ForeignKey {
                name: row.name,
                from_table: row.from_table,
                from_columns: Vec::new(),
                to_table: row.to_table,
                to_columns: Vec::new(),
            });
            open = Some(group);
        }
        if let Some(last) = keys.last_mut() {
            last.from_columns.push(row.from_column);
            last.to_columns.push(row.to_column);
        }
    }
    keys
}

pub fn low_cardinality_threshold(request: &ProfileRequest) -> u32 {
    request
        .low_cardinality_threshold
        .unwrap_or(DEFAULT_LOW_CARDINALITY_THRESHOLD)
}

pub fn enum_distribution(
    distinct_count: Option<u64>,
    threshold: u32,
    rows: &[Vec<Option<String>>],
) -> Vec<EnumValue> {
    let limit = u64::from(threshold);
    if !distinct_count.is_some_and(|count| count <= limit) {
        return Vec::new();
    }
    if rows.len() as u64 > limit {
        return Vec::new();
    }
    let mut values = Vec::with_capacity(rows.len());
    for row in rows {
        let (Some(value), Some(count)) = (
            row.first().and_then(|cell| cell.as_deref()),
            row.get(1)
                .and_then(|cell| cell.as_deref())
                .and_then(|text| text.trim().parse::<u64>().ok()),
        ) else {
            return Vec::new();
        };
        if value.chars().count() > MAX_ENUM_VALUE_CHARS {
            return Vec::new();
        }
        values.push(EnumValue {
            value: value.to_string(),
            count,
        });
    }
    values.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.value.cmp(&right.value))
    });
    values
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundsKind {
    Numeric,
    DateTime,
}

pub fn bounds_kind(data_type: &str) -> Option<BoundsKind> {
    let mut lowered = data_type.trim().to_ascii_lowercase();
    loop {
        if let Some(inner) = lowered
            .strip_prefix("lowcardinality(")
            .and_then(|rest| rest.strip_suffix(')'))
        {
            lowered = inner.trim().to_string();
            continue;
        }
        if let Some(inner) = lowered
            .strip_prefix("nullable(")
            .and_then(|rest| rest.strip_suffix(')'))
        {
            lowered = inner.trim().to_string();
            continue;
        }
        break;
    }
    if lowered.is_empty() || lowered.ends_with("[]") || lowered.starts_with("double precision") {
        return if lowered.starts_with("double precision") {
            Some(BoundsKind::Numeric)
        } else {
            None
        };
    }
    let base = lowered
        .split(['(', '[', ' ', '<'])
        .next()
        .unwrap_or("")
        .trim();
    if matches!(
        base,
        "tinyint"
            | "smallint"
            | "mediumint"
            | "int"
            | "integer"
            | "int2"
            | "int4"
            | "int8"
            | "int16"
            | "int32"
            | "int64"
            | "int128"
            | "int256"
            | "uint8"
            | "uint16"
            | "uint32"
            | "uint64"
            | "uint128"
            | "uint256"
            | "bigint"
            | "largeint"
            | "real"
            | "float"
            | "float4"
            | "float8"
            | "float32"
            | "float64"
            | "double"
            | "decimal"
            | "decimal32"
            | "decimal64"
            | "decimal128"
            | "decimal256"
            | "decimalv2"
            | "decimalv3"
            | "numeric"
            | "money"
            | "oid"
            | "year"
    ) {
        return Some(BoundsKind::Numeric);
    }
    matches!(
        base,
        "date"
            | "date32"
            | "datev2"
            | "datetime"
            | "datetime32"
            | "datetime64"
            | "datetimev2"
            | "time"
            | "timetz"
            | "timestamp"
            | "timestamptz"
            | "interval"
    )
    .then_some(BoundsKind::DateTime)
}

pub fn bounds_allowed(data_type: &str) -> bool {
    bounds_kind(data_type).is_some()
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

    #[test]
    fn bounds_are_limited_to_numeric_and_date_time_types() {
        for text in [
            "varchar(64)",
            "character varying",
            "char(2)",
            "text",
            "citext",
            "tinytext",
            "longtext",
            "string",
            "uuid",
            "enum('a')",
            "json",
            "inet",
            "boolean",
            "",
            "text[]",
        ] {
            assert!(!bounds_allowed(text), "{text} must not expose bounds");
        }
        for numeric in [
            "int",
            "bigint",
            "integer",
            "smallint",
            "mediumint",
            "tinyint",
            "largeint",
            "int2",
            "int4",
            "int8",
            "float",
            "float4",
            "float8",
            "real",
            "double",
            "double precision",
            "decimal(18, 2)",
            "decimalv3(18, 2)",
            "numeric",
            "money",
            "year",
        ] {
            assert_eq!(bounds_kind(numeric), Some(BoundsKind::Numeric), "{numeric}");
        }
        for moment in [
            "date",
            "datev2",
            "datetime",
            "datetimev2(3)",
            "time",
            "time with time zone",
            "timestamp",
            "timestamp without time zone",
            "timestamptz",
        ] {
            assert_eq!(bounds_kind(moment), Some(BoundsKind::DateTime), "{moment}");
        }
    }

    fn key_row(
        group: &str,
        name: Option<&str>,
        table: &str,
        column: &str,
        target: &str,
        target_column: &str,
    ) -> ForeignKeyColumn {
        ForeignKeyColumn {
            group: group.to_string(),
            name: name.map(str::to_string),
            from_table: table.to_string(),
            from_column: column.to_string(),
            to_table: target.to_string(),
            to_column: target_column.to_string(),
        }
    }

    fn enum_row(value: &str, count: &str) -> Vec<Option<String>> {
        vec![Some(value.to_string()), Some(count.to_string())]
    }

    #[test]
    fn composite_foreign_keys_keep_column_pair_order() {
        let keys = group_foreign_keys(vec![
            key_row(
                "o2",
                Some("fk_order_item"),
                "orders",
                "line",
                "items",
                "line_no",
            ),
            key_row(
                "o2",
                Some("fk_order_item"),
                "orders",
                "sku",
                "items",
                "sku_code",
            ),
            key_row(
                "o1",
                Some("fk_order_customer"),
                "orders",
                "customer",
                "customers",
                "id",
            ),
            key_row("p1", Some("fk_parent"), "parts", "parent_id", "parts", "id"),
        ]);
        assert_eq!(keys.len(), 3);
        assert_eq!(keys[0].name.as_deref(), Some("fk_order_customer"));
        assert_eq!(keys[1].from_columns, vec!["line", "sku"]);
        assert_eq!(keys[1].to_columns, vec!["line_no", "sku_code"]);
        assert_eq!(keys[2].from_table, "parts");
        assert_eq!(keys[2].to_table, "parts");
    }

    #[test]
    fn unnamed_foreign_keys_group_per_constraint() {
        let keys = group_foreign_keys(vec![
            key_row("a:2", None, "a", "y", "b", "id"),
            key_row("a:1", None, "a", "x", "c", "id"),
            key_row("a:2", None, "a", "z", "b", "code"),
        ]);
        assert_eq!(keys.len(), 2);
        assert!(keys.iter().all(|key| key.name.is_none()));
        assert_eq!(keys[0].to_table, "c");
        assert_eq!(keys[0].from_columns, vec!["x"]);
        assert_eq!(keys[1].to_table, "b");
        assert_eq!(keys[1].from_columns, vec!["y", "z"]);
    }

    #[test]
    fn enum_distribution_includes_the_threshold_boundary_only() {
        let rows = [enum_row("paid", "7"), enum_row("new", "3")];
        assert_eq!(enum_distribution(Some(20), 20, &rows).len(), 2);
        assert!(enum_distribution(Some(21), 20, &rows).is_empty());
        assert!(enum_distribution(None, 20, &rows).is_empty());
        assert!(enum_distribution(Some(0), 0, &rows).is_empty());
    }

    #[test]
    fn enum_distribution_refuses_more_groups_than_the_threshold() {
        let rows: Vec<Vec<Option<String>>> = (0..21)
            .map(|index| enum_row(&format!("v{index}"), "1"))
            .collect();
        assert!(enum_distribution(Some(20), 20, &rows).is_empty());
    }

    #[test]
    fn enum_distribution_is_ordered_by_count_then_value() {
        let rows = [
            enum_row("new", "3"),
            enum_row("void", "3"),
            enum_row("paid", "7"),
            enum_row("", "1"),
        ];
        let values = enum_distribution(Some(4), 20, &rows);
        let listed = values
            .iter()
            .map(|value| (value.value.as_str(), value.count))
            .collect::<Vec<_>>();
        assert_eq!(listed, vec![("paid", 7), ("new", 3), ("void", 3), ("", 1)]);
    }

    #[test]
    fn enum_distribution_drops_columns_with_free_text_or_unreadable_rows() {
        let long = "x".repeat(MAX_ENUM_VALUE_CHARS + 1);
        assert!(
            enum_distribution(Some(2), 20, &[enum_row(&long, "1"), enum_row("ok", "1")]).is_empty()
        );
        let exactly = "x".repeat(MAX_ENUM_VALUE_CHARS);
        assert_eq!(
            enum_distribution(Some(1), 20, &[enum_row(&exactly, "1")]).len(),
            1
        );
        assert!(enum_distribution(Some(1), 20, &[vec![Some("ok".to_string()), None]]).is_empty());
        assert!(enum_distribution(
            Some(1),
            20,
            &[vec![Some("ok".to_string()), Some("many".to_string())]]
        )
        .is_empty());
    }

    #[test]
    fn threshold_comes_from_the_request_or_the_default() {
        let mut request = ProfileRequest {
            table: "orders".to_string(),
            columns: Vec::new(),
            low_cardinality_threshold: None,
        };
        assert_eq!(
            low_cardinality_threshold(&request),
            DEFAULT_LOW_CARDINALITY_THRESHOLD
        );
        assert_eq!(DEFAULT_LOW_CARDINALITY_THRESHOLD, 20);
        request.low_cardinality_threshold = Some(5);
        assert_eq!(low_cardinality_threshold(&request), 5);
    }

    #[test]
    fn an_old_catalog_or_profile_deserializes_without_the_new_fields() {
        let catalog: Catalog = serde_json::from_str(r#"{"tables":[]}"#).unwrap();
        assert!(catalog.foreign_keys.constraints.is_empty());
        assert!(catalog.foreign_keys.unavailable_reason.is_none());
        let profile: TableProfile = serde_json::from_str(
            r#"{"table":"orders","columns":[{"column":"status","null_ratio":0.0,"distinct_count":2,"min_value":null,"max_value":null,"masked_common_values":[]}],"unavailable_reason":null}"#,
        )
        .unwrap();
        assert!(profile.columns[0].enum_values.is_empty());
        let request: ProfileRequest =
            serde_json::from_str(r#"{"table":"orders","columns":[]}"#).unwrap();
        assert_eq!(low_cardinality_threshold(&request), 20);
    }
}
