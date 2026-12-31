use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, UNIX_EPOCH};

use dbcanon_core::annotations::load_annotations_if_present;
use dbcanon_core::project::ProjectPaths;
use dbcanon_core::semantic_recall::expand_query_terms;
use dbcanon_types::annotations::AnnotationEntry;
use dbcanon_types::DbCanonError;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::command_result;

const INDEX_SCHEMA_VERSION: &str = "v1";
const TABLE_NOTE_COLUMN: &str = "__table__";
const DEFAULT_SEARCH_LIMIT: usize = 30;
const MAX_SEARCH_LIMIT: usize = 100;
const MAX_MATCH_TERMS: usize = 12;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogIndexInput {
    pub project_root: String,
    #[serde(default)]
    pub rebuild: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogIndexStatus {
    pub ready: bool,
    pub index_path: String,
    pub table_count: usize,
    pub column_count: usize,
    pub build_ms: u64,
    pub cached: bool,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogFtsSearchInput {
    pub project_root: String,
    pub query: String,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogIndexHit {
    pub entity_type: String,
    pub table_name: String,
    pub column_name: Option<String>,
    pub data_type: Option<String>,
    pub comment: Option<String>,
    pub note: Option<String>,
    pub rank: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogFtsSearchResult {
    pub hits: Vec<CatalogIndexHit>,
    pub elapsed_ms: u64,
    pub indexed: bool,
}

pub fn catalog_index_path(root: &Path) -> PathBuf {
    root.join(".dbcanon")
        .join(".cache")
        .join("catalog.idx.sqlite")
}

fn file_stat_token(path: &Path) -> String {
    let Ok(meta) = fs::metadata(path) else {
        return "missing".to_string();
    };
    let nanos = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}:{nanos}", meta.len())
}

fn compute_catalog_fingerprint(root: &Path, paths: &ProjectPaths) -> String {
    let snap = file_stat_token(&paths.snapshot_path());
    let ann = file_stat_token(&paths.annotations_path());
    let glossary = file_stat_token(&root.join(".dbcanon").join("glossary.yaml"));
    format!("{INDEX_SCHEMA_VERSION}|s={snap}|a={ann}|g={glossary}")
}

fn load_glossary_aliases(root: &Path) -> Vec<(String, Vec<String>)> {
    let glossary_path = root.join(".dbcanon").join("glossary.yaml");
    if !glossary_path.is_file() {
        return Vec::new();
    }
    let Ok(bundle) = dbcanon_core::standards::load_standards_bundle(root) else {
        return Vec::new();
    };
    bundle
        .glossary
        .terms
        .into_iter()
        .filter_map(|term| {
            let mut aliases = Vec::new();
            if !term.en_name.trim().is_empty() {
                aliases.push(term.en_name);
            }
            if !term.abbr.trim().is_empty() {
                aliases.push(term.abbr);
            }
            for syn in term.synonyms {
                if !syn.trim().is_empty() {
                    aliases.push(syn);
                }
            }
            if term.cn_name.trim().is_empty() || aliases.is_empty() {
                None
            } else {
                Some((term.cn_name, aliases))
            }
        })
        .collect()
}

fn open_index_conn(index_path: &Path) -> Result<Connection, DbCanonError> {
    if let Some(parent) = index_path.parent() {
        fs::create_dir_all(parent).map_err(|e| DbCanonError::Io(e.to_string()))?;
    }
    let conn = Connection::open(index_path).map_err(|e| DbCanonError::Database(e.to_string()))?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         CREATE TABLE IF NOT EXISTS index_meta (
             k TEXT PRIMARY KEY,
             v TEXT NOT NULL
         );
         CREATE VIRTUAL TABLE IF NOT EXISTS catalog_fts USING fts5(
             entity_type UNINDEXED,
             table_name,
             column_name,
             data_type UNINDEXED,
             comment,
             note,
             synonyms,
             tokenize='unicode61'
         );",
    )
    .map_err(|e| DbCanonError::Database(e.to_string()))?;
    Ok(conn)
}

fn read_meta(conn: &Connection, key: &str) -> Result<Option<String>, DbCanonError> {
    conn.query_row(
        "SELECT v FROM index_meta WHERE k = ?1",
        params![key],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .map_err(|e| DbCanonError::Database(e.to_string()))
}

fn write_meta(conn: &Connection, key: &str, value: &str) -> Result<(), DbCanonError> {
    conn.execute(
        "INSERT INTO index_meta (k, v) VALUES (?1, ?2)
         ON CONFLICT(k) DO UPDATE SET v = excluded.v",
        params![key, value],
    )
    .map_err(|e| DbCanonError::Database(e.to_string()))?;
    Ok(())
}

fn index_file_bytes(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

fn is_pure_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn contains_cjk(s: &str) -> bool {
    s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}

fn split_key_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in text.split(|c: char| !c.is_alphanumeric()) {
        let trimmed = part.trim();
        if trimmed.len() < 2 || is_pure_digits(trimmed) {
            continue;
        }
        out.push(trimmed.to_lowercase());
    }
    out
}

struct SynonymCache<'a> {
    glossary: &'a [(String, Vec<String>)],
    cache: HashMap<String, Vec<String>>,
}

impl<'a> SynonymCache<'a> {
    fn new(glossary: &'a [(String, Vec<String>)]) -> Self {
        Self {
            glossary,
            cache: HashMap::new(),
        }
    }

    fn expand_token(&mut self, token: &str) -> Vec<String> {
        if let Some(cached) = self.cache.get(token) {
            return cached.clone();
        }
        let expanded = expand_query_terms(token, self.glossary);
        let filtered: Vec<String> = expanded
            .into_iter()
            .filter(|item| !item.is_empty() && item != token)
            .collect();
        self.cache.insert(token.to_string(), filtered.clone());
        filtered
    }

    fn expand_row(&mut self, name: &str, comment: &str, note: &str) -> String {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for tok in split_key_tokens(name) {
            if seen.insert(tok.clone()) {
                out.push(tok.clone());
            }
            for syn in self.expand_token(&tok) {
                if seen.insert(syn.clone()) {
                    out.push(syn);
                }
            }
        }
        for text in [comment, note] {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                continue;
            }
            if contains_cjk(trimmed) {
                for syn in self.expand_token(trimmed) {
                    if seen.insert(syn.clone()) {
                        out.push(syn);
                    }
                }
            }
            for tok in split_key_tokens(trimmed) {
                if contains_cjk(&tok) {
                    continue;
                }
                for syn in self.expand_token(&tok) {
                    if seen.insert(syn.clone()) {
                        out.push(syn);
                    }
                }
            }
        }
        out.join(" ")
    }
}

struct AnnotationIndex {
    table_comments: HashMap<String, String>,
    table_notes: HashMap<String, String>,
    column_notes: HashMap<(String, String), String>,
}

fn build_annotation_index(entries: Vec<AnnotationEntry>) -> AnnotationIndex {
    let mut table_comments = HashMap::new();
    let mut table_notes = HashMap::new();
    let mut column_notes = HashMap::new();
    for entry in entries {
        let Some(comment) = entry.comment else {
            continue;
        };
        let trimmed = comment.trim();
        if trimmed.is_empty() {
            continue;
        }
        let table_key = entry.table.to_ascii_lowercase();
        match entry.column.as_deref() {
            None => {
                table_comments.insert(table_key, trimmed.to_string());
            }
            Some(TABLE_NOTE_COLUMN) => {
                table_notes.insert(table_key, trimmed.to_string());
            }
            Some(col) => {
                column_notes.insert((table_key, col.to_ascii_lowercase()), trimmed.to_string());
            }
        }
    }
    AnnotationIndex {
        table_comments,
        table_notes,
        column_notes,
    }
}

pub fn ensure_catalog_index(input: &CatalogIndexInput) -> Result<CatalogIndexStatus, DbCanonError> {
    let started = Instant::now();
    let root_text = input.project_root.trim();
    if root_text.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "project_root is required".to_string(),
        ));
    }
    let root = Path::new(root_text);
    let paths = ProjectPaths::new(root);
    let index_path = catalog_index_path(root);
    let index_path_str = index_path.to_string_lossy().to_string();

    if !paths.snapshot_path().is_file() {
        return Ok(CatalogIndexStatus {
            ready: false,
            index_path: index_path_str,
            table_count: 0,
            column_count: 0,
            build_ms: started.elapsed().as_millis() as u64,
            cached: false,
            bytes: index_file_bytes(&index_path),
        });
    }

    let fingerprint = compute_catalog_fingerprint(root, &paths);
    let mut conn = open_index_conn(&index_path)?;

    if !input.rebuild {
        let stored_fp = read_meta(&conn, "fingerprint")?;
        let stored_tables = read_meta(&conn, "table_count")?.and_then(|v| v.parse::<usize>().ok());
        let stored_cols = read_meta(&conn, "column_count")?.and_then(|v| v.parse::<usize>().ok());
        if stored_fp.as_deref() == Some(fingerprint.as_str()) {
            if let (Some(table_count), Some(column_count)) = (stored_tables, stored_cols) {
                return Ok(CatalogIndexStatus {
                    ready: true,
                    index_path: index_path_str,
                    table_count,
                    column_count,
                    build_ms: started.elapsed().as_millis() as u64,
                    cached: true,
                    bytes: index_file_bytes(&index_path),
                });
            }
        }
    }

    let snapshot = paths.load_snapshot()?;
    let annotations = load_annotations_if_present(&paths.annotations_path()).unwrap_or_default();
    let ann_index = build_annotation_index(annotations);
    let glossary_aliases = load_glossary_aliases(root);
    let mut syn_cache = SynonymCache::new(&glossary_aliases);

    let mut table_count = 0usize;
    let mut column_count = 0usize;

    let tx = conn
        .transaction()
        .map_err(|e| DbCanonError::Database(e.to_string()))?;
    tx.execute("DELETE FROM catalog_fts", [])
        .map_err(|e| DbCanonError::Database(e.to_string()))?;
    {
        let mut stmt = tx
            .prepare(
                "INSERT INTO catalog_fts (entity_type, table_name, column_name, data_type, comment, note, synonyms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )
            .map_err(|e| DbCanonError::Database(e.to_string()))?;

        for table in &snapshot.catalog.tables {
            table_count += 1;
            let table_key = table.name.to_ascii_lowercase();
            let table_comment = table
                .comment
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| ann_index.table_comments.get(&table_key).map(String::as_str))
                .unwrap_or("");
            let table_note = ann_index
                .table_notes
                .get(&table_key)
                .map(String::as_str)
                .unwrap_or("");
            let table_synonyms = syn_cache.expand_row(&table.name, table_comment, table_note);

            stmt.execute(params![
                "table",
                &table.name,
                "",
                &table.kind,
                table_comment,
                table_note,
                table_synonyms
            ])
            .map_err(|e| DbCanonError::Database(e.to_string()))?;

            for col in &table.columns {
                column_count += 1;
                let col_key = (table_key.clone(), col.name.to_ascii_lowercase());
                let col_comment = col.comment.as_deref().unwrap_or("");
                let col_note = ann_index
                    .column_notes
                    .get(&col_key)
                    .map(String::as_str)
                    .unwrap_or("");
                let col_synonyms = syn_cache.expand_row(&col.name, col_comment, col_note);

                stmt.execute(params![
                    "column",
                    &table.name,
                    &col.name,
                    &col.data_type,
                    col_comment,
                    col_note,
                    col_synonyms
                ])
                .map_err(|e| DbCanonError::Database(e.to_string()))?;
            }
        }
    }

    tx.execute(
        "INSERT INTO index_meta (k, v) VALUES ('fingerprint', ?1)
         ON CONFLICT(k) DO UPDATE SET v = excluded.v",
        params![fingerprint],
    )
    .map_err(|e| DbCanonError::Database(e.to_string()))?;
    tx.execute(
        "INSERT INTO index_meta (k, v) VALUES ('table_count', ?1)
         ON CONFLICT(k) DO UPDATE SET v = excluded.v",
        params![table_count.to_string()],
    )
    .map_err(|e| DbCanonError::Database(e.to_string()))?;
    tx.execute(
        "INSERT INTO index_meta (k, v) VALUES ('column_count', ?1)
         ON CONFLICT(k) DO UPDATE SET v = excluded.v",
        params![column_count.to_string()],
    )
    .map_err(|e| DbCanonError::Database(e.to_string()))?;

    tx.commit()
        .map_err(|e| DbCanonError::Database(e.to_string()))?;

    write_meta(&conn, "updated_at_ms", &now_millis().to_string())?;

    Ok(CatalogIndexStatus {
        ready: true,
        index_path: index_path_str,
        table_count,
        column_count,
        build_ms: started.elapsed().as_millis() as u64,
        cached: false,
        bytes: index_file_bytes(&index_path),
    })
}

fn now_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn sanitize_fts_term(raw: &str) -> String {
    raw.chars()
        .filter(|c| {
            !matches!(
                c,
                '"' | '*' | '(' | ')' | ':' | '-' | '+' | '^' | '{' | '}' | '[' | ']' | '~' | '\\'
            )
        })
        .collect::<String>()
        .trim()
        .to_lowercase()
}

fn build_fts_match_query(
    query: &str,
    glossary_aliases: &[(String, Vec<String>)],
) -> Option<String> {
    let mut terms = Vec::new();
    let mut seen = HashSet::new();

    for piece in query.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '"' | '*'
                    | '('
                    | ')'
                    | ':'
                    | '-'
                    | '+'
                    | '^'
                    | '{'
                    | '}'
                    | '['
                    | ']'
                    | '~'
                    | '\\'
                    | ','
                    | ';'
                    | '/'
                    | '|'
            )
    }) {
        let cleaned = sanitize_fts_term(piece);
        if !cleaned.is_empty() && seen.insert(cleaned.clone()) {
            terms.push(cleaned);
        }
    }

    for expanded in expand_query_terms(query, glossary_aliases) {
        let cleaned = sanitize_fts_term(&expanded);
        if !cleaned.is_empty() && seen.insert(cleaned.clone()) {
            terms.push(cleaned);
        }
    }

    if terms.is_empty() {
        return None;
    }

    terms.truncate(MAX_MATCH_TERMS);
    let clauses: Vec<String> = terms.into_iter().map(|t| format!("\"{t}\"*")).collect();
    Some(clauses.join(" OR "))
}

pub fn search_catalog_fts(
    input: &CatalogFtsSearchInput,
) -> Result<CatalogFtsSearchResult, DbCanonError> {
    let started = Instant::now();
    let root_text = input.project_root.trim();
    if root_text.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "project_root is required".to_string(),
        ));
    }

    let status = ensure_catalog_index(&CatalogIndexInput {
        project_root: root_text.to_string(),
        rebuild: false,
    })?;
    if !status.ready {
        return Ok(CatalogFtsSearchResult {
            hits: Vec::new(),
            elapsed_ms: started.elapsed().as_millis() as u64,
            indexed: false,
        });
    }

    let root = Path::new(root_text);
    let glossary_aliases = load_glossary_aliases(root);
    let Some(match_query) = build_fts_match_query(&input.query, &glossary_aliases) else {
        return Ok(CatalogFtsSearchResult {
            hits: Vec::new(),
            elapsed_ms: started.elapsed().as_millis() as u64,
            indexed: true,
        });
    };

    let limit = input
        .limit
        .unwrap_or(DEFAULT_SEARCH_LIMIT)
        .clamp(1, MAX_SEARCH_LIMIT) as i64;
    let conn = open_index_conn(Path::new(&status.index_path))?;

    let mut stmt = conn
        .prepare(
            "SELECT entity_type, table_name, column_name, data_type, comment, note, bm25(catalog_fts)
             FROM catalog_fts
             WHERE catalog_fts MATCH ?1
             ORDER BY bm25(catalog_fts) ASC
             LIMIT ?2",
        )
        .map_err(|e| DbCanonError::Database(e.to_string()))?;

    let rows = stmt
        .query_map(params![match_query, limit], |row| {
            let col: String = row.get(2)?;
            let dtype: String = row.get(3)?;
            let comment: String = row.get(4)?;
            let note: String = row.get(5)?;
            Ok(CatalogIndexHit {
                entity_type: row.get(0)?,
                table_name: row.get(1)?,
                column_name: if col.is_empty() { None } else { Some(col) },
                data_type: if dtype.is_empty() { None } else { Some(dtype) },
                comment: if comment.is_empty() {
                    None
                } else {
                    Some(comment)
                },
                note: if note.is_empty() { None } else { Some(note) },
                rank: row.get(6)?,
            })
        })
        .map_err(|e| DbCanonError::Database(e.to_string()))?;

    let mut hits = Vec::new();
    for row in rows {
        hits.push(row.map_err(|e| DbCanonError::Database(e.to_string()))?);
    }

    Ok(CatalogFtsSearchResult {
        hits,
        elapsed_ms: started.elapsed().as_millis() as u64,
        indexed: true,
    })
}

#[tauri::command]
pub fn catalog_index_status(input: CatalogIndexInput) -> Result<CatalogIndexStatus, String> {
    command_result(|| ensure_catalog_index(&input))
}

#[tauri::command]
pub fn catalog_fts_search(input: CatalogFtsSearchInput) -> Result<CatalogFtsSearchResult, String> {
    command_result(|| search_catalog_fts(&input))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_core::project::ProjectMeta;
    use dbcanon_types::{Catalog, ColumnMeta, DriverKind, ScanSnapshot, TableMeta};

    fn temp_project_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dbcanon-cat-idx-{}-{}-{}",
            label,
            std::process::id(),
            now_millis()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn save_snapshot(dir: &Path, tables: Vec<TableMeta>) {
        let paths = ProjectPaths::new(dir);
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                tables,
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        paths
            .save_scan_inputs(
                &ProjectMeta::new(DriverKind::Sqlite),
                &snapshot,
                &dbcanon_core::project::StoredSqlDocuments::default(),
            )
            .unwrap();
    }

    #[test]
    fn fts5_index_caches_and_recalls_bilingual_terms() {
        let dir = temp_project_dir("bilingual");
        save_snapshot(
            &dir,
            vec![
                TableMeta {
                    name: "ads_member_repurchase".to_string(),
                    kind: "table".to_string(),
                    comment: Some("会员复购汇总表".to_string()),
                    columns: vec![
                        ColumnMeta {
                            name: "member_id".to_string(),
                            data_type: "bigint".to_string(),
                            nullable: false,
                            comment: Some("会员ID".to_string()),
                            primary_key: true,
                            unique: true,
                            comment_source: None,
                        },
                        ColumnMeta {
                            name: "repurchase_rate".to_string(),
                            data_type: "decimal(10,4)".to_string(),
                            nullable: true,
                            comment: Some("复购率".to_string()),
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                    ],
                },
                TableMeta {
                    name: "dwd_order_detail".to_string(),
                    kind: "table".to_string(),
                    comment: Some("订单明细表".to_string()),
                    columns: vec![ColumnMeta {
                        name: "order_id".to_string(),
                        data_type: "bigint".to_string(),
                        nullable: false,
                        comment: Some("订单编号".to_string()),
                        primary_key: true,
                        unique: true,
                        comment_source: None,
                    }],
                },
            ],
        );

        let root_str = dir.to_string_lossy().to_string();
        let first = ensure_catalog_index(&CatalogIndexInput {
            project_root: root_str.clone(),
            rebuild: false,
        })
        .unwrap();
        assert!(first.ready);
        assert!(!first.cached);
        assert_eq!(first.table_count, 2);
        assert_eq!(first.column_count, 3);
        assert!(catalog_index_path(&dir).is_file());

        let second = ensure_catalog_index(&CatalogIndexInput {
            project_root: root_str.clone(),
            rebuild: false,
        })
        .unwrap();
        assert!(second.ready);
        assert!(second.cached);
        assert_eq!(second.table_count, 2);
        assert_eq!(second.column_count, 3);

        let res = search_catalog_fts(&CatalogFtsSearchInput {
            project_root: root_str.clone(),
            query: "复购".to_string(),
            limit: Some(10),
        })
        .unwrap();
        assert!(res.indexed);
        assert!(res
            .hits
            .iter()
            .any(|h| h.table_name == "ads_member_repurchase"));

        let punct = search_catalog_fts(&CatalogFtsSearchInput {
            project_root: root_str,
            query: "a-b:c\"d".to_string(),
            limit: Some(10),
        })
        .unwrap();
        assert!(punct.indexed);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fts5_large_catalog_5000_tables_benchmark() {
        let dir = temp_project_dir("bench5000");
        let mut tables = Vec::with_capacity(5000);
        for i in 0..5000 {
            let name = if i == 4321 {
                "ads_member_repurchase_target".to_string()
            } else {
                format!("dwd_biz_record_{i:04}")
            };
            let columns = (0..5)
                .map(|c| ColumnMeta {
                    name: format!("col_{c}"),
                    data_type: "varchar(64)".to_string(),
                    nullable: true,
                    comment: if i == 4321 && c == 0 {
                        Some("会员复购目标指标".to_string())
                    } else {
                        Some(format!("业务字段{c}"))
                    },
                    primary_key: c == 0,
                    unique: c == 0,
                    comment_source: None,
                })
                .collect();
            tables.push(TableMeta {
                name,
                kind: "table".to_string(),
                comment: if i == 4321 {
                    Some("核心复购汇总".to_string())
                } else {
                    Some("业务明细".to_string())
                },
                columns,
            });
        }
        save_snapshot(&dir, tables);

        let root_str = dir.to_string_lossy().to_string();
        let built = ensure_catalog_index(&CatalogIndexInput {
            project_root: root_str.clone(),
            rebuild: false,
        })
        .unwrap();
        assert!(built.ready);
        assert!(!built.cached);
        assert_eq!(built.table_count, 5000);
        assert_eq!(built.column_count, 25000);

        let cached = ensure_catalog_index(&CatalogIndexInput {
            project_root: root_str.clone(),
            rebuild: false,
        })
        .unwrap();
        assert!(cached.ready);
        assert!(cached.cached);

        let search = search_catalog_fts(&CatalogFtsSearchInput {
            project_root: root_str,
            query: "复购".to_string(),
            limit: Some(20),
        })
        .unwrap();
        assert!(search.indexed);
        assert!(search
            .hits
            .iter()
            .any(|h| h.table_name == "ads_member_repurchase_target"));

        let _ = fs::remove_dir_all(&dir);
    }
}
