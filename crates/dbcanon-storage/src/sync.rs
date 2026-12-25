use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::backend::{unix_now_ms, StorageBackend, StorageError};
use crate::config::StorageKind;
use crate::local::LocalFsBackend;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncReport {
    pub pushed: usize,
    pub pulled: usize,
    pub skipped: usize,
    pub conflicts: Vec<String>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityEntry {
    pub timestamp_ms: u64,
    pub mount_id: String,
    pub path: String,
    pub action: String,
    pub etag: Option<String>,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthStatus {
    pub mount_id: String,
    pub kind: StorageKind,
    pub ok: bool,
    pub latency_ms: u64,
    pub message: String,
}

pub async fn build_remote_activity_feed(
    backend: &dyn StorageBackend,
    prefix: &str,
    limit: usize,
) -> Result<Vec<ActivityEntry>, StorageError> {
    let mut entries = backend.list(prefix).await?;
    entries.retain(|e| !e.is_dir);
    entries.sort_by_key(|a| std::cmp::Reverse(a.modified_at_ms));
    let mut feed = Vec::new();
    for entry in entries.into_iter().take(limit) {
        feed.push(ActivityEntry {
            timestamp_ms: entry.modified_at_ms.unwrap_or(0),
            mount_id: backend.mount_id().to_string(),
            path: entry.path,
            action: "snapshot".to_string(),
            etag: entry.etag,
            size_bytes: entry.size_bytes,
        });
    }
    Ok(feed)
}

pub async fn check_storage_health(
    backend: &dyn StorageBackend,
    probe_prefix: &str,
) -> HealthStatus {
    let started = Instant::now();
    match backend.list(probe_prefix).await {
        Ok(entries) => HealthStatus {
            mount_id: backend.mount_id().to_string(),
            kind: backend.kind(),
            ok: true,
            latency_ms: started.elapsed().as_millis() as u64,
            message: format!("reachable ({} entries)", entries.len()),
        },
        Err(err) => HealthStatus {
            mount_id: backend.mount_id().to_string(),
            kind: backend.kind(),
            ok: false,
            latency_ms: started.elapsed().as_millis() as u64,
            message: err.to_string(),
        },
    }
}

pub async fn migrate_local_to_target(
    source: &LocalFsBackend,
    target: &dyn StorageBackend,
    prefix: &str,
    dry_run: bool,
) -> Result<SyncReport, StorageError> {
    let mut report = SyncReport::default();
    let entries = source.list(prefix).await?;
    for entry in entries {
        if entry.is_dir {
            continue;
        }
        let remote_etag = target.etag(&entry.path).await.ok().flatten();
        if remote_etag.is_some() && remote_etag == entry.etag {
            report.skipped += 1;
            continue;
        }
        if dry_run {
            report.pushed += 1;
            continue;
        }
        match source.read(&entry.path).await {
            Ok(bytes) => match target.write(&entry.path, &bytes).await {
                Ok(_) => report.pushed += 1,
                Err(StorageError::Conflict { path, .. }) => report.conflicts.push(path),
                Err(err) => report.errors.push(format!("{}: {err}", entry.path)),
            },
            Err(err) => report.errors.push(format!("{}: {err}", entry.path)),
        }
    }
    let _ = unix_now_ms();
    Ok(report)
}
