use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use dbcanon_types::DbCanonError;
use serde::{Deserialize, Serialize};

pub const IGNORED_GROUPS_FILE: &str = "ignored_groups.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct IgnoredFile {
    #[serde(default)]
    columns: Vec<String>,
}

pub fn normalize(name: &str) -> String {
    name.trim().to_lowercase()
}

fn path(root: &Path) -> std::path::PathBuf {
    root.join(IGNORED_GROUPS_FILE)
}

pub fn load(root: &Path) -> BTreeSet<String> {
    let file = path(root);
    let Ok(text) = fs::read_to_string(file) else {
        return BTreeSet::new();
    };
    let Ok(parsed) = serde_json::from_str::<IgnoredFile>(&text) else {
        return BTreeSet::new();
    };
    parsed
        .columns
        .into_iter()
        .map(|item| normalize(&item))
        .filter(|item| !item.is_empty())
        .collect()
}

fn save(root: &Path, set: &BTreeSet<String>) -> Result<(), DbCanonError> {
    let value = IgnoredFile {
        columns: set.iter().cloned().collect(),
    };
    let text = serde_json::to_string_pretty(&value)
        .map_err(|error| DbCanonError::Io(format!("ignored groups encode failed: {error}")))?;
    fs::write(path(root), text)
        .map_err(|error| DbCanonError::Io(format!("ignored groups save failed: {error}")))
}

pub fn add(root: &Path, columns: &[String]) -> Result<usize, DbCanonError> {
    let mut set = load(root);
    let before = set.len();
    for column in columns {
        let name = normalize(column);
        if !name.is_empty() {
            set.insert(name);
        }
    }
    save(root, &set)?;
    Ok(set.len().saturating_sub(before))
}

pub fn remove(root: &Path, columns: &[String]) -> Result<usize, DbCanonError> {
    let mut set = load(root);
    let before = set.len();
    for column in columns {
        set.remove(&normalize(column));
    }
    if before != set.len() {
        save(root, &set)?;
    }
    Ok(before - set.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "dbcanon-ignore-{}-{}-{}",
            tag,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|item| item.as_nanos())
                .unwrap_or_default()
        ))
    }

    #[test]
    fn ignore_list_persists_normalized_columns() {
        let root = temp_root("persist");
        fs::create_dir_all(&root).unwrap();
        assert_eq!(
            add(&root, &[" Member_Code ".to_string(), "note".to_string()]).unwrap(),
            2
        );
        let loaded = load(&root);
        assert!(loaded.contains("member_code"));
        assert!(loaded.contains("note"));
        assert_eq!(add(&root, &["member_code".to_string()]).unwrap(), 0);
        assert_eq!(remove(&root, &["note".to_string()]).unwrap(), 1);
        assert!(!load(&root).contains("note"));
        assert_eq!(remove(&root, &["missing".to_string()]).unwrap(), 0);
        let _ = fs::remove_dir_all(&root);
    }
}
