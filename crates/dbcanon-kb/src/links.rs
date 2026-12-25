use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::chunker::DocumentChunk;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableDocLinks {
    pub table_to_docs: BTreeMap<String, Vec<String>>,
    pub doc_to_tables: BTreeMap<String, Vec<String>>,
}

fn contains_identifier(haystack_lower: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return false;
    }
    let mut start = 0;
    while let Some(pos) = haystack_lower[start..].find(needle_lower) {
        let abs_start = start + pos;
        let abs_end = abs_start + needle_lower.len();
        let before_ok = haystack_lower[..abs_start]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
        let after_ok = haystack_lower[abs_end..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
        if before_ok && after_ok {
            return true;
        }
        start = abs_start + needle_lower.len();
    }
    false
}

pub fn link_docs_to_tables(chunks: &[DocumentChunk], table_names: &[String]) -> TableDocLinks {
    let mut table_map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut doc_map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let lowered_tables: Vec<(&str, String)> = table_names
        .iter()
        .map(|t| (t.as_str(), t.to_ascii_lowercase()))
        .collect();

    for chunk in chunks {
        let hay = format!(
            "{}\n{}\n{}",
            chunk.title,
            chunk.breadcrumb.join(" "),
            chunk.text
        )
        .to_ascii_lowercase();
        for &(orig_name, ref needle) in &lowered_tables {
            let short = needle.rsplit('.').next().unwrap_or(needle.as_str());
            if contains_identifier(&hay, needle) || contains_identifier(&hay, short) {
                table_map
                    .entry(orig_name.to_string())
                    .or_default()
                    .insert(chunk.source_path.clone());
                doc_map
                    .entry(chunk.source_path.clone())
                    .or_default()
                    .insert(orig_name.to_string());
            }
        }
    }

    TableDocLinks {
        table_to_docs: table_map
            .into_iter()
            .map(|(k, v)| (k, v.into_iter().collect()))
            .collect(),
        doc_to_tables: doc_map
            .into_iter()
            .map(|(k, v)| (k, v.into_iter().collect()))
            .collect(),
    }
}
