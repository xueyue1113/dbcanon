use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use dbcanon_kb::chunker::{chunk_document, ChunkOptions, DocumentChunk};
use dbcanon_kb::config::{load_kb_config, KnowledgeSourcesConfig, SourceKind};
use dbcanon_kb::drift::{detect_conflicting_docs, detect_doc_schema_drift};
use dbcanon_kb::index::Bm25Index;
use dbcanon_kb::parser::parse_document;
use dbcanon_kb::scanner::scan_kb_secrets;
use dbcanon_storage::backend::unix_now_ms;
use dbcanon_storage::cache::OfflineCache;
use dbcanon_storage::config::{
    load_storage_config, validate_config_security, StorageConfig, StorageKind,
};
use dbcanon_storage::local::LocalFsBackend;
use dbcanon_storage::manifest::{export_manifest, save_manifest, SanitizedKbSource};
use dbcanon_storage::sync::{check_storage_health, migrate_local_to_target, HealthStatus};
use serde::Serialize;

use crate::CliResult;

#[derive(Debug, Subcommand)]
pub enum StorageCommand {
    #[command(
        about = "Show configured storage mounts, routes, cache status, and security findings."
    )]
    Status {
        #[arg(long, default_value = ".")]
        project_dir: String,
    },
    #[command(about = "Probe storage mount health and report security warnings.")]
    Test {
        #[arg(long, default_value = ".")]
        project_dir: String,
        #[arg(long)]
        mount: Option<String>,
    },
    #[command(about = "Report offline cache dirty queue and local sync health.")]
    Sync {
        #[arg(long, default_value = ".")]
        project_dir: String,
    },
    #[command(about = "Migrate files from one local storage directory to another.")]
    Migrate {
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
        #[arg(long, default_value_t = false)]
        dry_run: bool,
    },
    #[command(about = "Export sanitized .dbcanon-workspace.json without secrets.")]
    ExportManifest {
        #[arg(long, default_value = ".")]
        project_dir: String,
        #[arg(long)]
        out: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum KbSourceCommand {
    #[command(about = "Scan local knowledge source documents for secrets and PII.")]
    Scan {
        #[arg(long, default_value = ".")]
        project_dir: String,
    },
    #[command(about = "Parse, chunk, and BM25-index local knowledge source documents.")]
    Index {
        #[arg(long, default_value = ".")]
        project_dir: String,
        #[arg(long)]
        query: Option<String>,
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
    #[command(about = "Check knowledge docs for schema drift and conflicting titles.")]
    Doctor {
        #[arg(long, default_value = ".")]
        project_dir: String,
    },
}

#[derive(Debug, Clone, Args)]
pub struct DoctorBloatArgs {
    #[arg(long, default_value = ".")]
    pub project_dir: String,
}

#[derive(Debug, Serialize)]
struct BloatDirStat {
    path: String,
    exists: bool,
    file_count: usize,
    bytes: u64,
    orphan_tmp_files: usize,
}

fn storage_config_path(project_dir: &Path) -> PathBuf {
    project_dir.join(".dbcanon").join("storage.yaml")
}

fn kb_config_path(project_dir: &Path) -> PathBuf {
    project_dir.join(".dbcanon").join("knowledge-sources.yaml")
}

fn cache_dir_path(project_dir: &Path) -> PathBuf {
    project_dir.join(".dbcanon").join("cache")
}

pub(crate) fn kb_index_path(project_dir: &Path) -> PathBuf {
    cache_dir_path(project_dir).join("kb-bm25.json")
}

fn load_storage_or_default(project_dir: &Path) -> StorageConfig {
    let path = storage_config_path(project_dir);
    if path.exists() {
        load_storage_config(&path).unwrap_or_default()
    } else {
        StorageConfig::default()
    }
}

pub(crate) fn load_kb_or_default(project_dir: &Path) -> KnowledgeSourcesConfig {
    let path = kb_config_path(project_dir);
    if path.exists() {
        load_kb_config(&path).unwrap_or_default()
    } else {
        KnowledgeSourcesConfig::default()
    }
}

fn is_supported_doc(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "md" | "markdown" | "txt" | "csv" | "json"
    )
}

fn collect_files_recursive(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files_recursive(&path, out);
        } else if path.is_file() && is_supported_doc(&path) {
            out.push(path);
        }
    }
}

pub(crate) fn resolve_source_dir(project_dir: &Path, uri: &str) -> PathBuf {
    let stripped = uri.strip_prefix("file://").unwrap_or(uri);
    let candidate = PathBuf::from(stripped);
    if candidate.is_absolute() {
        candidate
    } else {
        project_dir.join(candidate)
    }
}

fn collect_local_kb_files(project_dir: &Path, config: &KnowledgeSourcesConfig) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for source in &config.sources {
        if !source.enabled || source.kind != SourceKind::LocalDir {
            continue;
        }
        let dir = resolve_source_dir(project_dir, &source.uri);
        if dir.is_dir() {
            collect_files_recursive(&dir, &mut files);
        } else if dir.is_file() && is_supported_doc(&dir) {
            files.push(dir);
        }
    }
    files.sort();
    files
}

fn collect_chunks(
    project_dir: &Path,
    config: &KnowledgeSourcesConfig,
) -> (Vec<DocumentChunk>, usize) {
    let files = collect_local_kb_files(project_dir, config);
    let options = ChunkOptions::default();
    let mut all_chunks = Vec::new();
    let mut parsed_docs = 0usize;
    for path in files {
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let display_path = path
            .strip_prefix(project_dir)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if let Ok(doc) = parse_document(&display_path, &content) {
            all_chunks.extend(chunk_document(&doc, &options));
            parsed_docs += 1;
        }
    }
    (all_chunks, parsed_docs)
}

fn load_catalog_tables_and_columns(
    project_dir: &Path,
) -> (Vec<String>, BTreeMap<String, Vec<String>>) {
    let mut tables = Vec::new();
    let mut columns = BTreeMap::new();
    let snapshot_path = project_dir.join("snapshot.json");
    if snapshot_path.exists() {
        if let Ok(raw) = fs::read_to_string(&snapshot_path) {
            if let Ok(snap) = serde_json::from_str::<dbcanon_types::ScanSnapshot>(&raw) {
                for table in snap.catalog.tables {
                    let col_names: Vec<String> =
                        table.columns.into_iter().map(|c| c.name).collect();
                    columns.insert(table.name.clone(), col_names);
                    tables.push(table.name);
                }
                return (tables, columns);
            }
        }
    }
    let schema_path = project_dir.join("schema.json");
    if schema_path.exists() {
        if let Ok(raw) = fs::read_to_string(&schema_path) {
            if let Ok(schema_tables) =
                serde_json::from_str::<Vec<dbcanon_types::schema::SchemaTable>>(&raw)
            {
                for table in schema_tables {
                    let col_names: Vec<String> =
                        table.columns.into_iter().map(|c| c.name).collect();
                    columns.insert(table.name.clone(), col_names);
                    tables.push(table.name);
                }
            }
        }
    }
    (tables, columns)
}

fn stat_directory(path: &Path) -> BloatDirStat {
    if !path.exists() {
        return BloatDirStat {
            path: path.to_string_lossy().into_owned(),
            exists: false,
            file_count: 0,
            bytes: 0,
            orphan_tmp_files: 0,
        };
    }
    let mut file_count = 0usize;
    let mut bytes = 0u64;
    let mut orphan_tmp_files = 0usize;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let entry_path = entry.path();
            if entry_path.is_dir() {
                stack.push(entry_path);
            } else if let Ok(meta) = entry.metadata() {
                file_count += 1;
                bytes += meta.len();
                let name = entry_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                if name.contains(".tmp-") || name.ends_with(".tmp") {
                    orphan_tmp_files += 1;
                }
            }
        }
    }
    BloatDirStat {
        path: path.to_string_lossy().into_owned(),
        exists: true,
        file_count,
        bytes,
        orphan_tmp_files,
    }
}

pub fn run_storage(runtime: &tokio::runtime::Runtime, command: StorageCommand) -> CliResult {
    match command {
        StorageCommand::Status { project_dir } => {
            let root = PathBuf::from(&project_dir);
            let config = load_storage_or_default(&root);
            let findings = validate_config_security(&config);
            let cache_dir = cache_dir_path(&root);
            let dirty_count = if cache_dir.exists() {
                OfflineCache::new(&cache_dir)
                    .and_then(|c| c.list_dirty())
                    .map(|d| d.len())
                    .unwrap_or(0)
            } else {
                0
            };
            let payload = serde_json::json!({
                "project_dir": project_dir,
                "config_exists": storage_config_path(&root).exists(),
                "mount_count": config.mounts.len(),
                "mounts": config.mounts,
                "routes": config.routes,
                "default_mount": config.default_mount,
                "cache_dir_exists": cache_dir.exists(),
                "dirty_queue_count": dirty_count,
                "security_findings": findings,
            });
            println!("{}", serde_json::to_string_pretty(&payload)?);
        }
        StorageCommand::Test { project_dir, mount } => {
            let root = PathBuf::from(&project_dir);
            let config = load_storage_or_default(&root);
            let findings = validate_config_security(&config);
            let mut checks = Vec::new();
            for item in &config.mounts {
                if let Some(ref target_id) = mount {
                    if item.id != *target_id {
                        continue;
                    }
                }
                let status = if item.kind == StorageKind::Local {
                    let target_root = resolve_source_dir(&root, &item.uri);
                    match LocalFsBackend::new(item.id.clone(), &target_root) {
                        Ok(backend) => runtime.block_on(check_storage_health(&backend, "")),
                        Err(err) => HealthStatus {
                            mount_id: item.id.clone(),
                            kind: item.kind,
                            ok: false,
                            latency_ms: 0,
                            message: err.to_string(),
                        },
                    }
                } else {
                    HealthStatus {
                        mount_id: item.id.clone(),
                        kind: item.kind,
                        ok: true,
                        latency_ms: 0,
                        message: "remote probe skipped (offline mode)".to_string(),
                    }
                };
                checks.push(status);
            }
            let payload = serde_json::json!({
                "checks": checks,
                "security_findings": findings,
            });
            println!("{}", serde_json::to_string_pretty(&payload)?);
        }
        StorageCommand::Sync { project_dir } => {
            let root = PathBuf::from(&project_dir);
            let cache_dir = cache_dir_path(&root);
            let cache = OfflineCache::new(&cache_dir)?;
            let dirty = cache.list_dirty()?;
            let payload = serde_json::json!({
                "project_dir": project_dir,
                "cache_dir": cache_dir.to_string_lossy(),
                "healthy": true,
                "dirty_count": dirty.len(),
                "dirty_entries": dirty,
            });
            println!("{}", serde_json::to_string_pretty(&payload)?);
        }
        StorageCommand::Migrate { from, to, dry_run } => {
            let source = LocalFsBackend::new("source", Path::new(&from))?;
            let target = LocalFsBackend::new("target", Path::new(&to))?;
            let report =
                runtime.block_on(migrate_local_to_target(&source, &target, "", dry_run))?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        StorageCommand::ExportManifest { project_dir, out } => {
            let root = PathBuf::from(&project_dir);
            let storage = load_storage_or_default(&root);
            let kb = load_kb_or_default(&root);
            let sanitized_kb: Vec<SanitizedKbSource> = kb
                .sources
                .into_iter()
                .map(|s| SanitizedKbSource {
                    id: s.id,
                    kind: serde_json::to_string(&s.kind)
                        .unwrap_or_else(|_| "local-dir".to_string())
                        .trim_matches('"')
                        .to_string(),
                    uri: s.uri,
                    classification: format!("{:?}", s.classification),
                    readonly: s.readonly,
                    include_globs: s.include_globs,
                    exclude_globs: s.exclude_globs,
                })
                .collect();
            let name = root
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("workspace");
            let manifest = export_manifest(name, &storage, sanitized_kb, unix_now_ms());
            save_manifest(Path::new(&out), &manifest)?;
            println!("{}", serde_json::to_string_pretty(&manifest)?);
        }
    }
    Ok(())
}

pub fn run_kb_source(command: KbSourceCommand) -> CliResult {
    match command {
        KbSourceCommand::Scan { project_dir } => {
            let root = PathBuf::from(&project_dir);
            let config = load_kb_or_default(&root);
            let files = collect_local_kb_files(&root, &config);
            let mut results = Vec::new();
            let mut total_findings = 0usize;
            for path in &files {
                let Ok(content) = fs::read_to_string(path) else {
                    continue;
                };
                let findings = scan_kb_secrets(&content);
                if !findings.is_empty() {
                    total_findings += findings.len();
                    let rel = path
                        .strip_prefix(&root)
                        .unwrap_or(path)
                        .to_string_lossy()
                        .replace('\\', "/");
                    results.push(serde_json::json!({
                        "file": rel,
                        "findings": findings,
                    }));
                }
            }
            let payload = serde_json::json!({
                "scanned_files": files.len(),
                "total_findings": total_findings,
                "files": results,
            });
            println!("{}", serde_json::to_string_pretty(&payload)?);
        }
        KbSourceCommand::Index {
            project_dir,
            query,
            limit,
        } => {
            let root = PathBuf::from(&project_dir);
            let config = load_kb_or_default(&root);
            let (chunks, doc_count) = collect_chunks(&root, &config);
            let mut index = Bm25Index::new();
            let updated = index.upsert_chunks(chunks);
            let index_file = kb_index_path(&root);
            index.save_json(&index_file)?;
            let hits = query
                .as_deref()
                .map(|q| index.search(q, limit))
                .unwrap_or_default();
            let payload = serde_json::json!({
                "documents_indexed": doc_count,
                "chunks_total": index.len(),
                "chunks_updated": updated,
                "index_path": index_file.to_string_lossy(),
                "query": query,
                "hits": hits,
            });
            println!("{}", serde_json::to_string_pretty(&payload)?);
        }
        KbSourceCommand::Doctor { project_dir } => {
            let root = PathBuf::from(&project_dir);
            let config = load_kb_or_default(&root);
            let (chunks, doc_count) = collect_chunks(&root, &config);
            let (tables, columns) = load_catalog_tables_and_columns(&root);
            let schema_drift = detect_doc_schema_drift(&chunks, &tables, &columns);
            let conflicting_docs = detect_conflicting_docs(&chunks);
            let payload = serde_json::json!({
                "documents_checked": doc_count,
                "schema_tables_loaded": tables.len(),
                "schema_drift_count": schema_drift.len(),
                "schema_drift": schema_drift,
                "conflicting_docs_count": conflicting_docs.len(),
                "conflicting_docs": conflicting_docs,
            });
            println!("{}", serde_json::to_string_pretty(&payload)?);
        }
    }
    Ok(())
}

pub fn run_doctor_bloat(args: DoctorBloatArgs) -> CliResult {
    let root = PathBuf::from(&args.project_dir);
    let targets = [
        root.join(".dbcanon").join("cache"),
        root.join(".dbcanon").join("tmp"),
        root.join("archives"),
    ];
    let stats: Vec<BloatDirStat> = targets.iter().map(|p| stat_directory(p)).collect();
    let total_bytes: u64 = stats.iter().map(|s| s.bytes).sum();
    let total_orphans: usize = stats.iter().map(|s| s.orphan_tmp_files).sum();
    let mut hints = Vec::new();
    if total_orphans > 0 {
        hints.push(format!(
            "Found {total_orphans} orphan temporary file(s); remove *.tmp-* files when idle."
        ));
    }
    if total_bytes > 100 * 1024 * 1024 {
        hints.push(
            "Cache/archive footprint exceeds 100 MiB; consider pruning old snapshots or rebuilding cache."
                .to_string(),
        );
    }
    if hints.is_empty() {
        hints.push("Disk usage looks clean.".to_string());
    }
    let payload = serde_json::json!({
        "project_dir": args.project_dir,
        "total_bytes": total_bytes,
        "orphan_tmp_files": total_orphans,
        "directories": stats,
        "hints": hints,
    });
    println!("{}", serde_json::to_string_pretty(&payload)?);
    Ok(())
}
