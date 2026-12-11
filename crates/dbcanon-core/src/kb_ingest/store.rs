use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_types::time::now_iso8601;
use dbcanon_types::DbCanonError;
use serde::{Deserialize, Serialize};

use crate::kb_ingest::{KbDocument, SourceType};

pub const KB_DIR: &str = "kb";
pub const KB_DOCS_DIR: &str = "docs";
pub const KB_INDEX_FILE: &str = "index.json";
pub const KB_INDEX_VERSION: u32 = 1;

#[derive(Debug, Clone)]
pub struct KbPaths {
    pub root: PathBuf,
}

impl KbPaths {
    pub fn new(project_root: impl AsRef<Path>) -> Self {
        Self {
            root: project_root.as_ref().to_path_buf(),
        }
    }

    pub fn kb_dir(&self) -> PathBuf {
        self.root.join(KB_DIR)
    }

    pub fn docs_dir(&self) -> PathBuf {
        self.kb_dir().join(KB_DOCS_DIR)
    }

    pub fn index_path(&self) -> PathBuf {
        self.kb_dir().join(KB_INDEX_FILE)
    }

    pub fn ensure_layout(&self) -> Result<(), DbCanonError> {
        fs::create_dir_all(self.docs_dir()).map_err(io_error)
    }

    /// Path of one stored content version; the digest must be a lowercase hex SHA-256.
    pub fn version_path(&self, sha256: &str) -> Result<PathBuf, DbCanonError> {
        if sha256.len() != 64 || !sha256.chars().all(|value| value.is_ascii_hexdigit()) {
            return Err(DbCanonError::InvalidInput(format!(
                "not a sha256 digest: {sha256}"
            )));
        }
        Ok(self.docs_dir().join(format!("{sha256}.json")))
    }

    pub fn has_version(&self, sha256: &str) -> bool {
        self.version_path(sha256)
            .map(|path| path.is_file())
            .unwrap_or(false)
    }
}

/// Metadata of one document as stored in `kb/index.json`; the body lives only in the version file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KbIndexDocument {
    pub id: String,
    pub source_path: String,
    pub title: String,
    pub source_type: SourceType,
    pub source_type_declared: bool,
    pub current_sha256: String,
    pub versions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_mtime: Option<String>,
    pub ingested_at: String,
    pub token_count: usize,
    pub mention_count: usize,
}

/// The inverted index: token to document ids, plus the document metadata the list view needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KbIndex {
    pub version: u32,
    pub generated_at: String,
    pub document_count: usize,
    pub version_count: usize,
    pub token_count: usize,
    pub documents: Vec<KbIndexDocument>,
    pub tokens: BTreeMap<String, Vec<String>>,
}

impl KbIndex {
    pub fn empty() -> Self {
        Self {
            version: KB_INDEX_VERSION,
            generated_at: now_iso8601(),
            document_count: 0,
            version_count: 0,
            token_count: 0,
            documents: Vec::new(),
            tokens: BTreeMap::new(),
        }
    }

    pub fn document(&self, id: &str) -> Option<&KbIndexDocument> {
        self.documents.iter().find(|document| document.id == id)
    }

    pub fn documents_for_token(&self, token: &str) -> &[String] {
        self.tokens
            .get(token)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    fn touch(&mut self) {
        self.document_count = self.documents.len();
        self.token_count = self.tokens.len();
        self.generated_at = now_iso8601();
    }

    fn normalize(&mut self) {
        for ids in self.tokens.values_mut() {
            ids.sort();
        }
    }
}

pub fn read_index(paths: &KbPaths) -> Result<Option<KbIndex>, DbCanonError> {
    let path = paths.index_path();
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path).map_err(io_error)?;
    let index: KbIndex = serde_json::from_str(&text).map_err(|error| {
        DbCanonError::Parse(format!(
            "kb/index.json 无法解析：{error}（可运行 dbcanon kb reindex 重建）"
        ))
    })?;
    Ok(Some(index))
}

pub fn write_index(paths: &KbPaths, index: &mut KbIndex) -> Result<(), DbCanonError> {
    index.normalize();
    paths.ensure_layout()?;
    let content = serde_json::to_string(index).map_err(|error| {
        DbCanonError::InvalidInput(format!("kb index serialization failed: {error}"))
    })?;
    dbcanon_export::write_text_atomic(&paths.index_path(), &content)
}

pub fn read_version(paths: &KbPaths, sha256: &str) -> Result<KbDocument, DbCanonError> {
    let path = paths.version_path(sha256)?;
    let text = fs::read_to_string(&path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            DbCanonError::Io(format!("kb 文档版本不存在：{sha256}"))
        } else {
            io_error(error)
        }
    })?;
    serde_json::from_str(&text)
        .map_err(|error| DbCanonError::Parse(format!("kb 文档版本无法解析（{sha256}）：{error}")))
}

pub fn write_version(paths: &KbPaths, document: &KbDocument) -> Result<(), DbCanonError> {
    paths.ensure_layout()?;
    let path = paths.version_path(&document.sha256)?;
    let content = serde_json::to_string(document).map_err(|error| {
        DbCanonError::InvalidInput(format!("kb document serialization failed: {error}"))
    })?;
    dbcanon_export::write_text_atomic(&path, &content)
}

pub fn read_all_versions(paths: &KbPaths) -> Result<Vec<KbDocument>, DbCanonError> {
    let directory = paths.docs_dir();
    if !directory.is_dir() {
        return Ok(Vec::new());
    }
    let mut names: Vec<String> = fs::read_dir(&directory)
        .map_err(io_error)?
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_file())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".json"))
        .collect();
    names.sort();
    let mut documents = Vec::with_capacity(names.len());
    for name in names {
        let path = directory.join(&name);
        let text = fs::read_to_string(&path).map_err(io_error)?;
        let document: KbDocument = serde_json::from_str(&text).map_err(|error| {
            DbCanonError::Parse(format!(
                "kb 文档版本无法解析（{}）：{error}",
                path.display()
            ))
        })?;
        documents.push(document);
    }
    Ok(documents)
}

/// Rebuilds the index from the stored versions; a version marked `current` wins, else the newest one.
pub fn build_index(documents: &[KbDocument]) -> KbIndex {
    let mut index = KbIndex::empty();
    let mut grouped: BTreeMap<String, Vec<&KbDocument>> = BTreeMap::new();
    for document in documents {
        grouped
            .entry(document.id.clone())
            .or_default()
            .push(document);
    }
    for (_, versions) in grouped {
        let current = choose_current(&versions);
        index_upsert(&mut index, current, &versions);
    }
    index
}

fn choose_current<'a>(versions: &[&'a KbDocument]) -> &'a KbDocument {
    versions
        .iter()
        .copied()
        .find(|document| document.current)
        .unwrap_or_else(|| {
            versions
                .iter()
                .copied()
                .max_by(|left, right| {
                    left.ingested_at
                        .cmp(&right.ingested_at)
                        .then(left.sha256.cmp(&right.sha256))
                })
                .expect("a grouped document always has one version")
        })
}

pub fn index_upsert(index: &mut KbIndex, current: &KbDocument, versions: &[&KbDocument]) {
    let previous = index
        .documents
        .iter()
        .position(|document| document.id == current.id);
    let previous_tokens = previous.and_then(|position| {
        let sha = &index.documents[position].current_sha256;
        versions
            .iter()
            .find(|document| &document.sha256 == sha)
            .map(|document| document.tokens.clone())
    });
    if let Some(position) = previous {
        index.version_count -= index.documents[position].versions.len();
        index.documents.remove(position);
    }
    match previous_tokens {
        Some(tokens) => {
            for token in &tokens {
                let emptied = index.tokens.get_mut(token).is_some_and(|ids| {
                    ids.retain(|value| value != &current.id);
                    ids.is_empty()
                });
                if emptied {
                    index.tokens.remove(token);
                }
            }
        }
        None => {
            index.tokens.retain(|_, ids| {
                ids.retain(|value| value != &current.id);
                !ids.is_empty()
            });
        }
    }
    for token in &current.tokens {
        index
            .tokens
            .entry(token.clone())
            .or_default()
            .push(current.id.clone());
    }
    let mut shas: Vec<String> = versions.iter().map(|doc| doc.sha256.clone()).collect();
    shas.sort();
    shas.dedup();
    let entry = KbIndexDocument {
        id: current.id.clone(),
        source_path: current.source_path.clone(),
        title: current.title.clone(),
        source_type: current.source_type,
        source_type_declared: current.source_type_declared,
        current_sha256: current.sha256.clone(),
        versions: shas,
        source_mtime: current.source_mtime.clone(),
        ingested_at: current.ingested_at.clone(),
        token_count: current.tokens.len(),
        mention_count: current.mentions.len(),
    };
    index.version_count += entry.versions.len();
    let position = index.documents.partition_point(|document| {
        (document.source_path.as_str(), document.id.as_str())
            < (entry.source_path.as_str(), entry.id.as_str())
    });
    index.documents.insert(position, entry);
    index.touch();
}

pub fn index_remove(index: &mut KbIndex, id: &str) {
    if let Some(position) = index
        .documents
        .iter()
        .position(|document| document.id == id)
    {
        index.version_count -= index.documents[position].versions.len();
        index.documents.remove(position);
    }
    index.tokens.retain(|_, ids| {
        ids.retain(|value| value != id);
        !ids.is_empty()
    });
    index.touch();
}

fn io_error(error: std::io::Error) -> DbCanonError {
    DbCanonError::Io(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kb_ingest::KbDocument;

    fn document(id: &str, sha: &str, current: bool, tokens: &[&str]) -> KbDocument {
        KbDocument {
            id: id.to_string(),
            source_type: SourceType::TableDoc,
            source_type_declared: true,
            source_path: format!("docs/{id}.md"),
            declared_source_path: None,
            sha256: sha.to_string(),
            source_mtime: None,
            ingested_at: "2026-12-11T00:00:00Z".to_string(),
            title: id.to_string(),
            body: String::new(),
            tokens: tokens.iter().map(|token| token.to_string()).collect(),
            mentions: Vec::new(),
            current,
            notes: Vec::new(),
        }
    }

    #[test]
    fn the_index_maps_tokens_to_ids_without_bodies() {
        let documents = vec![
            document("doc-a", &"a".repeat(64), true, &["会员", "编码"]),
            document("doc-b", &"b".repeat(64), true, &["编码", "销售"]),
        ];
        let index = build_index(&documents);
        assert_eq!(index.document_count, 2);
        assert_eq!(index.version_count, 2);
        assert_eq!(index.documents_for_token("编码"), ["doc-a", "doc-b"]);
        assert_eq!(index.documents_for_token("会员"), ["doc-a"]);
        assert_eq!(index.documents_for_token("缺失"), Vec::<String>::new());
        let serialized = serde_json::to_string(&index).unwrap();
        assert!(!serialized.contains("\"body\""));
    }

    #[test]
    fn the_current_version_wins_and_all_versions_are_listed() {
        let mut older = document("doc-a", &"1".repeat(64), false, &["旧词"]);
        older.ingested_at = "2026-12-10T00:00:00Z".to_string();
        let newer = document("doc-a", &"2".repeat(64), true, &["新词"]);
        let index = build_index(&[older, newer]);
        let entry = index.document("doc-a").unwrap();
        assert_eq!(entry.current_sha256, "2".repeat(64));
        assert_eq!(entry.versions.len(), 2);
        assert_eq!(index.documents_for_token("新词"), ["doc-a"]);
        assert_eq!(index.documents_for_token("旧词"), Vec::<String>::new());
    }

    #[test]
    fn without_a_current_flag_the_newest_version_is_used() {
        let mut older = document("doc-a", &"1".repeat(64), false, &["旧词"]);
        older.ingested_at = "2026-12-10T00:00:00Z".to_string();
        let mut newer = document("doc-a", &"2".repeat(64), false, &["新词"]);
        newer.ingested_at = "2026-12-11T00:00:00Z".to_string();
        let index = build_index(&[older, newer]);
        assert_eq!(
            index.document("doc-a").unwrap().current_sha256,
            "2".repeat(64)
        );
    }

    #[test]
    fn upsert_replaces_previous_tokens_and_remove_clears_every_token() {
        let mut index = KbIndex::empty();
        let first = document("doc-a", &"1".repeat(64), true, &["会员", "编码"]);
        index_upsert(&mut index, &first, &[&first]);
        assert_eq!(index.token_count, 2);
        let second = document("doc-a", &"2".repeat(64), true, &["销售"]);
        index_upsert(&mut index, &second, &[&first, &second]);
        assert_eq!(index.document_count, 1);
        assert_eq!(index.documents_for_token("会员"), Vec::<String>::new());
        assert_eq!(index.documents_for_token("销售"), ["doc-a"]);
        index_remove(&mut index, "doc-a");
        assert_eq!(index.document_count, 0);
        assert!(index.tokens.is_empty());
    }

    #[test]
    fn a_tampered_digest_is_rejected_before_it_becomes_a_path() {
        let paths = KbPaths::new(std::env::temp_dir().join("kb-store-digest"));
        assert!(paths.version_path("../../etc/passwd").is_err());
        assert!(paths.version_path("short").is_err());
        assert!(paths.version_path(&"a".repeat(64)).is_ok());
    }
}
