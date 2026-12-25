use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use dbcanon_sql::check_readonly_sql;
use dbcanon_sql::dialect::SqlDialect;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

pub const DEFAULT_SIMILARITY_THRESHOLD: f64 = 0.85;

#[derive(Debug, Error)]
pub enum CacheError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("refusing to cache unsafe SQL: {0}")]
    UnsafeSql(String),
    #[error("query must not be empty")]
    EmptyQuery,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheEntry {
    pub normalized_query: String,
    pub original_query: String,
    pub tokens: Vec<String>,
    pub sql_template: String,
    pub fingerprint: String,
    pub verified_readonly: bool,
    pub hit_count: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CacheHit {
    pub entry: CacheEntry,
    pub similarity: f64,
    pub exact: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SemanticQueryCache {
    pub threshold: f64,
    #[serde(default)]
    pub entries: Vec<CacheEntry>,
}

impl Default for SemanticQueryCache {
    fn default() -> Self {
        Self::new(DEFAULT_SIMILARITY_THRESHOLD)
    }
}

pub fn normalize_query(query: &str) -> String {
    let mut out = String::with_capacity(query.len());
    let mut prev_space = true;
    for ch in query.chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

pub fn tokenize_query(query: &str) -> BTreeSet<String> {
    normalize_query(query)
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

pub fn jaccard_similarity(left: &BTreeSet<String>, right: &BTreeSet<String>) -> f64 {
    if left.is_empty() && right.is_empty() {
        return 1.0;
    }
    if left.is_empty() || right.is_empty() {
        return 0.0;
    }
    let intersection = left.intersection(right).count();
    let union = left.union(right).count();
    intersection as f64 / union as f64
}

fn sha256_hex(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    hex::encode(hasher.finalize())
}

impl SemanticQueryCache {
    pub fn new(threshold: f64) -> Self {
        Self {
            threshold: threshold.clamp(0.0, 1.0),
            entries: Vec::new(),
        }
    }

    pub fn insert_verified(
        &mut self,
        query: &str,
        sql_template: &str,
        dialect: SqlDialect,
    ) -> Result<(), CacheError> {
        let normalized_query = normalize_query(query);
        if normalized_query.is_empty() {
            return Err(CacheError::EmptyQuery);
        }
        check_readonly_sql(sql_template, dialect)
            .map_err(|reason| CacheError::UnsafeSql(reason.message))?;

        let fingerprint = sha256_hex(&normalized_query);
        let tokens: Vec<String> = normalized_query
            .split_whitespace()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(str::to_string)
            .collect();

        if let Some(existing) = self
            .entries
            .iter_mut()
            .find(|entry| entry.fingerprint == fingerprint)
        {
            existing.original_query = query.trim().to_string();
            existing.sql_template = sql_template.trim().to_string();
            existing.tokens = tokens;
            existing.verified_readonly = true;
            return Ok(());
        }

        self.entries.push(CacheEntry {
            normalized_query,
            original_query: query.trim().to_string(),
            tokens,
            sql_template: sql_template.trim().to_string(),
            fingerprint,
            verified_readonly: true,
            hit_count: 0,
        });
        Ok(())
    }

    pub fn lookup(&mut self, query: &str) -> Option<CacheHit> {
        let normalized = normalize_query(query);
        if normalized.is_empty() {
            return None;
        }
        let target_tokens: BTreeSet<String> =
            normalized.split_whitespace().map(str::to_string).collect();

        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.verified_readonly && entry.normalized_query == normalized)
        {
            entry.hit_count = entry.hit_count.saturating_add(1);
            return Some(CacheHit {
                entry: entry.clone(),
                similarity: 1.0,
                exact: true,
            });
        }

        let mut best_index: Option<usize> = None;
        let mut best_score = 0.0_f64;

        for (idx, entry) in self.entries.iter().enumerate() {
            if !entry.verified_readonly {
                continue;
            }
            let entry_tokens: BTreeSet<String> = entry.tokens.iter().cloned().collect();
            let sim = jaccard_similarity(&target_tokens, &entry_tokens);
            if sim >= self.threshold && sim > best_score {
                best_score = sim;
                best_index = Some(idx);
            }
        }

        let idx = best_index?;
        let entry = &mut self.entries[idx];
        entry.hit_count = entry.hit_count.saturating_add(1);
        Some(CacheHit {
            entry: entry.clone(),
            similarity: best_score,
            exact: false,
        })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn save_json(&self, path: impl AsRef<Path>) -> Result<(), CacheError> {
        let path_ref = path.as_ref();
        if let Some(parent) = path_ref.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let raw = serde_json::to_string_pretty(self)?;
        fs::write(path_ref, raw)?;
        Ok(())
    }

    pub fn load_json(path: impl AsRef<Path>) -> Result<Self, CacheError> {
        let raw = fs::read_to_string(path)?;
        let cache: Self = serde_json::from_str(&raw)?;
        Ok(cache)
    }
}
