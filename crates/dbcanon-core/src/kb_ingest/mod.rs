//! Lightweight Markdown ingestion: frontmatter-declared source, content hashing, an inverted
//! index and an evidence trail that never reaches the confirmed registry layer.

pub mod frontmatter;
pub mod mentions;
pub mod store;
pub mod tokenize;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_types::digest::sha256_hex;
use dbcanon_types::time::{iso8601_utc, now_iso8601};
use dbcanon_types::DbCanonError;
use serde::{Deserialize, Serialize};

pub use mentions::{Mention, MentionOrigin};
pub use store::{
    KbIndex, KbIndexDocument, KbPaths, KB_DIR, KB_DOCS_DIR, KB_INDEX_FILE, KB_INDEX_VERSION,
};

/// Every table/column link this module produces is an unconfirmed document mention.
pub const MENTION_STATUS_UNCONFIRMED: &str = "文档提及·未确认";
/// Note attached to a document whose frontmatter never declared where it came from.
pub const SOURCE_UNDECLARED_NOTE: &str = "来源未声明";
const MARKDOWN_SUFFIXES: [&str; 2] = ["md", "markdown"];
const SNIPPET_RADIUS: usize = 70;
const SNIPPETS_PER_HIT: usize = 2;

/// What a Markdown document declares itself to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceType {
    TableDoc,
    EtlSql,
    BusinessNote,
    Other,
}

impl SourceType {
    pub const ALL: &'static [Self] = &[
        Self::TableDoc,
        Self::EtlSql,
        Self::BusinessNote,
        Self::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::TableDoc => "table_doc",
            Self::EtlSql => "etl_sql",
            Self::BusinessNote => "business_note",
            Self::Other => "other",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::TableDoc => "表文档",
            Self::EtlSql => "ETL 加工 SQL",
            Self::BusinessNote => "业务说明",
            Self::Other => "其他",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let normalized = value.trim().to_ascii_lowercase().replace(['-', ' '], "_");
        match normalized.as_str() {
            "table_doc" | "tabledoc" | "table_document" | "表文档" | "表说明" => {
                Some(Self::TableDoc)
            }
            "etl_sql" | "etl" | "sql" | "etl_sql_doc" | "etl加工sql" | "etl加工说明" => {
                Some(Self::EtlSql)
            }
            "business_note" | "business" | "note" | "业务说明" | "业务口径" => {
                Some(Self::BusinessNote)
            }
            "other" | "unknown" | "其他" => Some(Self::Other),
            _ => None,
        }
    }
}

/// One stored content version of one document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KbDocument {
    pub id: String,
    pub source_type: SourceType,
    pub source_type_declared: bool,
    pub source_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declared_source_path: Option<String>,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_mtime: Option<String>,
    pub ingested_at: String,
    pub title: String,
    pub body: String,
    pub tokens: Vec<String>,
    pub mentions: Vec<Mention>,
    pub current: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

impl KbDocument {
    /// True when the frontmatter never declared the source, so the type stays `other`.
    pub fn source_undeclared(&self) -> bool {
        !self.source_type_declared
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IngestStatus {
    Ingested,
    NewVersion,
    Unchanged,
    Duplicate,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IngestFile {
    pub path: String,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub status: IngestStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Default, Clone, Copy)]
struct Tally {
    ingested: usize,
    new_versions: usize,
    unchanged: usize,
    duplicates: usize,
    failed: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IngestOutcome {
    pub scanned: usize,
    pub ingested: usize,
    pub new_versions: usize,
    pub unchanged: usize,
    pub duplicates: usize,
    pub failed: usize,
    pub document_count: usize,
    pub version_count: usize,
    pub token_count: usize,
    pub kb_dir: String,
    pub files: Vec<IngestFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KbIndexSummary {
    pub document_count: usize,
    pub version_count: usize,
    pub token_count: usize,
    pub kb_dir: String,
    pub generated_at: String,
}

impl From<&KbIndex> for KbIndexSummary {
    fn from(index: &KbIndex) -> Self {
        Self {
            document_count: index.document_count,
            version_count: index.version_count,
            token_count: index.token_count,
            kb_dir: String::new(),
            generated_at: index.generated_at.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHit {
    pub id: String,
    pub source_path: String,
    pub title: String,
    pub source_type: SourceType,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_mtime: Option<String>,
    pub score: u32,
    pub matched_tokens: Vec<String>,
    pub snippets: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownDocument {
    pub document: KbDocument,
    pub versions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MentionHit {
    pub id: String,
    pub source_path: String,
    pub title: String,
    pub sha256: String,
    pub mention: Mention,
}

/// Reads every Markdown file under `dir`, stores new content versions and refreshes the index.
pub fn ingest_dir(project_root: &Path, dir: &Path) -> Result<IngestOutcome, DbCanonError> {
    if !dir.is_dir() {
        return Err(DbCanonError::InvalidInput(format!(
            "摄入目录不存在或不是目录：{}",
            dir.display()
        )));
    }
    let paths = KbPaths::new(project_root);
    paths.ensure_layout()?;
    let mut index = ensure_index(&paths)?;
    let mut known: BTreeMap<String, Vec<String>> = index
        .documents
        .iter()
        .map(|document| (document.id.clone(), document.versions.clone()))
        .collect();
    let mut dirty: BTreeSet<String> = BTreeSet::new();
    let mut files = Vec::new();
    let mut tally = Tally::default();

    for path in collect_markdown(dir)? {
        let relative = relative_path(dir, &path);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                tally.failed += 1;
                files.push(IngestFile {
                    path: relative,
                    sha256: String::new(),
                    id: None,
                    status: IngestStatus::Failed,
                    note: Some(format!("读取失败：{error}")),
                });
                continue;
            }
        };
        let sha256 = sha256_hex(&bytes);
        let id = document_id(&relative);
        if paths.has_version(&sha256) {
            let existing = store::read_version(&paths, &sha256)?;
            let current = index
                .document(&existing.id)
                .map(|document| document.current_sha256.clone())
                .unwrap_or_default();
            let status = if existing.id == id && current == sha256 {
                tally.unchanged += 1;
                IngestStatus::Unchanged
            } else {
                tally.duplicates += 1;
                IngestStatus::Duplicate
            };
            files.push(IngestFile {
                path: relative,
                sha256: sha256.clone(),
                id: Some(existing.id.clone()),
                status,
                note: Some(match status {
                    IngestStatus::Unchanged => "内容与当前版本一致".to_string(),
                    _ => format!(
                        "内容已作为 {} 的版本存在（当前版本 {}）；回到旧内容请用 dbcanon kb rollback",
                        existing.id, current
                    ),
                }),
            });
            continue;
        }

        let (text, encoding_note) = match String::from_utf8(bytes) {
            Ok(text) => (text, None),
            Err(error) => (
                String::from_utf8_lossy(error.as_bytes()).into_owned(),
                Some("文件不是 UTF-8 编码，非法字节按替换字符读取".to_string()),
            ),
        };
        let (block, body) = frontmatter::split(&text);
        let parsed = block
            .map(|block| frontmatter::parse(&block))
            .unwrap_or_default();
        let mut notes = parsed.notes.clone();
        if let Some(note) = encoding_note {
            notes.push(note);
        }
        let source_type_declared = parsed.source_type.is_some();
        let source_type = parsed.source_type.unwrap_or(SourceType::Other);
        if !source_type_declared {
            notes.push(SOURCE_UNDECLARED_NOTE.to_string());
        }
        let body = body.trim_end().to_string();
        let title = parsed
            .title
            .clone()
            .or_else(|| first_heading(&body))
            .unwrap_or_else(|| file_stem(&path));
        let mention_list = mentions::collect(&parsed, &body);
        let tokens = index_tokens(&title, &body, &mention_list);
        let document = KbDocument {
            id: id.clone(),
            source_type,
            source_type_declared,
            source_path: relative.clone(),
            declared_source_path: parsed.declared_source_path.clone(),
            sha256: sha256.clone(),
            source_mtime: source_mtime(&path),
            ingested_at: now_iso8601(),
            title,
            body,
            tokens,
            mentions: mention_list,
            current: true,
            notes,
        };

        let is_new_version = known.contains_key(&id);
        for previous in known.get(&id).cloned().unwrap_or_default() {
            let mut stored = store::read_version(&paths, &previous)?;
            if stored.current {
                stored.current = false;
                store::write_version(&paths, &stored)?;
            }
        }
        store::write_version(&paths, &document)?;
        known.entry(id.clone()).or_default().push(sha256.clone());
        dirty.insert(id.clone());
        if is_new_version {
            tally.new_versions += 1;
        } else {
            tally.ingested += 1;
        }
        files.push(IngestFile {
            path: relative,
            sha256,
            id: Some(id),
            status: if is_new_version {
                IngestStatus::NewVersion
            } else {
                IngestStatus::Ingested
            },
            note: None,
        });
    }

    for id in dirty {
        refresh_document(&paths, &mut index, &id, &known)?;
    }
    store::write_index(&paths, &mut index)?;
    Ok(IngestOutcome {
        scanned: files.len(),
        ingested: tally.ingested,
        new_versions: tally.new_versions,
        unchanged: tally.unchanged,
        duplicates: tally.duplicates,
        failed: tally.failed,
        document_count: index.document_count,
        version_count: index.version_count,
        token_count: index.token_count,
        kb_dir: paths.kb_dir().display().to_string(),
        files,
    })
}

/// Documents known to the index, sorted by source path.
pub fn list_documents(project_root: &Path) -> Result<Vec<KbIndexDocument>, DbCanonError> {
    let paths = KbPaths::new(project_root);
    Ok(ensure_index(&paths)?.documents)
}

/// Full-text search over the index; each hit carries source path, digest, time and short snippets.
pub fn search_documents(
    project_root: &Path,
    query: &str,
    limit: usize,
) -> Result<Vec<SearchHit>, DbCanonError> {
    let tokens = tokenize::tokenize(query);
    if tokens.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "查询里没有可检索的词：请提供中文词或至少两个字母的英文词".to_string(),
        ));
    }
    let paths = KbPaths::new(project_root);
    let index = ensure_index(&paths)?;
    let mut scores: BTreeMap<String, u32> = BTreeMap::new();
    for token in &tokens {
        let weight = tokenize::token_weight(token);
        for id in index.documents_for_token(token) {
            *scores.entry(id.clone()).or_insert(0) += weight;
        }
    }
    let mut ranked: Vec<(String, u32)> = scores.into_iter().collect();
    ranked.sort_by(|left, right| {
        right.1.cmp(&left.1).then_with(|| {
            let left_path = index
                .document(&left.0)
                .map(|document| document.source_path.clone())
                .unwrap_or_default();
            let right_path = index
                .document(&right.0)
                .map(|document| document.source_path.clone())
                .unwrap_or_default();
            left_path.cmp(&right_path)
        })
    });
    ranked.truncate(limit);
    let mut hits = Vec::with_capacity(ranked.len());
    for (id, score) in ranked {
        let Some(entry) = index.document(&id) else {
            continue;
        };
        let document = store::read_version(&paths, &entry.current_sha256)?;
        let matched_tokens: Vec<String> = tokens
            .iter()
            .filter(|token| document.tokens.iter().any(|stored| stored == *token))
            .cloned()
            .collect();
        let mut ordered = matched_tokens.clone();
        ordered.sort_by_key(|token| std::cmp::Reverse(tokenize::token_weight(token)));
        let mut snippets = Vec::new();
        let mut taken: Vec<usize> = Vec::new();
        for minimum_weight in [2, 1] {
            if minimum_weight == 1 && !snippets.is_empty() {
                break;
            }
            for token in &ordered {
                if snippets.len() >= SNIPPETS_PER_HIT {
                    break;
                }
                if tokenize::token_weight(token) < minimum_weight {
                    continue;
                }
                let Some(position) = tokenize::find_token(&document.body, token) else {
                    continue;
                };
                if taken
                    .iter()
                    .any(|existing| existing.abs_diff(position) <= SNIPPET_RADIUS)
                {
                    continue;
                }
                taken.push(position);
                snippets.push(tokenize::snippet_around(
                    &document.body,
                    position,
                    SNIPPET_RADIUS,
                ));
            }
        }
        hits.push(SearchHit {
            id: document.id.clone(),
            source_path: document.source_path.clone(),
            title: document.title.clone(),
            source_type: document.source_type,
            sha256: document.sha256.clone(),
            source_mtime: document.source_mtime.clone(),
            score,
            matched_tokens,
            snippets,
        });
    }
    Ok(hits)
}

/// The current version of one document plus every digest stored for it.
pub fn show_document(project_root: &Path, id: &str) -> Result<ShownDocument, DbCanonError> {
    let paths = KbPaths::new(project_root);
    let index = ensure_index(&paths)?;
    let Some(entry) = index.document(id) else {
        return Err(DbCanonError::InvalidInput(format!("没有这个文档：{id}")));
    };
    let document = store::read_version(&paths, &entry.current_sha256)?;
    Ok(ShownDocument {
        document,
        versions: entry.versions.clone(),
    })
}

/// Makes an older stored version current again and rebuilds only that document's index entries.
pub fn rollback_document(
    project_root: &Path,
    id: &str,
    to_sha256: &str,
) -> Result<ShownDocument, DbCanonError> {
    let paths = KbPaths::new(project_root);
    let mut index = ensure_index(&paths)?;
    let Some(entry) = index.document(id).cloned() else {
        return Err(DbCanonError::InvalidInput(format!("没有这个文档：{id}")));
    };
    if !entry.versions.iter().any(|sha| sha == to_sha256) {
        return Err(DbCanonError::InvalidInput(format!(
            "文档 {id} 没有版本 {to_sha256}；可用版本：{}",
            entry.versions.join(", ")
        )));
    }
    if entry.current_sha256 == to_sha256 {
        return show_document(project_root, id);
    }
    let mut versions = Vec::new();
    for sha in &entry.versions {
        let mut stored = store::read_version(&paths, sha)?;
        let should_be_current = sha == to_sha256;
        if stored.current != should_be_current {
            stored.current = should_be_current;
            store::write_version(&paths, &stored)?;
        }
        versions.push(stored);
    }
    let target = versions
        .iter()
        .find(|document| document.sha256 == to_sha256)
        .cloned()
        .ok_or_else(|| DbCanonError::Io(format!("kb 文档版本不存在：{to_sha256}")))?;
    let references: Vec<&KbDocument> = versions.iter().collect();
    store::index_upsert(&mut index, &target, &references);
    store::write_index(&paths, &mut index)?;
    Ok(ShownDocument {
        document: target,
        versions: entry.versions,
    })
}

/// Rebuilds `kb/index.json` from the stored versions, restoring a missing or damaged index.
pub fn reindex(project_root: &Path) -> Result<KbIndexSummary, DbCanonError> {
    let paths = KbPaths::new(project_root);
    let mut documents = store::read_all_versions(&paths)?;
    let mut index = store::build_index(&documents);
    let current: BTreeMap<String, String> = index
        .documents
        .iter()
        .map(|entry| (entry.id.clone(), entry.current_sha256.clone()))
        .collect();
    for document in &mut documents {
        let should_be_current = current
            .get(&document.id)
            .is_some_and(|sha| sha == &document.sha256);
        if document.current != should_be_current {
            document.current = should_be_current;
            store::write_version(&paths, document)?;
        }
    }
    store::write_index(&paths, &mut index)?;
    let mut summary = KbIndexSummary::from(&index);
    summary.kb_dir = paths.kb_dir().display().to_string();
    Ok(summary)
}

/// Documents that explicitly mention a table or a table.column; never a confirmed mapping.
pub fn mentions_for(
    project_root: &Path,
    table: &str,
    column: Option<&str>,
) -> Result<Vec<MentionHit>, DbCanonError> {
    let paths = KbPaths::new(project_root);
    let index = ensure_index(&paths)?;
    let wanted_table = table.to_ascii_lowercase();
    let wanted_column = column.map(|value| value.to_ascii_lowercase());
    let mut hits = Vec::new();
    for entry in &index.documents {
        let document = store::read_version(&paths, &entry.current_sha256)?;
        for mention in &document.mentions {
            if mention.table.to_ascii_lowercase() != wanted_table {
                continue;
            }
            if let Some(wanted) = &wanted_column {
                if mention
                    .column
                    .as_ref()
                    .map(|value| value.to_ascii_lowercase())
                    != Some(wanted.clone())
                {
                    continue;
                }
            }
            hits.push(MentionHit {
                id: document.id.clone(),
                source_path: document.source_path.clone(),
                title: document.title.clone(),
                sha256: document.sha256.clone(),
                mention: mention.clone(),
            });
        }
    }
    Ok(hits)
}

fn ensure_index(paths: &KbPaths) -> Result<KbIndex, DbCanonError> {
    match store::read_index(paths) {
        Ok(Some(index)) => Ok(index),
        Ok(None) => rebuild(paths),
        Err(_) => rebuild(paths),
    }
}

fn rebuild(paths: &KbPaths) -> Result<KbIndex, DbCanonError> {
    let documents = store::read_all_versions(paths)?;
    let mut index = store::build_index(&documents);
    store::write_index(paths, &mut index)?;
    Ok(index)
}

fn refresh_document(
    paths: &KbPaths,
    index: &mut KbIndex,
    id: &str,
    known: &BTreeMap<String, Vec<String>>,
) -> Result<(), DbCanonError> {
    let shas = known.get(id).cloned().unwrap_or_default();
    let mut versions = Vec::with_capacity(shas.len());
    for sha in shas {
        versions.push(store::read_version(paths, &sha)?);
    }
    if versions.is_empty() {
        return Ok(());
    }
    let current = versions
        .iter()
        .find(|document| document.current)
        .or_else(|| {
            versions
                .iter()
                .max_by(|left, right| left.ingested_at.cmp(&right.ingested_at))
        })
        .cloned()
        .ok_or_else(|| DbCanonError::Io(format!("kb 文档版本缺失：{id}")))?;
    let references: Vec<&KbDocument> = versions.iter().collect();
    store::index_upsert(index, &current, &references);
    Ok(())
}

fn index_tokens(title: &str, body: &str, mentions: &[Mention]) -> Vec<String> {
    let mut text = String::with_capacity(title.len() + body.len() + 64);
    text.push_str(title);
    text.push('\n');
    text.push_str(body);
    for mention in mentions {
        text.push('\n');
        text.push_str(&mention.evidence);
    }
    tokenize::tokenize(&text)
}

fn collect_markdown(dir: &Path) -> Result<Vec<PathBuf>, DbCanonError> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        let entries = fs::read_dir(&current).map_err(|error| {
            DbCanonError::Io(format!("读取目录失败（{}）：{error}", current.display()))
        })?;
        for entry in entries {
            let entry = entry.map_err(|error| DbCanonError::Io(error.to_string()))?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let file_type = entry
                .file_type()
                .map_err(|error| DbCanonError::Io(error.to_string()))?;
            if file_type.is_dir() {
                pending.push(path);
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            let suffix = path
                .extension()
                .map(|value| value.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if MARKDOWN_SUFFIXES.contains(&suffix.as_str()) {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

fn relative_path(dir: &Path, path: &Path) -> String {
    path.strip_prefix(dir)
        .unwrap_or(path)
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<String>>()
        .join("/")
}

fn document_id(relative_path: &str) -> String {
    format!("doc-{}", &sha256_hex(relative_path.as_bytes())[..12])
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "未命名文档".to_string())
}

fn first_heading(body: &str) -> Option<String> {
    body.lines().find_map(|line| {
        let trimmed = line.trim_start();
        let heading = trimmed.trim_start_matches('#');
        if heading.len() == trimmed.len() || !heading.starts_with(' ') {
            return None;
        }
        let text = heading.trim();
        (!text.is_empty()).then(|| text.to_string())
    })
}

fn source_mtime(path: &Path) -> Option<String> {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .map(iso8601_utc)
}

#[cfg(test)]
mod tests;
