pub mod digest;
pub mod dto;
pub mod executor;
pub mod history;
pub mod saved;
pub mod service;

#[cfg(test)]
#[allow(dead_code)]
mod test_support;

pub use digest::{iso8601_utc, normalize_sql, sha256_hex, sql_digest};
pub use dto::{
    error_kind, CellValue, ConnectionTarget, QueryAuditEntry, QueryCancelInput, QueryCancelResult,
    QueryColumn, QueryError, QueryExecuteInput, QueryHistoryListInput, QueryHistoryListResult,
    QueryOutcome, QueryResultView, QuerySource, QueryStatus, SavedSqlEntry, SavedSqlListInput,
    SavedSqlOpenInput, SavedSqlOpenResult, SavedSqlSaveInput, SavedSqlSaveResult, TruncationReason,
};
pub use executor::{DriverQueryExecutor, QueryExecutor};
pub use history::{
    default_history_path, page_of, FileQueryHistoryStore, QueryHistoryStore, HISTORY_FILE_ENV,
    HISTORY_FILE_NAME, LEGACY_HISTORY_FILE_ENV,
};
pub use saved::{
    SavedSqlSaveOutcome, SavedSqlStore, CONNECTION_FILE, QUERIES_DIR, SAVED_METADATA_DIR,
};
pub use service::{kind_of, QueryService};
