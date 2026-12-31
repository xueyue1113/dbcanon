use dbcanon_types::{
    ConnectionConfig, ConnectionTarget as DriverTarget, DbCanonError, DriverKind, QueryLimits,
};
use serde::{Deserialize, Serialize};

pub use dbcanon_types::{CellValue, QueryColumn, QueryResultView, TruncationReason};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum QuerySource {
    #[default]
    Adhoc,
    SavedSql,
    SemanticCheck,
}

impl QuerySource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Adhoc => "adhoc",
            Self::SavedSql => "saved_sql",
            Self::SemanticCheck => "semantic_check",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionTarget {
    pub db_type: String,
    #[serde(default)]
    pub connection_name: String,
    #[serde(default)]
    pub connection_id: Option<String>,
    #[serde(default)]
    pub database: Option<String>,
    #[serde(default)]
    pub sqlite_path: Option<String>,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub username: Option<String>,
}

impl ConnectionTarget {
    pub fn driver_kind(&self) -> Result<DriverKind, DbCanonError> {
        DriverKind::parse(&self.db_type)
    }

    pub fn connection_label(&self, kind: DriverKind) -> String {
        let name = self.connection_name.trim();
        if name.is_empty() {
            kind.as_str().to_string()
        } else {
            name.to_string()
        }
    }

    pub fn to_driver_target(&self, kind: DriverKind) -> Result<DriverTarget, DbCanonError> {
        let name = self.connection_label(kind);
        let config = match kind {
            DriverKind::Sqlite => ConnectionConfig {
                name,
                db_type: kind,
                database: Some(self.sqlite_database()?),
                host: None,
                port: None,
                username: None,
            },
            DriverKind::Mysql
            | DriverKind::Postgres
            | DriverKind::Doris
            | DriverKind::StarRocks
            | DriverKind::ClickHouse
            | DriverKind::Mssql => ConnectionConfig {
                name,
                db_type: kind,
                database: Some(required_text(self.database.as_deref(), "database")?),
                host: Some(required_text(self.host.as_deref(), "host")?),
                port: self.port,
                username: Some(required_text(self.username.as_deref(), "username")?),
            },
        };
        Ok(DriverTarget { config })
    }

    fn sqlite_database(&self) -> Result<String, DbCanonError> {
        let path = self
            .sqlite_path
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .or_else(|| {
                self.database
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
            });
        match path {
            Some(path) => Ok(path.to_string()),
            None => Err(DbCanonError::InvalidInput(
                "sqlite_path is required for a sqlite target".to_string(),
            )),
        }
    }
}

fn required_text(value: Option<&str>, field: &str) -> Result<String, DbCanonError> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => Ok(value.to_string()),
        None => Err(DbCanonError::InvalidInput(format!(
            "{field} is required for a target of this database type"
        ))),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryExecuteInput {
    pub execution_id: String,
    pub target: ConnectionTarget,
    pub sql: String,
    #[serde(default)]
    pub limits: QueryLimits,
    #[serde(default)]
    pub source: QuerySource,
    #[serde(default)]
    pub project_root: Option<String>,
    #[serde(default)]
    pub sql_file: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryCancelInput {
    pub execution_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryCancelResult {
    pub requested: bool,
    pub terminal: bool,
    pub database_terminal: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueryStatus {
    Succeeded,
    Failed,
    Cancelled,
}

impl QueryStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryError {
    pub kind: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

impl QueryError {
    pub fn new(kind: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            message: message.into(),
            code: None,
            suggestion: None,
        }
    }

    pub fn with_reason(mut self, reason: &dbcanon_sql::UnsafeQueryReason) -> Self {
        self.code = reason.code.clone();
        self.suggestion = reason.suggestion.clone();
        self
    }
}

pub mod error_kind {
    pub const VALIDATION: &str = "validation";
    pub const INVALID_INPUT: &str = "invalid_input";
    pub const UNSUPPORTED: &str = "unsupported";
    pub const TIMEOUT: &str = "timeout";
    pub const CANCELLED: &str = "cancelled";
    pub const DATABASE: &str = "database";
    pub const IO: &str = "io";
    pub const NOT_FOUND: &str = "not_found";
    pub const PARSE: &str = "parse";
    pub const INTERNAL: &str = "internal";
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueryAuditEntry {
    pub id: String,
    pub executed_at: String,
    pub execution_id: String,
    pub db_type: String,
    pub connection_name: String,
    pub database: Option<String>,
    pub sql: String,
    pub sql_digest: String,
    pub source: QuerySource,
    pub success: bool,
    pub error_kind: Option<String>,
    pub rows_returned: u64,
    pub truncation: Option<TruncationReason>,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueryOutcome {
    pub execution_id: String,
    pub status: QueryStatus,
    #[serde(default)]
    pub result: Option<QueryResultView>,
    #[serde(default)]
    pub error: Option<QueryError>,
    pub audit: QueryAuditEntry,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryHistoryListInput {
    pub limit: u32,
    #[serde(default)]
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueryHistoryListResult {
    pub entries: Vec<QueryAuditEntry>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSqlListInput {
    pub project_root: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSqlOpenInput {
    pub project_root: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSqlSaveInput {
    pub project_root: String,
    pub target: ConnectionTarget,
    #[serde(default)]
    pub path: Option<String>,
    pub sql: String,
    pub include_in_governance: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSqlEntry {
    pub path: String,
    pub title: String,
    pub updated_at: String,
    pub target: ConnectionTarget,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSqlOpenResult {
    pub path: String,
    pub title: String,
    pub sql: String,
    pub target: ConnectionTarget,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSqlSaveResult {
    pub path: String,
}
