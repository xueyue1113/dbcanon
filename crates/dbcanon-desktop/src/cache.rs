use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::UNIX_EPOCH;

use dbcanon_core::lineage::store::LineagePaths;
use dbcanon_core::lineage::LineageGraph;
use dbcanon_core::project::ProjectPaths;
use dbcanon_types::{DbCanonError, ScanSnapshot};

/// Metadata fingerprint used to validate cached project files without rereading them.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileFingerprint {
    pub path: PathBuf,
    pub modified_ns: u128,
    pub len: u64,
}

impl FileFingerprint {
    /// Captures modification time and length for a single file on disk.
    pub fn from_path(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok()?;
        let modified_ns = meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|dur| dur.as_nanos())
            .unwrap_or(0);
        Some(Self {
            path: path.to_path_buf(),
            modified_ns,
            len: meta.len(),
        })
    }
}

/// Shared in-process cache for annotated snapshots and saved lineage graphs.
#[derive(Default)]
pub struct AppCache {
    pub snapshots: RwLock<HashMap<PathBuf, (FileFingerprint, Arc<ScanSnapshot>)>>,
    pub lineage_graphs: RwLock<HashMap<PathBuf, (u64, Arc<Vec<LineageGraph>>)>>,
}

fn canonical_key(root: &Path) -> PathBuf {
    fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf())
}

fn snapshot_fingerprint(paths: &ProjectPaths) -> Option<FileFingerprint> {
    let base = FileFingerprint::from_path(&paths.snapshot_path())?;
    let mut hasher = DefaultHasher::new();
    base.hash(&mut hasher);
    if let Some(ann) = FileFingerprint::from_path(&paths.annotations_path()) {
        ann.hash(&mut hasher);
    }
    if let Some(reg) = FileFingerprint::from_path(&paths.registry_yaml_path()) {
        reg.hash(&mut hasher);
    }
    if let Some(reg) = FileFingerprint::from_path(&paths.registry_json_path()) {
        reg.hash(&mut hasher);
    }
    Some(FileFingerprint {
        path: base.path,
        modified_ns: u128::from(hasher.finish()),
        len: base.len,
    })
}

fn lineage_stamp(root: &Path) -> u64 {
    let paths = LineagePaths::new(root);
    let mut hasher = DefaultHasher::new();
    if let Some(fp) = FileFingerprint::from_path(&paths.index_path()) {
        fp.hash(&mut hasher);
    }
    if let Ok(entries) = fs::read_dir(paths.dir()) {
        let mut files: Vec<FileFingerprint> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().and_then(|s| s.to_str()) == Some("json"))
            .filter_map(|path| FileFingerprint::from_path(&path))
            .collect();
        files.sort_by(|left, right| left.path.cmp(&right.path));
        for fp in files {
            fp.hash(&mut hasher);
        }
    }
    hasher.finish()
}

impl AppCache {
    /// Returns a cached annotated snapshot when the underlying project fingerprint matches.
    pub fn get_or_load_annotated_snapshot(
        &self,
        root: &Path,
    ) -> Result<Arc<ScanSnapshot>, DbCanonError> {
        let paths = ProjectPaths::new(root);
        let key = canonical_key(root);
        let fp = snapshot_fingerprint(&paths);
        if let Some(ref current) = fp {
            if let Ok(guard) = self.snapshots.read() {
                if let Some((cached_fp, snapshot)) = guard.get(&key) {
                    if cached_fp == current {
                        return Ok(Arc::clone(snapshot));
                    }
                }
            }
        }
        let loaded = Arc::new(paths.annotated_snapshot()?);
        if let Some(current) = fp {
            if let Ok(mut guard) = self.snapshots.write() {
                guard.insert(key, (current, Arc::clone(&loaded)));
            }
        }
        Ok(loaded)
    }

    /// Returns cached saved lineage graphs sorted deterministically by id.
    pub fn get_or_load_lineage_graphs(&self, root: &Path) -> Arc<Vec<LineageGraph>> {
        let key = canonical_key(root);
        let stamp = lineage_stamp(root);
        if let Ok(guard) = self.lineage_graphs.read() {
            if let Some((cached_stamp, graphs)) = guard.get(&key) {
                if *cached_stamp == stamp {
                    return Arc::clone(graphs);
                }
            }
        }
        let entries = match dbcanon_core::lineage::list_graphs(root) {
            Ok(list) => list,
            Err(_) => return Arc::new(Vec::new()),
        };
        let mut loaded: Vec<LineageGraph> = entries
            .into_iter()
            .take(50)
            .filter_map(|entry| dbcanon_core::lineage::load_graph(root, &entry.id).ok())
            .collect();
        loaded.sort_by(|left, right| left.id.cmp(&right.id));
        let arc = Arc::new(loaded);
        if let Ok(mut guard) = self.lineage_graphs.write() {
            guard.insert(key, (stamp, Arc::clone(&arc)));
        }
        arc
    }

    /// Drops cached snapshots and lineage graphs for the given project root.
    pub fn invalidate_project(&self, root: &Path) {
        let key = canonical_key(root);
        if let Ok(mut guard) = self.snapshots.write() {
            guard.remove(&key);
        }
        if let Ok(mut guard) = self.lineage_graphs.write() {
            guard.remove(&key);
        }
    }
}

/// Registry of cooperative cancellation flags for long-running desktop tasks.
#[derive(Default)]
pub struct TaskCancelRegistry {
    flags: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl TaskCancelRegistry {
    /// Registers a new cancellable task and returns its shared atomic flag.
    #[cfg(test)]
    pub fn register(&self, task_id: impl Into<String>) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        if let Ok(mut guard) = self.flags.lock() {
            guard.insert(task_id.into(), Arc::clone(&flag));
        }
        flag
    }

    /// Signals cancellation for a registered task, returning true if it existed.
    pub fn cancel(&self, task_id: &str) -> bool {
        if let Ok(guard) = self.flags.lock() {
            if let Some(flag) = guard.get(task_id) {
                flag.store(true, Ordering::SeqCst);
                return true;
            }
        }
        false
    }

    /// Removes a finished task entry from the registry.
    #[cfg(test)]
    pub fn remove(&self, task_id: &str) {
        if let Ok(mut guard) = self.flags.lock() {
            guard.remove(task_id);
        }
    }

    /// Reports whether the specified task has been signalled to cancel.
    #[cfg(test)]
    pub fn is_cancelled(&self, task_id: &str) -> bool {
        if let Ok(guard) = self.flags.lock() {
            if let Some(flag) = guard.get(task_id) {
                return flag.load(Ordering::SeqCst);
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{Catalog, TableMeta};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dbcanon-cache-{tag}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn cache_invalidates_on_file_mtime_change() {
        let dir = temp_dir("mtime");
        let paths = ProjectPaths::new(&dir);
        let mut catalog = Catalog::default();
        catalog.tables.push(TableMeta {
            name: "orders".to_string(),
            kind: "table".to_string(),
            comment: Some("first".to_string()),
            columns: Vec::new(),
        });
        let snapshot = ScanSnapshot {
            catalog,
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let snapshot_path = paths.snapshot_path();
        if let Some(parent) = snapshot_path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&snapshot_path, serde_json::to_vec(&snapshot).unwrap()).unwrap();

        let cache = AppCache::default();
        let first = cache.get_or_load_annotated_snapshot(&dir).unwrap();
        let second = cache.get_or_load_annotated_snapshot(&dir).unwrap();
        assert!(Arc::ptr_eq(&first, &second));

        let mut updated = snapshot;
        updated.catalog.tables[0].comment = Some("second-longer-comment".to_string());
        fs::write(&snapshot_path, serde_json::to_vec(&updated).unwrap()).unwrap();

        let third = cache.get_or_load_annotated_snapshot(&dir).unwrap();
        assert!(!Arc::ptr_eq(&first, &third));
        assert_eq!(
            third.catalog.tables[0].comment.as_deref(),
            Some("second-longer-comment")
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn task_cancel_registry_tracks_and_clears_flags() {
        let registry = TaskCancelRegistry::default();
        let flag = registry.register("scan-1");
        assert!(!flag.load(Ordering::SeqCst));
        assert!(!registry.is_cancelled("scan-1"));
        assert!(registry.cancel("scan-1"));
        assert!(flag.load(Ordering::SeqCst));
        assert!(registry.is_cancelled("scan-1"));
        assert!(!registry.cancel("missing"));
        registry.remove("scan-1");
        assert!(!registry.is_cancelled("scan-1"));
    }
}
