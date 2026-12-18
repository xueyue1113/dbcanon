use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_types::DbCanonError;
use serde::{Deserialize, Serialize};

pub const RELATIONS_FILE: &str = "local_relations.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct RelationsFile {
    #[serde(default)]
    entries: Vec<RelationEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RelationEntry {
    key: String,
    status: String,
}

fn path(root: &Path) -> PathBuf {
    root.join(RELATIONS_FILE)
}

pub fn key(left: &str, right: &str) -> String {
    let mut names = [left.trim().to_lowercase(), right.trim().to_lowercase()];
    names.sort();
    format!("{}|{}", names[0], names[1])
}

pub fn load(root: &Path) -> BTreeMap<String, String> {
    let Ok(text) = fs::read_to_string(path(root)) else {
        return BTreeMap::new();
    };
    let Ok(parsed) = serde_json::from_str::<RelationsFile>(&text) else {
        return BTreeMap::new();
    };
    parsed
        .entries
        .into_iter()
        .filter(|entry| !entry.key.is_empty())
        .filter(|entry| entry.status == "confirmed" || entry.status == "ignored")
        .map(|entry| (entry.key, entry.status))
        .collect()
}

pub fn set(root: &Path, left: &str, right: &str, status: &str) -> Result<(), DbCanonError> {
    let mut entries = load(root);
    let relation_key = key(left, right);
    if status == "clear" {
        entries.remove(&relation_key);
    } else if status == "confirmed" || status == "ignored" {
        entries.insert(relation_key, status.to_string());
    } else {
        return Err(DbCanonError::InvalidInput(format!(
            "unknown relation decision: {status}"
        )));
    }
    let value = RelationsFile {
        entries: entries
            .into_iter()
            .map(|(key, status)| RelationEntry { key, status })
            .collect(),
    };
    let text = serde_json::to_string_pretty(&value)
        .map_err(|error| DbCanonError::Io(format!("local relations encode failed: {error}")))?;
    fs::write(path(root), text)
        .map_err(|error| DbCanonError::Io(format!("local relations save failed: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "dbcanon-relations-{}-{}-{}",
            tag,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|item| item.as_nanos())
                .unwrap_or_default()
        ))
    }

    #[test]
    fn decisions_persist_with_normalized_pair_keys() {
        let root = temp_root("persist");
        fs::create_dir_all(&root).unwrap();
        assert_eq!(key(" Orders ", "KNA1"), "kna1|orders");
        set(&root, "orders", "kna1", "confirmed").unwrap();
        let decisions = load(&root);
        assert_eq!(
            decisions.get("kna1|orders").map(String::as_str),
            Some("confirmed")
        );
        set(&root, "orders", "kna1", "ignored").unwrap();
        assert_eq!(
            load(&root).get("kna1|orders").map(String::as_str),
            Some("ignored")
        );
        set(&root, "orders", "kna1", "clear").unwrap();
        assert!(load(&root).is_empty());
        let _ = fs::remove_dir_all(&root);
    }
}
