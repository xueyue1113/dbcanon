use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use gov_types::GovError;

use crate::dto::{QueryAuditEntry, QueryHistoryListResult};

pub const HISTORY_FILE_ENV: &str = "GOV_QUERY_HISTORY_FILE";
pub const HISTORY_FILE_NAME: &str = "query-history.jsonl";
pub const MIN_HISTORY_LIMIT: u32 = 1;
pub const MAX_HISTORY_LIMIT: u32 = 500;

pub trait QueryHistoryStore: Send + Sync {
    fn append(&self, entry: &QueryAuditEntry) -> Result<(), GovError>;

    fn list(&self, limit: u32, cursor: Option<&str>) -> Result<QueryHistoryListResult, GovError>;

    fn location(&self) -> Option<&Path> {
        None
    }
}

pub struct FileQueryHistoryStore {
    path: PathBuf,
}

impl FileQueryHistoryStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn from_env() -> Self {
        match std::env::var_os(HISTORY_FILE_ENV) {
            Some(value) if !value.is_empty() => Self::new(PathBuf::from(value)),
            _ => Self::new(default_history_path()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn read_entries(&self) -> Result<Vec<QueryAuditEntry>, GovError> {
        if !self.path.is_file() {
            return Ok(Vec::new());
        }
        let text = fs::read_to_string(&self.path).map_err(|error| {
            GovError::Io(format!(
                "cannot read query history {}: {error}",
                self.path.display()
            ))
        })?;
        let mut entries: Vec<QueryAuditEntry> = text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .filter_map(|line| serde_json::from_str::<QueryAuditEntry>(line).ok())
            .collect();
        entries.reverse();
        Ok(entries)
    }
}

impl QueryHistoryStore for FileQueryHistoryStore {
    fn append(&self, entry: &QueryAuditEntry) -> Result<(), GovError> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|error| {
                    GovError::Io(format!(
                        "cannot create query history directory {}: {error}",
                        parent.display()
                    ))
                })?;
            }
        }
        let mut line = serde_json::to_string(entry).map_err(|error| {
            GovError::Parse(format!("query history serialization failed: {error}"))
        })?;
        line.push('\n');
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|error| {
                GovError::Io(format!(
                    "cannot open query history {}: {error}",
                    self.path.display()
                ))
            })?;
        file.write_all(line.as_bytes()).map_err(|error| {
            GovError::Io(format!(
                "cannot append query history {}: {error}",
                self.path.display()
            ))
        })
    }

    fn list(&self, limit: u32, cursor: Option<&str>) -> Result<QueryHistoryListResult, GovError> {
        let entries = self.read_entries()?;
        Ok(page_of(entries, limit, cursor))
    }

    fn location(&self) -> Option<&Path> {
        Some(&self.path)
    }
}

pub fn page_of(
    entries: Vec<QueryAuditEntry>,
    limit: u32,
    cursor: Option<&str>,
) -> QueryHistoryListResult {
    let limit = limit.clamp(MIN_HISTORY_LIMIT, MAX_HISTORY_LIMIT) as usize;
    let start = cursor
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0)
        .min(entries.len());
    let end = start.saturating_add(limit).min(entries.len());
    let next_cursor = if end < entries.len() {
        Some(end.to_string())
    } else {
        None
    };
    QueryHistoryListResult {
        entries: entries[start..end].to_vec(),
        next_cursor,
    }
}

pub fn default_history_path() -> PathBuf {
    if let Some(base) = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_DATA_HOME").map(PathBuf::from))
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"))
        })
    {
        return base.join("gov").join(HISTORY_FILE_NAME);
    }
    PathBuf::from(".gov").join(HISTORY_FILE_NAME)
}
