use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::backend::{normalize_logical_path, sha256_hex, StorageError};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheEntryMeta {
    pub path: String,
    pub etag: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirtyWrite {
    pub path: String,
    pub local_etag: String,
    pub base_etag: Option<String>,
    pub queued_at_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct CacheIndex {
    entries: BTreeMap<String, CacheEntryMeta>,
    dirty: BTreeMap<String, DirtyWrite>,
}

#[derive(Debug, Clone)]
pub struct OfflineCache {
    root: PathBuf,
}

impl OfflineCache {
    pub fn new(root: impl AsRef<Path>) -> Result<Self, StorageError> {
        let root_path = root.as_ref().to_path_buf();
        fs::create_dir_all(root_path.join("blobs"))?;
        Ok(Self { root: root_path })
    }

    fn index_path(&self) -> PathBuf {
        self.root.join("cache-index.json")
    }

    fn dirty_queue_path(&self) -> PathBuf {
        self.root.join("dirty-queue.json")
    }

    fn blob_path(&self, sha256: &str) -> PathBuf {
        self.root.join("blobs").join(sha256)
    }

    fn load_index(&self) -> Result<CacheIndex, StorageError> {
        let path = self.index_path();
        if !path.exists() {
            return Ok(CacheIndex::default());
        }
        let raw = fs::read_to_string(path)?;
        serde_json::from_str(&raw).map_err(|e| StorageError::Serialization(e.to_string()))
    }

    fn save_index(&self, index: &CacheIndex) -> Result<(), StorageError> {
        let idx_json = serde_json::to_vec_pretty(index)
            .map_err(|e| StorageError::Serialization(e.to_string()))?;
        let dirty_vec: Vec<&DirtyWrite> = index.dirty.values().collect();
        let dirty_json = serde_json::to_vec_pretty(&dirty_vec)
            .map_err(|e| StorageError::Serialization(e.to_string()))?;
        let tmp_idx = self
            .root
            .join(format!(".cache-index.tmp-{}", std::process::id()));
        fs::write(&tmp_idx, idx_json)?;
        fs::rename(&tmp_idx, self.index_path())?;
        let tmp_dirty = self
            .root
            .join(format!(".dirty-queue.tmp-{}", std::process::id()));
        fs::write(&tmp_dirty, dirty_json)?;
        fs::rename(&tmp_dirty, self.dirty_queue_path())?;
        Ok(())
    }

    pub fn put(
        &self,
        logical_path: &str,
        bytes: &[u8],
        remote_etag: Option<String>,
        now_ms: u64,
    ) -> Result<CacheEntryMeta, StorageError> {
        let norm = normalize_logical_path(logical_path)?;
        let hash = sha256_hex(bytes);
        let blob_file = self.blob_path(&hash);
        if !blob_file.exists() {
            let tmp_blob = self
                .root
                .join("blobs")
                .join(format!(".{hash}.tmp-{}", std::process::id()));
            fs::write(&tmp_blob, bytes)?;
            fs::rename(&tmp_blob, &blob_file)?;
        }
        let meta = CacheEntryMeta {
            path: norm.clone(),
            etag: remote_etag.unwrap_or_else(|| hash.clone()),
            sha256: hash,
            size_bytes: bytes.len() as u64,
            updated_at_ms: now_ms,
        };
        let mut index = self.load_index()?;
        index.entries.insert(norm, meta.clone());
        self.save_index(&index)?;
        Ok(meta)
    }

    pub fn get(
        &self,
        logical_path: &str,
    ) -> Result<Option<(CacheEntryMeta, Vec<u8>)>, StorageError> {
        let norm = normalize_logical_path(logical_path)?;
        let index = self.load_index()?;
        let Some(meta) = index.entries.get(&norm) else {
            return Ok(None);
        };
        let blob_file = self.blob_path(&meta.sha256);
        if !blob_file.exists() {
            return Ok(None);
        }
        let bytes = fs::read(blob_file)?;
        Ok(Some((meta.clone(), bytes)))
    }

    pub fn queue_dirty_write(
        &self,
        logical_path: &str,
        bytes: &[u8],
        base_etag: Option<String>,
        now_ms: u64,
    ) -> Result<DirtyWrite, StorageError> {
        let norm = normalize_logical_path(logical_path)?;
        let hash = sha256_hex(bytes);
        let blob_file = self.blob_path(&hash);
        if !blob_file.exists() {
            let tmp_blob = self
                .root
                .join("blobs")
                .join(format!(".{hash}.tmp-{}", std::process::id()));
            fs::write(&tmp_blob, bytes)?;
            fs::rename(&tmp_blob, &blob_file)?;
        }
        let mut index = self.load_index()?;
        let meta = CacheEntryMeta {
            path: norm.clone(),
            etag: hash.clone(),
            sha256: hash.clone(),
            size_bytes: bytes.len() as u64,
            updated_at_ms: now_ms,
        };
        index.entries.insert(norm.clone(), meta);
        let dirty = DirtyWrite {
            path: norm.clone(),
            local_etag: hash,
            base_etag,
            queued_at_ms: now_ms,
        };
        index.dirty.insert(norm, dirty.clone());
        self.save_index(&index)?;
        Ok(dirty)
    }

    pub fn list_dirty(&self) -> Result<Vec<DirtyWrite>, StorageError> {
        let index = self.load_index()?;
        Ok(index.dirty.into_values().collect())
    }

    pub fn check_conflict(
        &self,
        logical_path: &str,
        remote_etag: Option<&str>,
    ) -> Result<(), StorageError> {
        let norm = normalize_logical_path(logical_path)?;
        let index = self.load_index()?;
        if let Some(dirty) = index.dirty.get(&norm) {
            let expected = dirty.base_etag.as_deref();
            if expected != remote_etag {
                return Err(StorageError::Conflict {
                    path: norm,
                    local_etag: dirty.local_etag.clone(),
                    remote_etag: remote_etag.unwrap_or("").to_string(),
                });
            }
        }
        Ok(())
    }

    pub fn clear_dirty(
        &self,
        logical_path: &str,
        new_remote_etag: &str,
        now_ms: u64,
    ) -> Result<(), StorageError> {
        let norm = normalize_logical_path(logical_path)?;
        let mut index = self.load_index()?;
        index.dirty.remove(&norm);
        if let Some(entry) = index.entries.get_mut(&norm) {
            entry.etag = new_remote_etag.to_string();
            entry.updated_at_ms = now_ms;
        }
        self.save_index(&index)?;
        Ok(())
    }
}
