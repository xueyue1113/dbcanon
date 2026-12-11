use std::io;

use thiserror::Error;

use dbcanon_types::DbCanonError;

#[derive(Debug, Error)]
pub enum PatrolError {
    #[error("cannot access {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: io::Error,
    },
    #[error("archive index {path} is not readable: {message}")]
    Index { path: String, message: String },
    #[error("archive entry {0} does not exist")]
    MissingEntry(String),
    #[error("archive entry {0} has no snapshot.json")]
    MissingSnapshot(String),
    #[error("snapshot {path} is not readable: {message}")]
    Snapshot { path: String, message: String },
    #[error("cannot write {path}: {message}")]
    Write { path: String, message: String },
    #[error(
        "archive entry id {0} contains characters outside letters, digits, dash and underscore"
    )]
    InvalidEntryId(String),
}

impl PatrolError {
    pub fn io(path: impl AsRef<std::path::Path>, source: io::Error) -> Self {
        Self::Io {
            path: path.as_ref().display().to_string(),
            source,
        }
    }

    pub fn write(path: impl AsRef<std::path::Path>, message: impl Into<String>) -> Self {
        Self::Write {
            path: path.as_ref().display().to_string(),
            message: message.into(),
        }
    }

    pub fn from_dbcanon(path: impl AsRef<std::path::Path>, error: DbCanonError) -> Self {
        Self::Write {
            path: path.as_ref().display().to_string(),
            message: error.to_string(),
        }
    }
}
