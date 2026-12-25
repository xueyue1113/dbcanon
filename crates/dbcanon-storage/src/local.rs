use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::backend::{
    normalize_logical_path, sha256_hex, RemoteEntry, StorageBackend, StorageError,
};
use crate::config::StorageKind;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalLock {
    pub path: String,
    pub holder: String,
    pub acquired_at_ms: u64,
    pub expires_at_ms: u64,
    pub ttl_ms: u64,
}

#[derive(Debug, Clone)]
pub struct LocalFsBackend {
    mount_id: String,
    root: PathBuf,
    readonly: bool,
}

impl LocalFsBackend {
    pub fn new(mount_id: impl Into<String>, root: impl AsRef<Path>) -> Result<Self, StorageError> {
        let root_path = root.as_ref().to_path_buf();
        fs::create_dir_all(&root_path)?;
        let canonical = fs::canonicalize(&root_path)?;
        Ok(Self {
            mount_id: mount_id.into(),
            root: canonical,
            readonly: false,
        })
    }

    pub fn with_readonly(mut self, readonly: bool) -> Self {
        self.readonly = readonly;
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn resolve_safe_path(&self, logical_path: &str) -> Result<PathBuf, StorageError> {
        let normalized = normalize_logical_path(logical_path)?;
        let mut target = self.root.clone();
        if !normalized.is_empty() {
            for part in normalized.split('/') {
                target.push(part);
            }
        }
        let mut existing_ancestor = target.clone();
        let mut suffix: Vec<String> = Vec::new();
        while !existing_ancestor.exists() {
            let name = existing_ancestor
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or_else(|| StorageError::PathTraversal(logical_path.to_string()))?;
            suffix.push(name.to_string());
            if !existing_ancestor.pop() {
                return Err(StorageError::PathTraversal(logical_path.to_string()));
            }
        }
        let canonical_ancestor = fs::canonicalize(&existing_ancestor)?;
        if !canonical_ancestor.starts_with(&self.root) {
            return Err(StorageError::PathTraversal(logical_path.to_string()));
        }
        let mut checked = canonical_ancestor;
        for part in suffix.into_iter().rev() {
            let p = Path::new(&part);
            for comp in p.components() {
                match comp {
                    Component::Normal(s) => checked.push(s),
                    _ => return Err(StorageError::PathTraversal(logical_path.to_string())),
                }
            }
        }
        if !checked.starts_with(&self.root) {
            return Err(StorageError::PathTraversal(logical_path.to_string()));
        }
        Ok(checked)
    }

    pub fn atomic_write_file(
        &self,
        logical_path: &str,
        bytes: &[u8],
    ) -> Result<String, StorageError> {
        if self.readonly {
            return Err(StorageError::Unsupported(format!(
                "mount '{}' is readonly",
                self.mount_id
            )));
        }
        let target = self.resolve_safe_path(logical_path)?;
        if target == self.root {
            return Err(StorageError::PathTraversal(logical_path.to_string()));
        }
        let parent = target
            .parent()
            .ok_or_else(|| StorageError::PathTraversal(logical_path.to_string()))?;
        fs::create_dir_all(parent)?;
        let nanos = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let file_name = target
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("blob");
        let tmp_path = parent.join(format!(".{file_name}.tmp-{}-{nanos}", std::process::id()));
        {
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&tmp_path)?;
            file.write_all(bytes)?;
            file.sync_all()?;
        }
        if let Err(err) = fs::rename(&tmp_path, &target) {
            let _ = fs::remove_file(&tmp_path);
            return Err(StorageError::Io(err));
        }
        Ok(sha256_hex(bytes))
    }

    fn lock_logical_path(logical_path: &str) -> Result<String, StorageError> {
        let norm = normalize_logical_path(logical_path)?;
        if norm.is_empty() {
            return Err(StorageError::PathTraversal(logical_path.to_string()));
        }
        Ok(format!("{norm}.lock"))
    }

    pub fn acquire_lock(
        &self,
        logical_path: &str,
        holder: &str,
        ttl_ms: u64,
        now_ms: u64,
    ) -> Result<LocalLock, StorageError> {
        let lock_rel = Self::lock_logical_path(logical_path)?;
        let lock_path = self.resolve_safe_path(&lock_rel)?;
        if lock_path.exists() {
            let raw = fs::read_to_string(&lock_path)?;
            if let Ok(existing) = serde_json::from_str::<LocalLock>(&raw) {
                if existing.expires_at_ms > now_ms && existing.holder != holder {
                    return Err(StorageError::LockHeld {
                        path: logical_path.to_string(),
                        holder: existing.holder,
                        expires_at_ms: existing.expires_at_ms,
                    });
                }
            }
        }
        let lock = LocalLock {
            path: normalize_logical_path(logical_path)?,
            holder: holder.to_string(),
            acquired_at_ms: now_ms,
            expires_at_ms: now_ms.saturating_add(ttl_ms),
            ttl_ms,
        };
        let payload = serde_json::to_vec_pretty(&lock)
            .map_err(|e| StorageError::Serialization(e.to_string()))?;
        self.atomic_write_file(&lock_rel, &payload)?;
        Ok(lock)
    }

    pub fn release_lock(&self, logical_path: &str, holder: &str) -> Result<(), StorageError> {
        let lock_rel = Self::lock_logical_path(logical_path)?;
        let lock_path = self.resolve_safe_path(&lock_rel)?;
        if !lock_path.exists() {
            return Ok(());
        }
        let raw = fs::read_to_string(&lock_path)?;
        if let Ok(existing) = serde_json::from_str::<LocalLock>(&raw) {
            if existing.holder != holder {
                return Err(StorageError::LockHeld {
                    path: logical_path.to_string(),
                    holder: existing.holder,
                    expires_at_ms: existing.expires_at_ms,
                });
            }
        }
        fs::remove_file(&lock_path)?;
        Ok(())
    }
}

fn modified_ms(meta: &fs::Metadata) -> Option<u64> {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
}

#[async_trait]
impl StorageBackend for LocalFsBackend {
    fn kind(&self) -> StorageKind {
        StorageKind::Local
    }

    fn mount_id(&self) -> &str {
        &self.mount_id
    }

    async fn list(&self, prefix: &str) -> Result<Vec<RemoteEntry>, StorageError> {
        let base = self.resolve_safe_path(prefix)?;
        if !base.exists() {
            return Ok(Vec::new());
        }
        let mut entries = Vec::new();
        for item in WalkDir::new(&base).min_depth(1) {
            let entry = item.map_err(|e| StorageError::Io(std::io::Error::other(e.to_string())))?;
            let path = entry.path();
            if !path.starts_with(&self.root) {
                continue;
            }
            let rel = path
                .strip_prefix(&self.root)
                .map_err(|_| StorageError::PathTraversal(prefix.to_string()))?
                .to_string_lossy()
                .replace('\\', "/");
            let meta = entry
                .metadata()
                .map_err(|e| StorageError::Io(std::io::Error::other(e.to_string())))?;
            let is_dir = meta.is_dir();
            let etag = if is_dir {
                None
            } else {
                fs::read(path).ok().map(|b| sha256_hex(&b))
            };
            entries.push(RemoteEntry {
                path: rel,
                is_dir,
                size_bytes: if is_dir { 0 } else { meta.len() },
                etag,
                modified_at_ms: modified_ms(&meta),
            });
        }
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(entries)
    }

    async fn read(&self, path: &str) -> Result<Vec<u8>, StorageError> {
        let target = self.resolve_safe_path(path)?;
        if !target.exists() {
            return Err(StorageError::NotFound(path.to_string()));
        }
        Ok(fs::read(target)?)
    }

    async fn write(&self, path: &str, bytes: &[u8]) -> Result<String, StorageError> {
        self.atomic_write_file(path, bytes)
    }

    async fn stat(&self, path: &str) -> Result<RemoteEntry, StorageError> {
        let normalized = normalize_logical_path(path)?;
        let target = self.resolve_safe_path(&normalized)?;
        if !target.exists() {
            return Err(StorageError::NotFound(path.to_string()));
        }
        let meta = fs::metadata(&target)?;
        let is_dir = meta.is_dir();
        let etag = if is_dir {
            None
        } else {
            Some(sha256_hex(&fs::read(&target)?))
        };
        Ok(RemoteEntry {
            path: normalized,
            is_dir,
            size_bytes: if is_dir { 0 } else { meta.len() },
            etag,
            modified_at_ms: modified_ms(&meta),
        })
    }

    async fn delete(&self, path: &str) -> Result<(), StorageError> {
        if self.readonly {
            return Err(StorageError::Unsupported(format!(
                "mount '{}' is readonly",
                self.mount_id
            )));
        }
        let target = self.resolve_safe_path(path)?;
        if !target.exists() {
            return Err(StorageError::NotFound(path.to_string()));
        }
        if target.is_dir() {
            fs::remove_dir_all(target)?;
        } else {
            fs::remove_file(target)?;
        }
        Ok(())
    }

    async fn etag(&self, path: &str) -> Result<Option<String>, StorageError> {
        let target = self.resolve_safe_path(path)?;
        if !target.exists() || target.is_dir() {
            return Ok(None);
        }
        Ok(Some(sha256_hex(&fs::read(target)?)))
    }
}
