pub mod active_gov;
pub mod annotations;
pub mod assets;
pub mod changeset;
pub mod connection;
pub mod digest;
pub mod enterprise_gov;
pub mod export;
pub mod governance;
pub mod schema;
pub mod semantic;
pub mod standards;
pub mod time;
pub use export::{AgentTarget, ExportLang};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DriverKind {
    Sqlite,
    Mysql,
    Postgres,
    Doris,
    StarRocks,
    ClickHouse,
    Mssql,
}

impl DriverKind {
    pub const ALL: &'static [Self] = &[
        Self::Sqlite,
        Self::Mysql,
        Self::Postgres,
        Self::Doris,
        Self::StarRocks,
        Self::ClickHouse,
        Self::Mssql,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Mysql => "mysql",
            Self::Postgres => "postgres",
            Self::Doris => "doris",
            Self::StarRocks => "starrocks",
            Self::ClickHouse => "clickhouse",
            Self::Mssql => "mssql",
        }
    }

    pub fn parse(value: &str) -> Result<Self, DbCanonError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "sqlite" | "sqlite3" => Ok(Self::Sqlite),
            "mysql" | "mariadb" | "tidb" | "oceanbase" | "polardb" | "aurora-mysql" => {
                Ok(Self::Mysql)
            }
            "postgres" | "postgresql" | "pg" | "opengauss" | "gaussdb" | "greenplum"
            | "cockroachdb" | "redshift" => Ok(Self::Postgres),
            "doris" | "apache-doris" | "apache_doris" | "apachedoris" => Ok(Self::Doris),
            "starrocks" | "star-rocks" | "star_rocks" => Ok(Self::StarRocks),
            "clickhouse" | "ch" => Ok(Self::ClickHouse),
            "mssql" | "sqlserver" | "sql-server" | "sql_server" | "tsql" | "azuresql" => {
                Ok(Self::Mssql)
            }
            other => Err(DbCanonError::Unsupported(format!(
                "unsupported database type: {other}; expected one of {}",
                Self::ALL
                    .iter()
                    .map(|kind| kind.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))),
        }
    }

    pub fn default_port(self) -> Option<u16> {
        match self {
            Self::Sqlite => None,
            Self::Mysql => Some(3306),
            Self::Postgres => Some(5432),
            Self::Doris => Some(9030),
            Self::StarRocks => Some(9030),
            Self::ClickHouse => Some(8123),
            Self::Mssql => Some(1433),
        }
    }

    pub fn wire_family(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite-file",
            Self::Mysql => "mysql-wire",
            Self::Postgres => "postgres-wire",
            Self::Doris => "doris-mysql-wire",
            Self::StarRocks => "starrocks-mysql-wire",
            Self::ClickHouse => "clickhouse-http",
            Self::Mssql => "mssql-tds",
        }
    }

    pub fn compatible_engines(self) -> &'static [&'static str] {
        match self {
            Self::Sqlite => &["sqlite"],
            Self::Mysql => &["mysql", "mariadb", "tidb", "oceanbase", "polardb"],
            Self::Postgres => &[
                "postgres",
                "opengauss",
                "gaussdb",
                "greenplum",
                "cockroachdb",
                "redshift",
            ],
            Self::Doris => &["doris"],
            Self::StarRocks => &["starrocks"],
            Self::ClickHouse => &["clickhouse"],
            Self::Mssql => &["mssql", "sqlserver", "azuresql"],
        }
    }
}

impl std::str::FromStr for DriverKind {
    type Err = DbCanonError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl std::fmt::Display for DriverKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AssetStatus {
    Confirmed,
    Inferred,
    Conflict,
    Pending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceKind {
    DatabaseRoutine,
    SqlFile,
    FutureAdapter,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnRef {
    pub table: String,
    pub column: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub kind: String,
    pub summary: String,
    pub source: Option<String>,
    pub score: Option<f32>,
    pub data_verified: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Concept {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub entity: Option<String>,
    pub definition: Option<String>,
    pub aliases: Vec<String>,
    pub status: AssetStatus,
    pub confidence: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FieldDraftState {
    pub state: String,
    pub rule: String,
    pub comment: Option<String>,
    pub prefill: bool,
    pub needs_translation: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldMapping {
    pub field: ColumnRef,
    pub concept_id: Option<String>,
    pub status: AssetStatus,
    pub confidence: Option<f32>,
    pub evidence: Vec<Evidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<FieldDraftState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Metric {
    pub id: String,
    pub name: String,
    pub definition: Option<String>,
    pub expression: String,
    pub sources: Vec<String>,
    pub status: AssetStatus,
    pub confidence: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Issue {
    pub id: String,
    pub kind: String,
    pub severity: String,
    pub evidence: Vec<Evidence>,
    pub status: AssetStatus,
    pub source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SqlDocument {
    pub source_kind: SourceKind,
    pub source_name: String,
    pub relative_path: Option<String>,
    pub dialect: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionConfig {
    pub name: String,
    pub db_type: DriverKind,
    #[serde(default)]
    pub database: Option<String>,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub username: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnMeta {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub comment: Option<String>,
    #[serde(default)]
    pub primary_key: bool,
    #[serde(default)]
    pub unique: bool,
    #[serde(default)]
    pub comment_source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableMeta {
    pub name: String,
    pub kind: String,
    pub comment: Option<String>,
    pub columns: Vec<ColumnMeta>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Catalog {
    pub tables: Vec<TableMeta>,
    #[serde(default)]
    pub foreign_keys: ForeignKeys,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForeignKey {
    pub name: Option<String>,
    pub from_table: String,
    pub from_columns: Vec<String>,
    pub to_table: String,
    pub to_columns: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ForeignKeys {
    #[serde(default)]
    pub constraints: Vec<ForeignKey>,
    #[serde(default)]
    pub unavailable_reason: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Routine {
    pub name: String,
    pub kind: String,
    pub sql: Option<String>,
    pub unavailable_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileRequest {
    pub table: String,
    pub columns: Vec<String>,
    #[serde(default)]
    pub low_cardinality_threshold: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnProfile {
    pub column: String,
    pub null_ratio: Option<f64>,
    pub distinct_count: Option<u64>,
    pub min_value: Option<String>,
    pub max_value: Option<String>,
    pub masked_common_values: Vec<String>,
    #[serde(default)]
    pub enum_values: Vec<EnumValue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnumValue {
    pub value: String,
    pub count: u64,
}

pub const DEFAULT_LOW_CARDINALITY_THRESHOLD: u32 = 20;
pub const MAX_ENUM_VALUE_CHARS: usize = 64;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct TableProfile {
    pub table: String,
    pub columns: Vec<ColumnProfile>,
    pub unavailable_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionStatus {
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryLimits {
    pub max_rows: u32,
    pub timeout_seconds: u32,
    pub max_result_bytes: u64,
}

impl Default for QueryLimits {
    fn default() -> Self {
        Self {
            max_rows: 1000,
            timeout_seconds: 10,
            max_result_bytes: 2 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct QueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum CellValue {
    Null,
    Text { value: String },
    Number { value: String },
    Boolean { value: bool },
    Binary { value: String },
}

impl CellValue {
    pub fn text(value: impl Into<String>) -> Self {
        Self::Text {
            value: value.into(),
        }
    }

    pub fn number(value: impl Into<String>) -> Self {
        Self::Number {
            value: value.into(),
        }
    }

    pub fn integer(value: i64) -> Self {
        Self::Number {
            value: value.to_string(),
        }
    }

    pub fn real(value: f64) -> Self {
        Self::Number {
            value: format_real(value),
        }
    }

    pub fn boolean(value: bool) -> Self {
        Self::Boolean { value }
    }

    pub fn binary(bytes: &[u8]) -> Self {
        Self::Binary {
            value: base64_encode(bytes),
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    pub fn data_type_hint(&self) -> &'static str {
        match self {
            Self::Null => "",
            Self::Text { .. } => "TEXT",
            Self::Number { .. } => "NUMBER",
            Self::Boolean { .. } => "BOOLEAN",
            Self::Binary { .. } => "BINARY",
        }
    }

    pub fn to_plain_text(&self) -> String {
        match self {
            Self::Null => String::new(),
            Self::Text { value } | Self::Number { value } | Self::Binary { value } => value.clone(),
            Self::Boolean { value } => value.to_string(),
        }
    }

    pub fn to_display_text(&self) -> String {
        match self {
            Self::Null => "NULL".to_string(),
            other => other.to_plain_text(),
        }
    }

    pub fn byte_len(&self) -> usize {
        match self {
            Self::Null => 0,
            Self::Text { value } | Self::Number { value } | Self::Binary { value } => value.len(),
            Self::Boolean { .. } => 1,
        }
    }
}

fn format_real(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{value:.1}")
    } else {
        value.to_string()
    }
}

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        out.push(BASE64_ALPHABET[(first >> 2) as usize] as char);
        out.push(BASE64_ALPHABET[(((first & 0b11) << 4) | (second >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(BASE64_ALPHABET[(((second & 0b1111) << 2) | (third >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(BASE64_ALPHABET[(third & 0b111111) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TruncationReason {
    #[default]
    None,
    MaxRows,
    MaxBytes,
    Timeout,
}

impl TruncationReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::MaxRows => "max_rows",
            Self::MaxBytes => "max_bytes",
            Self::Timeout => "timeout",
        }
    }

    pub fn is_truncated(self) -> bool {
        !matches!(self, Self::None)
    }

    pub fn has_more(self) -> bool {
        matches!(self, Self::MaxRows | Self::MaxBytes)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryColumn {
    pub name: String,
    pub data_type: String,
}

impl QueryColumn {
    pub fn new(name: impl Into<String>, data_type: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            data_type: data_type.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct QueryResultView {
    #[serde(default)]
    pub columns: Vec<QueryColumn>,
    #[serde(default)]
    pub rows: Vec<Vec<CellValue>>,
    #[serde(default)]
    pub truncation: TruncationReason,
    #[serde(default)]
    pub elapsed_ms: u64,
    #[serde(default)]
    pub has_more: bool,
}

impl QueryResultView {
    pub fn new(columns: Vec<QueryColumn>) -> Self {
        Self {
            columns,
            ..Self::default()
        }
    }

    pub fn from_legacy(result: QueryResult) -> Self {
        let truncated = result.truncated;
        let columns = result
            .columns
            .into_iter()
            .map(|name| QueryColumn::new(name, "UNKNOWN"))
            .collect();
        let rows = result
            .rows
            .into_iter()
            .map(|row| row.into_iter().map(CellValue::text).collect())
            .collect();
        let mut view = Self {
            columns,
            rows,
            ..Self::default()
        };
        if truncated {
            view.truncation = TruncationReason::MaxRows;
            view.has_more = true;
        }
        view
    }

    pub fn into_legacy(self) -> QueryResult {
        QueryResult {
            columns: self.columns.into_iter().map(|column| column.name).collect(),
            rows: self
                .rows
                .into_iter()
                .map(|row| row.into_iter().map(|cell| cell.to_plain_text()).collect())
                .collect(),
            truncated: self.truncation.is_truncated(),
        }
    }
}

#[derive(Debug, Error)]
pub enum DbCanonError {
    #[error("not implemented: {0}")]
    NotImplemented(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("unsupported: {0}")]
    Unsupported(String),
    #[error("parse error: {0}")]
    Parse(String),
    #[error("database error: {0}")]
    Database(String),
    #[error("io error: {0}")]
    Io(String),
    #[error("cancelled: {0}")]
    Cancelled(String),
}

pub type GovError = DbCanonError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionTarget {
    pub config: ConnectionConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverInfo {
    pub kind: DriverKind,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub default_port: Option<u16>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ScanSnapshot {
    pub catalog: Catalog,
    pub routines: Vec<Routine>,
    pub profiles: Vec<TableProfile>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn driver_kind_round_trips_through_stable_names() {
        for kind in DriverKind::ALL {
            assert_eq!(kind.as_str().parse::<DriverKind>().unwrap(), *kind);
            assert_eq!(DriverKind::parse(kind.as_str()).unwrap(), *kind);
        }
        assert_eq!(
            " SQLite3 ".parse::<DriverKind>().unwrap(),
            DriverKind::Sqlite
        );
        assert_eq!("mariadb".parse::<DriverKind>().unwrap(), DriverKind::Mysql);
        assert_eq!("pg".parse::<DriverKind>().unwrap(), DriverKind::Postgres);
        assert_eq!(
            "postgresql".parse::<DriverKind>().unwrap(),
            DriverKind::Postgres
        );
        assert_eq!("Doris".parse::<DriverKind>().unwrap(), DriverKind::Doris);
        assert_eq!(
            "starrocks".parse::<DriverKind>().unwrap(),
            DriverKind::StarRocks
        );
        assert_eq!(
            "star-rocks".parse::<DriverKind>().unwrap(),
            DriverKind::StarRocks
        );
        assert_eq!(
            "star_rocks".parse::<DriverKind>().unwrap(),
            DriverKind::StarRocks
        );
        assert_eq!("mssql".parse::<DriverKind>().unwrap(), DriverKind::Mssql);
        assert_eq!(
            "sqlserver".parse::<DriverKind>().unwrap(),
            DriverKind::Mssql
        );
        assert_eq!(
            "sql-server".parse::<DriverKind>().unwrap(),
            DriverKind::Mssql
        );
        assert_eq!(
            "sql_server".parse::<DriverKind>().unwrap(),
            DriverKind::Mssql
        );
        assert_eq!("tsql".parse::<DriverKind>().unwrap(), DriverKind::Mssql);
        assert_eq!("azuresql".parse::<DriverKind>().unwrap(), DriverKind::Mssql);
        assert!("oracle".parse::<DriverKind>().is_err());
    }

    #[test]
    fn driver_kind_serializes_as_the_stable_name() {
        assert_eq!(
            serde_json::to_string(&DriverKind::Doris).unwrap(),
            "\"doris\""
        );
        assert_eq!(
            serde_json::to_string(&DriverKind::StarRocks).unwrap(),
            "\"starrocks\""
        );
        assert_eq!(
            serde_json::to_string(&DriverKind::Mssql).unwrap(),
            "\"mssql\""
        );
        assert_eq!(
            serde_json::to_string(&DriverKind::Postgres).unwrap(),
            "\"postgres\""
        );
        assert_eq!(
            serde_json::to_string(&DriverKind::Sqlite).unwrap(),
            "\"sqlite\""
        );
        let parsed: DriverKind = serde_json::from_str("\"sqlite\"").unwrap();
        assert_eq!(parsed, DriverKind::Sqlite);
    }

    #[test]
    fn driver_kind_carries_the_catalog_default_port() {
        assert_eq!(DriverKind::Sqlite.default_port(), None);
        assert_eq!(DriverKind::Mysql.default_port(), Some(3306));
        assert_eq!(DriverKind::Postgres.default_port(), Some(5432));
        assert_eq!(DriverKind::Doris.default_port(), Some(9030));
        assert_eq!(DriverKind::StarRocks.default_port(), Some(9030));
        assert_eq!(DriverKind::Mssql.default_port(), Some(1433));
        assert_eq!(DriverKind::StarRocks.wire_family(), "starrocks-mysql-wire");
        assert_eq!(DriverKind::Mssql.wire_family(), "mssql-tds");
        assert_eq!(DriverKind::Doris.compatible_engines(), &["doris"]);
        assert_eq!(DriverKind::StarRocks.compatible_engines(), &["starrocks"]);
        assert_eq!(
            DriverKind::Mssql.compatible_engines(),
            &["mssql", "sqlserver", "azuresql"]
        );
    }

    #[test]
    fn connection_config_requires_an_explicit_db_type() {
        let legacy = r#"{"name":"warehouse","database":"sales","host":"fe.internal","port":9030,"username":"reader"}"#;
        assert!(
            serde_json::from_str::<ConnectionConfig>(legacy).is_err(),
            "a config without db_type must not fall back to a guessed driver"
        );
        let explicit = r#"{"name":"warehouse","db_type":"doris","database":"sales","host":"fe.internal","port":9030,"username":"reader"}"#;
        let config: ConnectionConfig = serde_json::from_str(explicit).unwrap();
        assert_eq!(config.db_type, DriverKind::Doris);
        assert_eq!(config.port, Some(9030));
    }

    #[test]
    fn driver_info_round_trips_with_the_default_port() {
        let info = DriverInfo {
            kind: DriverKind::Doris,
            name: "doris".to_string(),
            description: "read-only".to_string(),
            default_port: DriverKind::Doris.default_port(),
        };
        let text = serde_json::to_string(&info).unwrap();
        assert_eq!(serde_json::from_str::<DriverInfo>(&text).unwrap(), info);
    }

    #[test]
    fn cell_value_serializes_as_the_tagged_frontend_shape() {
        assert_eq!(
            serde_json::to_string(&CellValue::Null).unwrap(),
            r#"{"kind":"null"}"#
        );
        assert_eq!(
            serde_json::to_string(&CellValue::text("x")).unwrap(),
            r#"{"kind":"text","value":"x"}"#
        );
        assert_eq!(
            serde_json::to_string(&CellValue::integer(42)).unwrap(),
            r#"{"kind":"number","value":"42"}"#
        );
        assert_eq!(
            serde_json::to_string(&CellValue::boolean(true)).unwrap(),
            r#"{"kind":"boolean","value":true}"#
        );
        assert_eq!(
            serde_json::to_string(&CellValue::binary(b"a")).unwrap(),
            r#"{"kind":"binary","value":"YQ=="}"#
        );
    }

    #[test]
    fn null_and_empty_string_are_never_collapsed() {
        let null = CellValue::Null;
        let empty = CellValue::text("");
        assert_ne!(null, empty);
        assert!(null.is_null());
        assert!(!empty.is_null());
        assert_eq!(null.to_plain_text(), "");
        assert_eq!(empty.to_plain_text(), "");
        assert_eq!(null.to_display_text(), "NULL");
        assert_eq!(empty.to_display_text(), "");
        let decoded: CellValue = serde_json::from_str(r#"{"kind":"null"}"#).unwrap();
        assert!(decoded.is_null());
        let decoded: CellValue = serde_json::from_str(r#"{"kind":"text","value":""}"#).unwrap();
        assert_eq!(decoded, empty);
    }

    #[test]
    fn numbers_keep_their_exact_decimal_text() {
        assert_eq!(CellValue::integer(-7).to_plain_text(), "-7");
        assert_eq!(CellValue::real(1234.5).to_plain_text(), "1234.5");
        assert_eq!(CellValue::real(2.0).to_plain_text(), "2.0");
        assert_eq!(
            CellValue::number("123456789012345678901234567890").to_plain_text(),
            "123456789012345678901234567890"
        );
    }

    #[test]
    fn base64_encoding_matches_known_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"a"), "YQ==");
        assert_eq!(base64_encode(b"ab"), "YWI=");
        assert_eq!(base64_encode(b"abc"), "YWJj");
        assert_eq!(base64_encode(&[0xff, 0x00]), "/wA=");
        assert_eq!(base64_encode(b"another"), "YW5vdGhlcg==");
    }

    #[test]
    fn truncation_reason_uses_the_frontend_names() {
        assert_eq!(
            serde_json::to_string(&TruncationReason::None).unwrap(),
            r#""none""#
        );
        assert_eq!(
            serde_json::to_string(&TruncationReason::MaxRows).unwrap(),
            r#""max_rows""#
        );
        assert_eq!(
            serde_json::to_string(&TruncationReason::MaxBytes).unwrap(),
            r#""max_bytes""#
        );
        assert_eq!(
            serde_json::to_string(&TruncationReason::Timeout).unwrap(),
            r#""timeout""#
        );
        assert!(!TruncationReason::None.is_truncated());
        assert!(TruncationReason::MaxRows.has_more());
        assert!(!TruncationReason::Timeout.has_more());
    }

    #[test]
    fn result_view_round_trips_through_json_and_legacy_rows() {
        let view = QueryResultView {
            columns: vec![
                QueryColumn::new("id", "INTEGER"),
                QueryColumn::new("note", "TEXT"),
            ],
            rows: vec![vec![CellValue::integer(1), CellValue::Null]],
            truncation: TruncationReason::MaxRows,
            elapsed_ms: 12,
            has_more: true,
        };
        let text = serde_json::to_string(&view).unwrap();
        assert!(text.contains(r#""truncation":"max_rows""#), "{text}");
        assert_eq!(
            serde_json::from_str::<QueryResultView>(&text).unwrap(),
            view
        );
        let legacy = view.clone().into_legacy();
        assert_eq!(legacy.columns, vec!["id".to_string(), "note".to_string()]);
        assert_eq!(legacy.rows, vec![vec!["1".to_string(), String::new()]]);
        assert!(legacy.truncated);
        assert_eq!(
            QueryResultView::from_legacy(legacy).truncation,
            TruncationReason::MaxRows
        );
    }

    #[test]
    fn cancelled_error_is_distinct_from_a_database_error() {
        let cancelled = DbCanonError::Cancelled("stopped".to_string());
        assert_eq!(cancelled.to_string(), "cancelled: stopped");
        assert!(!matches!(cancelled, DbCanonError::Database(_)));
    }
}
