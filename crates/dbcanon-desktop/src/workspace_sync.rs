use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use dbcanon_types::DbCanonError;
use serde::{Deserialize, Serialize};

use crate::command_result;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;
const MAX_DIR_ENTRIES: usize = 500;

#[derive(Debug, Clone, Deserialize)]
pub struct WorkspaceFingerprintInput {
    pub project_root: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkspaceFingerprintView {
    pub fingerprint: String,
    pub areas: BTreeMap<String, String>,
    pub open_ai_requests: usize,
    pub saved_sql_count: usize,
    pub lineage_graph_count: usize,
}

fn fnv_update(mut hash: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

fn fnv_hex(hash: u64) -> String {
    format!("{hash:016x}")
}

fn collect_stat_entries(
    base: &Path,
    path: &Path,
    out: &mut Vec<(String, u64, u128)>,
    total_seen: &mut usize,
    overflow: &mut bool,
) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.is_file() {
        *total_seen += 1;
        if out.len() >= MAX_DIR_ENTRIES {
            *overflow = true;
            return;
        }
        let rel = path
            .strip_prefix(base)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        let nanos = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        out.push((rel, meta.len(), nanos));
    } else if meta.is_dir() {
        if path.file_name().and_then(|n| n.to_str()) == Some(".cache") {
            return;
        }
        let Ok(read_dir) = fs::read_dir(path) else {
            return;
        };
        for entry in read_dir.flatten() {
            collect_stat_entries(base, &entry.path(), out, total_seen, overflow);
        }
    }
}

fn hash_area(root: &Path, rel_paths: &[&str]) -> String {
    let mut entries = Vec::new();
    let mut total_seen = 0usize;
    let mut overflow = false;
    for rel in rel_paths {
        let target = root.join(rel);
        collect_stat_entries(root, &target, &mut entries, &mut total_seen, &mut overflow);
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hash = FNV_OFFSET;
    for (rel, len, nanos) in entries {
        hash = fnv_update(hash, rel.as_bytes());
        hash = fnv_update(hash, &[0]);
        hash = fnv_update(hash, &len.to_le_bytes());
        hash = fnv_update(hash, &nanos.to_le_bytes());
        hash = fnv_update(hash, &[0xff]);
    }
    if overflow {
        hash = fnv_update(hash, b"|overflow|");
        hash = fnv_update(hash, &total_seen.to_le_bytes());
    }
    fnv_hex(hash)
}

fn count_saved_sql(root: &Path) -> usize {
    let dir = root.join("queries");
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| {
            let path = entry.path();
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("sql"))
        })
        .count()
}

fn count_lineage_graphs(root: &Path) -> usize {
    let mut names = std::collections::HashSet::new();
    for rel in [".dbcanon/lineage", "lineage"] {
        let Ok(entries) = fs::read_dir(root.join(rel)) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            if !ext.eq_ignore_ascii_case("json") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if stem.eq_ignore_ascii_case("index") {
                continue;
            }
            names.insert(stem.to_string());
        }
    }
    names.len()
}

pub(crate) fn compute_workspace_fingerprint(root: &Path) -> WorkspaceFingerprintView {
    let area_specs: [(&str, &[&str]); 10] = [
        ("catalog", &["snapshot.json"]),
        ("annotations", &["annotations.yaml"]),
        ("governance", &["governance.yaml", "governance.d"]),
        (
            "lineage",
            &[
                "lineage",
                ".dbcanon/lineage",
                ".dbcanon/lineage-cleaning-rules.json",
            ],
        ),
        ("queries", &["queries", "queries/.saved"]),
        ("ai_requests", &[".dbcanon/ai-requests/index.json"]),
        ("patrol", &["patrol.json", "archives/index.json"]),
        ("semantic", &["semantic-check/semantic-audit.json"]),
        (
            "waivers",
            &[".dbcanon/waivers.yaml", ".dbcanon/masking.yaml"],
        ),
        ("heat", &[dbcanon_core::query_heat::QUERY_HEAT_FILE]),
    ];

    let mut areas = BTreeMap::new();
    let mut overall = FNV_OFFSET;
    for (name, paths) in area_specs {
        let digest = hash_area(root, paths);
        overall = fnv_update(overall, name.as_bytes());
        overall = fnv_update(overall, b"=");
        overall = fnv_update(overall, digest.as_bytes());
        overall = fnv_update(overall, b"\n");
        areas.insert(name.to_string(), digest);
    }

    let open_ai_requests = if root.join(".dbcanon/ai-requests/index.json").is_file() {
        dbcanon_core::ai_requests::request_counts(root)
            .map(|c| c.open)
            .unwrap_or(0)
    } else {
        0
    };
    let saved_sql_count = count_saved_sql(root);
    let lineage_graph_count = count_lineage_graphs(root);

    WorkspaceFingerprintView {
        fingerprint: fnv_hex(overall),
        areas,
        open_ai_requests,
        saved_sql_count,
        lineage_graph_count,
    }
}

#[tauri::command]
pub fn workspace_fingerprint(
    input: WorkspaceFingerprintInput,
) -> Result<WorkspaceFingerprintView, String> {
    command_result(|| {
        let trimmed = input.project_root.trim();
        if trimmed.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        Ok(compute_workspace_fingerprint(Path::new(trimmed)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_tracks_changes_and_counts() {
        let dir = std::env::temp_dir().join(format!("dbcanon-ws-fp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("queries")).unwrap();
        fs::create_dir_all(dir.join(".dbcanon/lineage")).unwrap();

        let first = compute_workspace_fingerprint(&dir);
        assert_eq!(first.areas.len(), 10);
        assert_eq!(first.saved_sql_count, 0);
        assert_eq!(first.lineage_graph_count, 0);
        assert_eq!(first.open_ai_requests, 0);

        fs::write(dir.join("queries/daily.sql"), "SELECT 1;").unwrap();
        fs::write(dir.join(".dbcanon/lineage/lg-1.json"), "{}").unwrap();
        fs::write(dir.join(".dbcanon/lineage/index.json"), "[]").unwrap();
        fs::write(dir.join(".dbcanon/query-heat.json"), "{}").unwrap();

        let second = compute_workspace_fingerprint(&dir);
        assert_ne!(first.fingerprint, second.fingerprint);
        assert_ne!(first.areas.get("queries"), second.areas.get("queries"));
        assert_ne!(first.areas.get("lineage"), second.areas.get("lineage"));
        assert_ne!(first.areas.get("heat"), second.areas.get("heat"));
        assert_eq!(first.areas.get("catalog"), second.areas.get("catalog"));
        assert_eq!(second.saved_sql_count, 1);
        assert_eq!(second.lineage_graph_count, 1);

        let third = compute_workspace_fingerprint(&dir);
        assert_eq!(second.fingerprint, third.fingerprint);

        let _ = fs::remove_dir_all(&dir);
    }
}
