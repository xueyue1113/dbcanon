use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_eval::benchmark::{run_synthetic_benchmark, BenchmarkReport};
use dbcanon_kb::chunker::{chunk_document, ChunkOptions};
use dbcanon_kb::config::{load_kb_config, SourceKind};
use dbcanon_kb::index::{Bm25Index, SearchHit};
use dbcanon_kb::parser::parse_document;
use dbcanon_plugin::manifest::{load_plugins_config, PluginsConfig};
use dbcanon_plugin::schema_lock::{
    check_schema_compatibility, generate_default_schema_lock, load_schema_lock, SchemaCompatReport,
};
use dbcanon_storage::config::{
    load_storage_config, validate_config_security, SecurityFinding, SecuritySeverity, StorageKind,
};
use serde::{Deserialize, Serialize};

const MAX_KB_FILES: usize = 500;
const MAX_KB_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_BENCHMARK_TABLES: usize = 50_000;
const MAX_BENCHMARK_COLS_PER_TABLE: usize = 100;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StudioToolSummary {
    pub count: usize,
    pub categories: Vec<String>,
    pub ai_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StudioSanitizePayload {
    pub text: String,
    pub redactions_count: usize,
    pub verified_zero_leak: bool,
    pub ai_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StudioMountHealth {
    pub id: String,
    pub kind: StorageKind,
    pub uri: String,
    pub readonly: bool,
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StudioStorageHealthPayload {
    pub configured: bool,
    pub config_path: String,
    pub mount_count: usize,
    pub route_count: usize,
    pub mounts: Vec<StudioMountHealth>,
    pub security_findings: Vec<SecurityFinding>,
    pub healthy: bool,
}

fn require_project_dir(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("project_dir is required".to_string());
    }
    Ok(PathBuf::from(trimmed))
}

#[cfg(not(feature = "ai"))]
fn fallback_categories() -> Vec<String> {
    [
        "ai_workflow",
        "architecture",
        "catalog",
        "governance",
        "knowledge",
        "lineage",
        "metrics",
        "quality",
        "query",
        "security",
        "semantics",
        "standards",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

#[cfg(not(feature = "ai"))]
fn fallback_redact_private_keys(input: &str) -> (String, usize) {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    let mut count = 0usize;
    while let Some(start) = rest.find("-----BEGIN ") {
        out.push_str(&rest[..start]);
        let after_start = &rest[start..];
        if let Some(end_marker) = after_start.find("-----END ") {
            let tail = &after_start[end_marker..];
            let block_end = tail
                .get("-----END ".len()..)
                .and_then(|s| s.find("-----"))
                .map(|p| end_marker + "-----END ".len() + p + 5)
                .unwrap_or(after_start.len());
            out.push_str("[REDACTED_PRIVATE_KEY]");
            count += 1;
            rest = &after_start[block_end..];
        } else {
            out.push_str("[REDACTED_PRIVATE_KEY]");
            count += 1;
            rest = "";
        }
    }
    out.push_str(rest);
    (out, count)
}

#[cfg(not(feature = "ai"))]
fn fallback_redact_db_urls(input: &str) -> (String, usize) {
    let schemes = [
        "jdbc:",
        "postgres://",
        "postgresql://",
        "mysql://",
        "redis://",
        "rediss://",
        "mongodb://",
        "mongodb+srv://",
        "sqlserver://",
        "oracle://",
        "clickhouse://",
    ];
    let mut out = String::with_capacity(input.len());
    let mut count = 0usize;
    let mut i = 0usize;
    let lower = input.to_ascii_lowercase();
    while i < input.len() {
        if schemes.iter().any(|s| lower[i..].starts_with(*s)) {
            let end_rel = input[i..]
                .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ';' | ')' | ']'))
                .unwrap_or(input.len() - i);
            out.push_str("[REDACTED_DB_URL]");
            count += 1;
            i += end_rel;
            continue;
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    (out, count)
}

#[cfg(not(feature = "ai"))]
fn is_secret_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')
}

#[cfg(not(feature = "ai"))]
fn fallback_redact_prefixed_tokens(input: &str) -> (String, usize) {
    let prefixes: &[(&str, usize, &str)] = &[
        ("sk-", 16, "[REDACTED_API_KEY]"),
        ("AKIA", 16, "[REDACTED_ACCESS_KEY]"),
        ("ghp_", 16, "[REDACTED_TOKEN]"),
    ];
    let mut out = String::with_capacity(input.len());
    let mut count = 0usize;
    let mut i = 0usize;
    while i < input.len() {
        let boundary_ok = i == 0
            || !input[..i]
                .chars()
                .next_back()
                .is_some_and(is_secret_token_char);
        let mut replaced = false;
        if boundary_ok {
            for &(prefix, min_tail, replacement) in prefixes {
                if let Some(after) = input[i..].strip_prefix(prefix) {
                    let tail_len = after
                        .chars()
                        .take_while(|c| is_secret_token_char(*c))
                        .map(char::len_utf8)
                        .sum::<usize>();
                    if tail_len >= min_tail {
                        out.push_str(replacement);
                        count += 1;
                        i += prefix.len() + tail_len;
                        replaced = true;
                        break;
                    }
                }
            }
        }
        if replaced {
            continue;
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    (out, count)
}

#[cfg(not(feature = "ai"))]
fn fallback_redact_kv_secrets(input: &str) -> (String, usize) {
    let keys = ["password", "passwd", "pwd", "secret", "api_key", "token"];
    let mut out = String::with_capacity(input.len());
    let mut count = 0usize;
    let lower = input.to_ascii_lowercase();
    let mut i = 0usize;
    while i < input.len() {
        let mut matched = false;
        for key in keys {
            if lower[i..].starts_with(key) {
                let boundary_ok = i == 0
                    || !input[..i]
                        .chars()
                        .next_back()
                        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
                if !boundary_ok {
                    continue;
                }
                let after_key = i + key.len();
                let sep = input[after_key..].chars().next();
                if matches!(sep, Some('=' | ':')) {
                    let val_start = after_key + 1;
                    let trimmed_offset = input[val_start..]
                        .chars()
                        .take_while(|c| *c == ' ' || *c == '\t')
                        .map(char::len_utf8)
                        .sum::<usize>();
                    let value_pos = val_start + trimmed_offset;
                    if !input[value_pos..].starts_with("[REDACTED_") {
                        let val_len = input[value_pos..]
                            .find(|c: char| {
                                c.is_whitespace()
                                    || matches!(c, '&' | ';' | ',' | ')' | ']' | '}' | '"' | '\'')
                            })
                            .unwrap_or(input.len() - value_pos);
                        if val_len > 0 {
                            out.push_str(&input[i..value_pos]);
                            out.push_str("[REDACTED_SECRET]");
                            count += 1;
                            i = value_pos + val_len;
                            matched = true;
                            break;
                        }
                    }
                }
            }
        }
        if matched {
            continue;
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    (out, count)
}

#[cfg(not(feature = "ai"))]
fn fallback_sanitize(input: &str) -> (String, usize, bool) {
    let (s1, c1) = fallback_redact_private_keys(input);
    let (s2, c2) = fallback_redact_db_urls(&s1);
    let (s3, c3) = fallback_redact_prefixed_tokens(&s2);
    let (s4, c4) = fallback_redact_kv_secrets(&s3);
    let (_, r1) = fallback_redact_private_keys(&s4);
    let (_, r2) = fallback_redact_db_urls(&s4);
    let (_, r3) = fallback_redact_prefixed_tokens(&s4);
    let (_, r4) = fallback_redact_kv_secrets(&s4);
    (s4, c1 + c2 + c3 + c4, r1 + r2 + r3 + r4 == 0)
}

fn is_supported_kb_file(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("md" | "markdown" | "txt" | "csv" | "json")
    )
}

fn resolve_local_uri(project_dir: &Path, uri: &str) -> PathBuf {
    let trimmed = uri.trim();
    let stripped = trimmed.strip_prefix("file://").unwrap_or(trimmed);
    let path = Path::new(stripped);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        project_dir.join(path)
    }
}

fn collect_kb_files(dir: &Path, out: &mut Vec<PathBuf>) {
    if out.len() >= MAX_KB_FILES {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_KB_FILES {
            return;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if matches!(name.as_str(), ".git" | "node_modules" | "target") {
                continue;
            }
            collect_kb_files(&path, out);
        } else if path.is_file() && is_supported_kb_file(&path) {
            if let Ok(meta) = fs::metadata(&path) {
                if meta.len() <= MAX_KB_FILE_BYTES {
                    out.push(path);
                }
            }
        }
    }
}

fn extract_yaml_schema_version(raw: &str) -> Option<String> {
    for line in raw.lines() {
        if line.starts_with(' ') || line.starts_with('\t') {
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("schema_version:") {
            let value = rest.trim().trim_matches('"').trim_matches('\'').trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

#[tauri::command]
pub fn studio_tool_count() -> Result<StudioToolSummary, String> {
    #[cfg(feature = "ai")]
    {
        let registry = dbcanon_ai::studio::AiToolRegistry::builtin();
        let mut categories = registry.categories();
        categories.sort();
        Ok(StudioToolSummary {
            count: registry.len(),
            categories,
            ai_enabled: true,
        })
    }
    #[cfg(not(feature = "ai"))]
    {
        Ok(StudioToolSummary {
            count: 40,
            categories: fallback_categories(),
            ai_enabled: false,
        })
    }
}

#[tauri::command]
pub fn studio_sanitize_outbound(text: String) -> Result<StudioSanitizePayload, String> {
    #[cfg(feature = "ai")]
    {
        let result = dbcanon_ai::privacy::OutboundSanitizer::new().sanitize(&text);
        Ok(StudioSanitizePayload {
            text: result.text,
            redactions_count: result.redactions_count,
            verified_zero_leak: result.verified_zero_leak,
            ai_enabled: true,
        })
    }
    #[cfg(not(feature = "ai"))]
    {
        let (sanitized, redactions_count, verified_zero_leak) = fallback_sanitize(&text);
        Ok(StudioSanitizePayload {
            text: sanitized,
            redactions_count,
            verified_zero_leak,
            ai_enabled: false,
        })
    }
}

#[tauri::command]
pub fn studio_kb_search(
    project_dir: String,
    query: String,
    limit: Option<usize>,
) -> Result<Vec<SearchHit>, String> {
    let root = require_project_dir(&project_dir)?;
    let trimmed_query = query.trim();
    if trimmed_query.is_empty() {
        return Ok(Vec::new());
    }
    let config_path = root.join(".dbcanon").join("knowledge-sources.yaml");
    if !config_path.exists() {
        return Ok(Vec::new());
    }
    let config = load_kb_config(&config_path).map_err(|e| e.to_string())?;
    let mut index = Bm25Index::new();
    let chunk_opts = ChunkOptions::default();

    for source in config.sources {
        if !source.enabled || source.kind != SourceKind::LocalDir {
            continue;
        }
        let dir = resolve_local_uri(&root, &source.uri);
        if !dir.is_dir() {
            continue;
        }
        let mut files = Vec::new();
        collect_kb_files(&dir, &mut files);
        for file in files {
            let Ok(content) = fs::read_to_string(&file) else {
                continue;
            };
            let display_path = file
                .strip_prefix(&root)
                .unwrap_or(&file)
                .to_string_lossy()
                .replace('\\', "/");
            if let Ok(doc) = parse_document(&display_path, &content) {
                let chunks = chunk_document(&doc, &chunk_opts);
                index.upsert_chunks(chunks);
            }
        }
    }

    let top_k = limit.unwrap_or(10).clamp(1, 50);
    Ok(index.search(trimmed_query, top_k))
}

#[tauri::command]
pub fn studio_storage_health(project_dir: String) -> Result<StudioStorageHealthPayload, String> {
    let root = require_project_dir(&project_dir)?;
    let config_path = root.join(".dbcanon").join("storage.yaml");
    let config_path_str = config_path.to_string_lossy().replace('\\', "/");
    if !config_path.exists() {
        return Ok(StudioStorageHealthPayload {
            configured: false,
            config_path: config_path_str,
            mount_count: 0,
            route_count: 0,
            mounts: Vec::new(),
            security_findings: Vec::new(),
            healthy: true,
        });
    }

    let config = load_storage_config(&config_path).map_err(|e| e.to_string())?;
    let security_findings = validate_config_security(&config);
    let mut mounts = Vec::with_capacity(config.mounts.len());

    for mount in &config.mounts {
        let has_error = security_findings
            .iter()
            .any(|f| f.mount_id == mount.id && f.severity == SecuritySeverity::Error);
        let (status, detail) = if has_error {
            (
                "error".to_string(),
                "security validation failed for mount".to_string(),
            )
        } else if mount.kind == StorageKind::Local {
            let local_root = resolve_local_uri(&root, &mount.uri);
            let target = if mount.base_path.trim().is_empty() {
                local_root
            } else {
                local_root.join(mount.base_path.trim().trim_start_matches(['/', '\\']))
            };
            if target.is_dir() {
                (
                    "healthy".to_string(),
                    format!("local path reachable: {}", target.to_string_lossy()),
                )
            } else if target.exists() {
                (
                    "error".to_string(),
                    format!(
                        "local path is not a directory: {}",
                        target.to_string_lossy()
                    ),
                )
            } else {
                (
                    "warning".to_string(),
                    format!(
                        "local path does not exist yet: {}",
                        target.to_string_lossy()
                    ),
                )
            }
        } else {
            (
                "configured".to_string(),
                format!("remote {} mount validated", mount.kind.as_str()),
            )
        };

        mounts.push(StudioMountHealth {
            id: mount.id.clone(),
            kind: mount.kind,
            uri: mount.uri.clone(),
            readonly: mount.readonly,
            status,
            detail,
        });
    }

    let has_security_error = security_findings
        .iter()
        .any(|f| f.severity == SecuritySeverity::Error);
    let has_mount_error = mounts.iter().any(|m| m.status == "error");

    Ok(StudioStorageHealthPayload {
        configured: true,
        config_path: config_path_str,
        mount_count: config.mounts.len(),
        route_count: config.routes.len(),
        mounts,
        security_findings,
        healthy: !has_security_error && !has_mount_error,
    })
}

#[tauri::command]
pub fn studio_plugins_list(project_dir: String) -> Result<PluginsConfig, String> {
    let root = require_project_dir(&project_dir)?;
    let path = root.join(".dbcanon").join("plugins.yaml");
    if !path.exists() {
        return Ok(PluginsConfig::default());
    }
    load_plugins_config(&path).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn studio_schema_lock_check(project_dir: String) -> Result<SchemaCompatReport, String> {
    let root = require_project_dir(&project_dir)?;
    let lock_path = root.join(".dbcanon").join("schema-lock.json");
    let lock = if lock_path.exists() {
        load_schema_lock(&lock_path).map_err(|e| e.to_string())?
    } else {
        generate_default_schema_lock()
    };

    let mut actual_versions = BTreeMap::new();
    for entry in &lock.contracts {
        if entry.file_pattern.contains('*') {
            if entry.file_pattern == ".dbcanon/evals/*.yaml" {
                let eval_dir = root.join(".dbcanon").join("evals");
                if let Ok(read_dir) = fs::read_dir(eval_dir) {
                    for file in read_dir.flatten() {
                        let path = file.path();
                        if path.extension().and_then(|s| s.to_str()) == Some("yaml") {
                            if let Ok(raw) = fs::read_to_string(&path) {
                                if let Some(ver) = extract_yaml_schema_version(&raw) {
                                    actual_versions.insert(entry.file_pattern.clone(), ver);
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            continue;
        }
        let target = root.join(&entry.file_pattern);
        if let Ok(raw) = fs::read_to_string(&target) {
            let ver = extract_yaml_schema_version(&raw).unwrap_or_else(|| "1.0".to_string());
            actual_versions.insert(entry.file_pattern.clone(), ver);
        }
    }

    Ok(check_schema_compatibility(&lock, &actual_versions))
}

#[tauri::command]
pub fn studio_benchmark(tables: usize, cols_per_table: usize) -> Result<BenchmarkReport, String> {
    let capped_tables = tables.min(MAX_BENCHMARK_TABLES);
    let capped_cols = cols_per_table.min(MAX_BENCHMARK_COLS_PER_TABLE);
    Ok(run_synthetic_benchmark(capped_tables, capped_cols))
}
