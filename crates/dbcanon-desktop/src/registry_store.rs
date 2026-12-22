use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::SystemTime;

use dbcanon_core::project::ProjectPaths;
use dbcanon_export::registry::RegistryDocument;

const MAX_CACHED_REGISTRIES: usize = 4;

struct Entry {
    stamp: SystemTime,
    size: u64,
    last_used: AtomicU64,
    registry: Arc<RegistryDocument>,
}

fn tick() -> u64 {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    COUNTER.fetch_add(1, Ordering::Relaxed)
}

fn load_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn store() -> &'static RwLock<HashMap<PathBuf, Entry>> {
    static STORE: OnceLock<RwLock<HashMap<PathBuf, Entry>>> = OnceLock::new();
    STORE.get_or_init(|| RwLock::new(HashMap::new()))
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
    let store = store().read().ok()?;
    let entry = store.get(&key(paths))?;
    if entry.stamp == stamp && entry.size == size {
        entry.last_used.store(tick(), Ordering::Relaxed);
        Some(Arc::clone(&entry.registry))
    } else {
        None
    }
}

pub fn offer(paths: &ProjectPaths, registry: Arc<RegistryDocument>) {
    let (stamp, size) = self::stamp(paths);
    if let Ok(mut store) = store().write() {
        let target = key(paths);
        if !store.contains_key(&target) && store.len() >= MAX_CACHED_REGISTRIES {
            if let Some(oldest_key) = store
                .iter()
                .min_by_key(|(_, entry)| entry.last_used.load(Ordering::Relaxed))
                .map(|(k, _)| k.clone())
            {
                store.remove(&oldest_key);
            }
        }
        store.insert(
            target,
            Entry {
                stamp,
                size,
                last_used: AtomicU64::new(tick()),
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
