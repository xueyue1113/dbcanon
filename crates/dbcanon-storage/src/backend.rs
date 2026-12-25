use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::config::StorageKind;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("config error: {0}")]
    Config(String),
    #[error("security error: {0}")]
    Security(String),
    #[error("path traversal rejected: {0}")]
    PathTraversal(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("conflict on {path}: local etag={local_etag}, remote etag={remote_etag}")]
    Conflict {
        path: String,
        local_etag: String,
        remote_etag: String,
    },
    #[error("missing credential reference: {0}")]
    MissingCredential(String),
    #[error("unsupported operation: {0}")]
    Unsupported(String),
    #[error("crypto error: {0}")]
    Crypto(String),
    #[error("network error: {0}")]
    Network(String),
    #[error("command error: {0}")]
    Command(String),
    #[error("serialization error: {0}")]
    Serialization(String),
    #[error("lock held on {path} by {holder} until {expires_at_ms}")]
    LockHeld {
        path: String,
        holder: String,
        expires_at_ms: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteEntry {
    pub path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub etag: Option<String>,
    pub modified_at_ms: Option<u64>,
}

#[async_trait]
pub trait StorageBackend: Send + Sync {
    fn kind(&self) -> StorageKind;
    fn mount_id(&self) -> &str;
    async fn list(&self, prefix: &str) -> Result<Vec<RemoteEntry>, StorageError>;
    async fn read(&self, path: &str) -> Result<Vec<u8>, StorageError>;
    async fn write(&self, path: &str, bytes: &[u8]) -> Result<String, StorageError>;
    async fn stat(&self, path: &str) -> Result<RemoteEntry, StorageError>;
    async fn delete(&self, path: &str) -> Result<(), StorageError>;
    async fn etag(&self, path: &str) -> Result<Option<String>, StorageError>;
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn normalize_logical_path(path: &str) -> Result<String, StorageError> {
    if path.contains('\0') {
        return Err(StorageError::PathTraversal(path.to_string()));
    }
    let replaced = path.replace('\\', "/");
    if replaced.starts_with('/') {
        return Err(StorageError::PathTraversal(path.to_string()));
    }
    if replaced.len() >= 2
        && replaced.as_bytes()[1] == b':'
        && replaced.as_bytes()[0].is_ascii_alphabetic()
    {
        return Err(StorageError::PathTraversal(path.to_string()));
    }
    let mut parts = Vec::new();
    for segment in replaced.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            return Err(StorageError::PathTraversal(path.to_string()));
        }
        parts.push(segment);
    }
    Ok(parts.join("/"))
}

pub fn unix_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
