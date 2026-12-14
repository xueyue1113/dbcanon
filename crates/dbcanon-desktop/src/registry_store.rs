use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use dbcanon_core::project::ProjectPaths;
use dbcanon_export::registry::RegistryDocument;

struct Entry {
    stamp: SystemTime,
    size: u64,
    registry: Arc<RegistryDocument>,
}

fn load_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn store() -> &'static Mutex<HashMap<PathBuf, Entry>> {
    static STORE: OnceLock<Mutex<HashMap<PathBuf, Entry>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn stamp(paths: &ProjectPaths) -> (SystemTime, u64) {
    let path = paths.registry_json_path();
    match fs::metadata(&path) {
        Ok(meta) => (
            meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            meta.len(),
        ),
        Err(_) => (SystemTime::UNIX_EPOCH, 0),
    }
}

fn key(paths: &ProjectPaths) -> PathBuf {
    paths.registry_json_path()
}

pub fn get(paths: &ProjectPaths) -> Option<Arc<RegistryDocument>> {
    let (stamp, size) = self::stamp(paths);
    let store = store().lock().ok()?;
    let entry = store.get(&key(paths))?;
    if entry.stamp == stamp && entry.size == size {
        Some(Arc::clone(&entry.registry))
    } else {
        None
    }
}

pub fn offer(paths: &ProjectPaths, registry: Arc<RegistryDocument>) {
    let (stamp, size) = self::stamp(paths);
    if let Ok(mut store) = store().lock() {
        store.insert(
            key(paths),
            Entry {
                stamp,
                size,
                registry,
            },
        );
    }
}

pub fn get_or_load(
    paths: &ProjectPaths,
    load: impl FnOnce() -> Option<RegistryDocument>,
) -> Option<Arc<RegistryDocument>> {
    if let Some(registry) = get(paths) {
        return Some(registry);
    }
    let _guard = load_lock().lock().ok()?;
    if let Some(registry) = get(paths) {
        return Some(registry);
    }
    let loaded = Arc::new(load()?);
    offer(paths, Arc::clone(&loaded));
    Some(loaded)
}
