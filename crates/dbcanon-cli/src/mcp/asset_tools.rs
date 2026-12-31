use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_core::active_security::{generate_masking_view_sql, load_masking_spec};
use dbcanon_core::golden_eval::run_golden_eval;
use dbcanon_core::metric_compiler::{compile_metric_from_project, MetricCompileRequest};
use dbcanon_core::quality_loop::load_waiver_spec;
use dbcanon_core::query_heat::{load_query_heat, system_query_log_templates, QUERY_HEAT_FILE};
use dbcanon_core::semantic_recall::{expand_query_terms, score_text_with_synonyms, tokenize_raw};
use dbcanon_core::standards::load_standards_bundle;
use dbcanon_types::active_gov::{ColumnMaskBinding, MaskAlgorithm};
use dbcanon_types::governance::{
    lookup_table_governance, resolve_column_governance, MaskPolicy, PiiState, SecurityLevel,
};
use dbcanon_types::schema::SchemaTable;
use dbcanon_types::{ColumnMeta, TableMeta};
use serde_json::{json, Map, Value};

use super::handlers::{
    optional_bool_arg, optional_positive_int_arg, optional_string_arg, required_string_arg,
};
use super::protocol::{jsonrpc_error, tool_result_error, tool_result_ok, ERR_INVALID_PARAMS};
use super::*;

const DEFAULT_MAX_CONTEXT_TABLES: usize = 6;
const MAX_ALLOWED_CONTEXT_TABLES: usize = 15;
const DEFAULT_PATROL_LIMIT: usize = 10;
const MAX_PATROL_LIMIT: usize = 100;
const DEFAULT_AUDIT_LIMIT: usize = 50;
const MAX_AUDIT_LIMIT: usize = 200;
const DEFAULT_HEAT_LIMIT: usize = 50;
const MAX_HEAT_LIMIT: usize = 500;
const MAX_EXPORT_FILES_PER_DIR: usize = 40;

pub(super) fn collect_glossary_aliases(project_root: &Path) -> Vec<(String, Vec<String>)> {
    let bundle = load_standards_bundle(project_root).unwrap_or_default();
    let mut out = Vec::new();
    for term in bundle.glossary.terms {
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
        if !term.cn_name.trim().is_empty() && !aliases.is_empty() {
            out.push((term.cn_name, aliases));
        }
    }
    out
}

fn is_cjk_char(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c) || ('\u{3400}'..='\u{4DBF}').contains(&c)
}

fn tokenize_query(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut seen = BTreeSet::new();
    let mut ascii_buf = String::new();
    let mut cjk_chars = Vec::new();

    let flush_ascii = |buf: &mut String, out: &mut Vec<String>, seen: &mut BTreeSet<String>| {
        if buf.len() >= 2 {
            let tok = buf.to_ascii_lowercase();
            if seen.insert(tok.clone()) {
                out.push(tok);
            }
        }
        buf.clear();
    };
    let flush_cjk = |chars: &mut Vec<char>, out: &mut Vec<String>, seen: &mut BTreeSet<String>| {
        if chars.len() == 1 {
            let tok: String = chars.iter().collect();
            if seen.insert(tok.clone()) {
                out.push(tok);
            }
        } else if chars.len() >= 2 {
            for win in chars.windows(2) {
                let tok: String = win.iter().collect();
                if seen.insert(tok.clone()) {
                    out.push(tok);
                }
            }
        }
        chars.clear();
    };

    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            if !cjk_chars.is_empty() {
                flush_cjk(&mut cjk_chars, &mut tokens, &mut seen);
            }
            if ch == '_' {
                flush_ascii(&mut ascii_buf, &mut tokens, &mut seen);
            } else {
                ascii_buf.push(ch);
            }
        } else if is_cjk_char(ch) {
            if !ascii_buf.is_empty() {
                flush_ascii(&mut ascii_buf, &mut tokens, &mut seen);
            }
            cjk_chars.push(ch);
        } else {
            if !ascii_buf.is_empty() {
                flush_ascii(&mut ascii_buf, &mut tokens, &mut seen);
            }
            if !cjk_chars.is_empty() {
                flush_cjk(&mut cjk_chars, &mut tokens, &mut seen);
            }
        }
    }
    if !ascii_buf.is_empty() {
        flush_ascii(&mut ascii_buf, &mut tokens, &mut seen);
    }
    if !cjk_chars.is_empty() {
        flush_cjk(&mut cjk_chars, &mut tokens, &mut seen);
    }
    tokens
}

fn score_text(haystack_lower: &str, tokens: &[String], weight: usize) -> usize {
    if haystack_lower.is_empty() {
        return 0;
    }
    let mut score = 0;
    for tok in tokens {
        if haystack_lower.contains(tok.as_str()) {
            score += weight;
        }
    }
    score
}

fn file_mtime_secs(path: &Path) -> Option<u64> {
    fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
}

fn read_json_value(path: &Path) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str::<Value>(&text).ok()
}

fn list_relative_files(base: &Path, rel_dir: &str) -> Vec<String> {
    let dir = base.join(rel_dir);
    if !dir.is_dir() {
        return Vec::new();
    }
    let mut files = Vec::new();
    collect_files_shallow(&dir, base, 2, &mut files);
    files.sort();
    files.truncate(MAX_EXPORT_FILES_PER_DIR);
    files
}

fn collect_files_shallow(dir: &Path, base: &Path, depth_left: usize, out: &mut Vec<String>) {
    if out.len() >= MAX_EXPORT_FILES_PER_DIR {
        return;
    }
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = read_dir.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if out.len() >= MAX_EXPORT_FILES_PER_DIR {
            break;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        if path.is_file() {
            if let Ok(rel) = path.strip_prefix(base) {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        } else if path.is_dir() && depth_left > 0 {
            collect_files_shallow(&path, base, depth_left - 1, out);
        }
    }
}

pub(super) fn read_lineage_cleaning_rules(project_root: &Path) -> Value {
    let path = project_root
        .join(".dbcanon")
        .join("lineage-cleaning-rules.json");
    if !path.is_file() {
        return json!({
            "exists": false,
            "path": ".dbcanon/lineage-cleaning-rules.json",
            "rule_count": 0,
            "rules": [],
            "last_hint": null,
        });
    }
    match read_json_value(&path) {
        Some(value) => {
            let rules = value
                .get("rules")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let last_hint = value.get("last_hint").cloned().unwrap_or(Value::Null);
            json!({
                "exists": true,
                "path": ".dbcanon/lineage-cleaning-rules.json",
                "rule_count": rules.len(),
                "rules": rules,
                "last_hint": last_hint,
            })
        }
        None => json!({
            "exists": true,
            "path": ".dbcanon/lineage-cleaning-rules.json",
            "rule_count": 0,
            "rules": [],
            "last_hint": null,
            "parse_error": "invalid JSON",
        }),
    }
}

pub(crate) fn read_saved_sql_entries(project_root: &Path) -> Vec<Value> {
    let queries_dir = project_root.join("queries");
    if !queries_dir.is_dir() {
        return Vec::new();
    }
    let saved_meta_dir = queries_dir.join(".saved");
    let Ok(read_dir) = fs::read_dir(&queries_dir) else {
        return Vec::new();
    };
    let mut sql_paths: Vec<PathBuf> = read_dir
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("sql"))
        })
        .collect();
    sql_paths.sort();

    let mut items = Vec::with_capacity(sql_paths.len());
    for path in sql_paths {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(stem)
            .to_string();
        let meta = read_json_value(&saved_meta_dir.join(format!("{stem}.json")));
        let sql_text = fs::read_to_string(&path).unwrap_or_default();
        let title = meta
            .as_ref()
            .and_then(|m| m.get("title").or_else(|| m.get("name")))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| stem.to_string());
        let description = meta
            .as_ref()
            .and_then(|m| m.get("description").or_else(|| m.get("note")))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string);
        let tags: Vec<String> = meta
            .as_ref()
            .and_then(|m| m.get("tags"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let updated_at = meta
            .as_ref()
            .and_then(|m| m.get("updated_at").or_else(|| m.get("saved_at")))
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| file_mtime_secs(&path).map(|s| s.to_string()));
        items.push(json!({
            "name": stem,
            "file": format!("queries/{file_name}"),
            "title": title,
            "description": description,
            "tags": tags,
            "updated_at": updated_at,
            "sql": sql_text,
        }));
    }
    items
}

pub(super) fn read_ai_requests_summary(project_root: &Path) -> Value {
    let path = project_root
        .join(".dbcanon")
        .join("ai-requests")
        .join("index.json");
    let Some(val) = read_json_value(&path) else {
        return json!({
            "exists": false,
            "open_count": 0,
            "resolved_count": 0,
            "dismissed_count": 0,
            "total_count": 0,
            "open_items": [],
        });
    };
    let requests: Vec<Value> = val
        .get("requests")
        .or_else(|| val.get("items"))
        .and_then(|node| match node {
            Value::Array(arr) => Some(arr.clone()),
            Value::Object(map) => Some(map.values().cloned().collect()),
            _ => None,
        })
        .or_else(|| val.as_array().cloned())
        .unwrap_or_default();
    let mut open_count = 0usize;
    let mut resolved_count = 0usize;
    let mut dismissed_count = 0usize;
    let mut open_items = Vec::new();
    for req in &requests {
        let status = req
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("open")
            .to_ascii_lowercase();
        match status.as_str() {
            "resolved" => resolved_count += 1,
            "dismissed" => dismissed_count += 1,
            _ => {
                open_count += 1;
                open_items.push(req.clone());
            }
        }
    }
    json!({
        "exists": true,
        "open_count": open_count,
        "resolved_count": resolved_count,
        "dismissed_count": dismissed_count,
        "total_count": requests.len(),
        "open_items": open_items,
    })
}

pub(super) fn read_waivers_json(project_root: &Path) -> (usize, Value) {
    let path = project_root.join(".dbcanon").join("waivers.yaml");
    if !path.is_file() {
        return (0, Value::Array(Vec::new()));
    }
    if let Ok(spec) = load_waiver_spec(project_root) {
        let count = spec.waivers.len();
        let val = serde_json::to_value(spec.waivers).unwrap_or_else(|_| Value::Array(Vec::new()));
        return (count, val);
    }
    if let Ok(text) = fs::read_to_string(&path) {
        if let Ok(raw) = serde_yaml::from_str::<Value>(&text) {
            if let Some(arr) = raw.get("waivers").and_then(Value::as_array) {
                return (arr.len(), Value::Array(arr.clone()));
            }
            if let Some(arr) = raw.as_array() {
                return (arr.len(), Value::Array(arr.clone()));
            }
            return (1, raw);
        }
    }
    (0, Value::Array(Vec::new()))
}

fn read_semantic_audit_raw(
    project_root: &Path,
    status_filter: Option<&str>,
    table_filter: Option<&str>,
    limit: usize,
) -> Value {
    let path = project_root
        .join("semantic-check")
        .join("semantic-audit.json");
    let Some(val) = read_json_value(&path) else {
        return json!({
            "exists": false,
            "path": "semantic-check/semantic-audit.json",
            "updated_at": null,
            "mismatch_count": 0,
            "resolved_count": 0,
            "ignored_count": 0,
            "total_count": 0,
            "findings": [],
        });
    };

    let updated_at = val
        .get("updated_at")
        .or_else(|| val.get("last_updated"))
        .cloned()
        .unwrap_or(Value::Null);
    let mut records: Vec<Value> = Vec::new();
    for key in ["records", "items", "entries", "findings", "issues"] {
        if let Some(arr) = val.get(key).and_then(Value::as_array) {
            records.extend(arr.iter().cloned());
            break;
        }
        if let Some(map) = val.get(key).and_then(Value::as_object) {
            for (k, v) in map {
                let mut item = v.clone();
                if let Some(obj) = item.as_object_mut() {
                    obj.entry("issue_key".to_string())
                        .or_insert_with(|| Value::String(k.clone()));
                }
                records.push(item);
            }
            break;
        }
    }
    if records.is_empty() {
        if let Some(map) = val.get("resolutions").and_then(Value::as_object) {
            for (k, v) in map {
                let mut item = v.clone();
                if let Some(obj) = item.as_object_mut() {
                    obj.entry("issue_key".to_string())
                        .or_insert_with(|| Value::String(k.clone()));
                }
                records.push(item);
            }
        } else if let Some(arr) = val.as_array() {
            records.extend(arr.iter().cloned());
        }
    }

    let wanted_status = status_filter
        .map(str::trim)
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| "all".to_string());
    let wanted_table = table_filter.map(str::trim).map(str::to_ascii_lowercase);

    let mut mismatch_count = 0usize;
    let mut resolved_count = 0usize;
    let mut ignored_count = 0usize;
    let mut filtered = Vec::new();

    for rec in records {
        let raw_status = rec
            .get("resolution")
            .or_else(|| rec.get("status"))
            .and_then(Value::as_str)
            .unwrap_or("mismatch")
            .to_ascii_lowercase();
        let bucket = match raw_status.as_str() {
            "confirmed" | "resolved" | "fixed" => {
                resolved_count += 1;
                "resolved"
            }
            "ignored" | "dismissed" => {
                ignored_count += 1;
                "ignored"
            }
            _ => {
                mismatch_count += 1;
                "mismatch"
            }
        };
        if wanted_status != "all" && bucket != wanted_status {
            continue;
        }
        if let Some(ref tbl) = wanted_table {
            let rec_table = rec
                .get("table")
                .and_then(Value::as_str)
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            let rec_key = rec
                .get("issue_key")
                .and_then(Value::as_str)
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if !rec_table.contains(tbl) && !rec_key.contains(tbl) {
                continue;
            }
        }
        if filtered.len() < limit {
            filtered.push(rec);
        }
    }

    let total_count = mismatch_count + resolved_count + ignored_count;
    json!({
        "exists": true,
        "path": "semantic-check/semantic-audit.json",
        "updated_at": updated_at,
        "mismatch_count": mismatch_count,
        "resolved_count": resolved_count,
        "ignored_count": ignored_count,
        "total_count": total_count,
        "returned_count": filtered.len(),
        "findings": filtered,
    })
}

fn read_patrol_data(
    project_root: &Path,
    limit: usize,
    archive_id: Option<&str>,
    include_diff: Option<bool>,
) -> Value {
    let patrol_path = project_root.join("patrol.json");
    let patrol_cfg = read_json_value(&patrol_path);
    let enabled = patrol_cfg
        .as_ref()
        .and_then(|v| v.get("enabled"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let archive_dir_name = patrol_cfg
        .as_ref()
        .and_then(|v| v.get("archive_dir"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("archives");
    let archive_dir = project_root.join(archive_dir_name);
    let index_val = read_json_value(&archive_dir.join("index.json"));
    let mut entries: Vec<Value> = index_val
        .as_ref()
        .and_then(|v| {
            v.get("entries")
                .or_else(|| v.get("archives"))
                .and_then(Value::as_array)
                .or_else(|| v.as_array())
        })
        .cloned()
        .unwrap_or_default();

    entries.sort_by(|a, b| {
        let ta = a
            .get("created_at")
            .or_else(|| a.get("timestamp"))
            .or_else(|| a.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let tb = b
            .get("created_at")
            .or_else(|| b.get("timestamp"))
            .or_else(|| b.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("");
        tb.cmp(ta)
    });

    let latest_entry = entries.first().cloned();
    let latest_id = latest_entry
        .as_ref()
        .and_then(|e| e.get("id").and_then(Value::as_str))
        .map(str::to_string);
    let latest_at = latest_entry
        .as_ref()
        .and_then(|e| {
            e.get("created_at")
                .or_else(|| e.get("timestamp"))
                .and_then(Value::as_str)
        })
        .map(str::to_string);

    let selected_id = archive_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| latest_id.clone());
    let should_include_diff = include_diff.unwrap_or(true);
    let mut diff_md: Option<String> = None;
    let mut issues_md: Option<String> = None;
    if should_include_diff {
        if let Some(ref sid) = selected_id {
            let safe = !sid.contains('/') && !sid.contains('\\') && !sid.contains("..");
            if safe {
                let entry_dir = archive_dir.join(sid);
                diff_md = fs::read_to_string(entry_dir.join("diff.md")).ok();
                issues_md = fs::read_to_string(entry_dir.join("issues.md")).ok();
            }
        }
    }

    let snapshot_drift = compute_snapshot_drift(project_root);
    let truncated_entries: Vec<Value> = entries.iter().take(limit).cloned().collect();
    json!({
        "enabled": enabled,
        "patrol_config_exists": patrol_cfg.is_some(),
        "archive_dir": archive_dir_name,
        "archive_count": entries.len(),
        "latest_archive_id": latest_id,
        "latest_archive_at": latest_at,
        "selected_archive_id": selected_id,
        "archives": truncated_entries,
        "diff_md": diff_md,
        "issues_md": issues_md,
        "snapshot_drift": snapshot_drift,
    })
}

fn compute_snapshot_drift(project_root: &Path) -> Value {
    let curr_path = project_root.join("snapshot.json");
    let prev_path = project_root.join("snapshot.previous.json");
    let (Some(curr_val), Some(prev_val)) =
        (read_json_value(&curr_path), read_json_value(&prev_path))
    else {
        return json!({ "has_previous": prev_path.is_file(), "differs": false });
    };
    let extract_names = |v: &Value| -> BTreeSet<String> {
        v.get("catalog")
            .and_then(|c| c.get("tables"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|t| t.get("name").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    let curr_tables = extract_names(&curr_val);
    let prev_tables = extract_names(&prev_val);
    let added: Vec<String> = curr_tables.difference(&prev_tables).cloned().collect();
    let removed: Vec<String> = prev_tables.difference(&curr_tables).cloned().collect();
    let differs = !added.is_empty() || !removed.is_empty() || curr_val != prev_val;
    json!({
        "has_previous": true,
        "differs": differs,
        "added_tables": added,
        "removed_tables": removed,
    })
}

pub(crate) fn collect_project_assets(project_root: &Path) -> Value {
    match McpContext::load(project_root) {
        Ok(ctx) => build_assets_from_context(&ctx),
        Err(_) => {
            let tables: Vec<SchemaTable> = Vec::new();
            let gov = dbcanon_types::governance::GovernanceDocument::default();
            let lineage =
                crate::lineage_cmd::load_project_lineage_graphs(project_root).unwrap_or_default();
            let split_mode = project_root
                .join("governance.d")
                .join("index.yaml")
                .is_file();
            build_assets_core(project_root, &tables, 0, &gov, split_mode, &lineage)
        }
    }
}

fn build_assets_from_context(ctx: &McpContext) -> Value {
    let project_root = ctx.project_root();
    build_assets_core(
        &project_root,
        &ctx.tables,
        ctx.table_notes.len(),
        &ctx.governance,
        ctx.governance_split_mode,
        &ctx.lineage_graphs,
    )
}

fn build_assets_core(
    project_root: &Path,
    tables: &[SchemaTable],
    table_notes_count: usize,
    governance: &dbcanon_types::governance::GovernanceDocument,
    split_mode: bool,
    lineage_graphs: &[dbcanon_core::lineage::model::LineageGraph],
) -> Value {
    let mut table_count = 0usize;
    let mut view_count = 0usize;
    let mut column_count = 0usize;
    let mut annotated_column_count = 0usize;
    let mut l1_count = 0usize;
    let mut l2_count = 0usize;
    let mut l3_count = 0usize;
    let mut l4_count = 0usize;
    let mut unconfirmed_pii_count = 0usize;

    for table in tables {
        if table.kind.eq_ignore_ascii_case("view") {
            view_count += 1;
        } else {
            table_count += 1;
        }
        let table_gov = lookup_table_governance(governance, &table.name);
        let mut table_max_level = table_gov
            .and_then(|t| t.security_level)
            .unwrap_or(SecurityLevel::L2);
        for col in &table.columns {
            column_count += 1;
            if col.comment.as_deref().is_some_and(|c| !c.trim().is_empty()) {
                annotated_column_count += 1;
            }
            let eff = resolve_column_governance(&table.name, &col.name, Some(governance));
            if let Some(lvl) = eff.security_level {
                if lvl > table_max_level {
                    table_max_level = lvl;
                }
            }
            if eff.pii_state == Some(PiiState::Suspected) {
                unconfirmed_pii_count += 1;
            }
        }
        match table_max_level {
            SecurityLevel::L1 => l1_count += 1,
            SecurityLevel::L2 => l2_count += 1,
            SecurityLevel::L3 => l3_count += 1,
            SecurityLevel::L4 => l4_count += 1,
        }
    }

    let snapshot_path = project_root.join("snapshot.json");
    let snapshot_exists = snapshot_path.is_file();
    let snapshot_updated_at = file_mtime_secs(&snapshot_path).map(|s| s.to_string());

    let cleaning = read_lineage_cleaning_rules(project_root);
    let cleaning_rules_count = cleaning
        .get("rule_count")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let graph_summaries: Vec<Value> = lineage_graphs
        .iter()
        .map(|g| {
            json!({
                "id": g.id,
                "name": g.name,
                "node_count": g.nodes.len(),
                "edge_count": g.edges.len(),
                "updated_at": g.updated_at,
            })
        })
        .collect();

    let saved_sql = read_saved_sql_entries(project_root);
    let saved_sql_summaries: Vec<Value> = saved_sql
        .iter()
        .map(|item| {
            json!({
                "name": item["name"],
                "title": item["title"],
                "updated_at": item["updated_at"],
                "tags": item["tags"],
            })
        })
        .collect();

    let patrol = read_patrol_data(project_root, 1, None, Some(false));
    let semantic_audit = read_semantic_audit_raw(project_root, Some("all"), None, 0);
    let (waivers_count, _) = read_waivers_json(project_root);
    let ai_reqs = read_ai_requests_summary(project_root);
    let query_heat = match load_query_heat(project_root) {
        Some(ref report) => json!({
            "available": true,
            "path": QUERY_HEAT_FILE,
            "generated_at": report.generated_at,
            "total_queries_parsed": report.total_queries_parsed,
            "hot_count": report.hot_count,
            "warm_count": report.warm_count,
            "cold_count": report.cold_count,
            "zombie_count": report.zombie_count,
            "frequent_joins_count": report.frequent_joins.len(),
        }),
        None => json!({
            "available": false,
            "path": QUERY_HEAT_FILE,
        }),
    };

    let bundle = load_standards_bundle(project_root).unwrap_or_default();
    let dbcanon_dir = project_root.join(".dbcanon");
    let standards = json!({
        "glossary": { "exists": dbcanon_dir.join("glossary.yaml").is_file(), "term_count": bundle.glossary.terms.len(), "root_count": bundle.glossary.roots.len() },
        "codesets": { "exists": dbcanon_dir.join("codesets.yaml").is_file(), "count": bundle.codesets.codesets.len() },
        "metrics": { "exists": dbcanon_dir.join("metrics.yaml").is_file(), "count": bundle.metrics.metrics.len() },
        "layers": { "exists": dbcanon_dir.join("layers.yaml").is_file(), "count": bundle.layers.layers.len(), "domain_count": bundle.layers.domains.len() },
        "relations": { "exists": dbcanon_dir.join("relations.yaml").is_file(), "count": bundle.relations.relations.len(), "grain_count": bundle.relations.grains.len() },
        "owners": { "exists": dbcanon_dir.join("owners.yaml").is_file(), "count": bundle.owners.groups.len() },
    });

    let exports = json!({
        "report": list_relative_files(project_root, "report"),
        "knowledge": list_relative_files(project_root, "knowledge"),
        "知识库": list_relative_files(project_root, "知识库"),
        "ai-kb": list_relative_files(project_root, "ai-kb"),
        "docs/lineage": list_relative_files(project_root, "docs/lineage"),
    });

    let mut tips = vec![
        "Call assemble_task_context with your business question for 1-shot grounded context."
            .to_string(),
    ];
    if !lineage_graphs.is_empty() {
        tips.push(
            "Saved lineage graphs found: call lineage_impact or analyze_column_impact.".to_string(),
        );
    }
    if !saved_sql.is_empty() {
        tips.push(
            "Saved SQL snippets found: call list_saved_sql to reuse verified queries.".to_string(),
        );
    }
    if patrol["archive_count"].as_u64().unwrap_or(0) > 0 {
        tips.push(
            "Patrol history found: call get_patrol_history for recent schema drift.".to_string(),
        );
    }
    if semantic_audit["mismatch_count"].as_u64().unwrap_or(0) > 0 {
        tips.push(
            "Semantic audit mismatches found: call get_semantic_audit to review them.".to_string(),
        );
    }
    if waivers_count > 0 || cleaning_rules_count > 0 {
        tips.push("Waivers or AI cleaning rules found: call list_governance_waivers.".to_string());
    }
    if l3_count + l4_count > 0 || unconfirmed_pii_count > 0 {
        tips.push(
            "Sensitive tables found: call get_masking_view_sql before exposing data.".to_string(),
        );
    }
    if ai_reqs["open_count"].as_u64().unwrap_or(0) > 0 {
        tips.push("Open AI review requests found: call list_ai_requests.".to_string());
    }

    json!({
        "project_root": project_root.to_string_lossy(),
        "catalog": {
            "table_count": table_count,
            "view_count": view_count,
            "column_count": column_count,
            "annotated_column_count": annotated_column_count,
            "table_notes_count": table_notes_count,
            "snapshot_exists": snapshot_exists,
            "snapshot_updated_at": snapshot_updated_at,
        },
        "lineage": {
            "saved_graph_count": graph_summaries.len(),
            "graphs": graph_summaries,
            "cleaning_rules_count": cleaning_rules_count,
            "cleaning_rules_path": ".dbcanon/lineage-cleaning-rules.json",
        },
        "saved_sql": {
            "count": saved_sql_summaries.len(),
            "items": saved_sql_summaries,
        },
        "patrol": {
            "enabled": patrol["enabled"],
            "archive_count": patrol["archive_count"],
            "latest_archive_id": patrol["latest_archive_id"],
            "latest_archive_at": patrol["latest_archive_at"],
        },
        "semantic_audit": {
            "exists": semantic_audit["exists"],
            "mismatch_count": semantic_audit["mismatch_count"],
            "resolved_count": semantic_audit["resolved_count"],
            "ignored_count": semantic_audit["ignored_count"],
            "updated_at": semantic_audit["updated_at"],
        },
        "governance": {
            "l1_count": l1_count,
            "l2_count": l2_count,
            "l3_count": l3_count,
            "l4_count": l4_count,
            "unconfirmed_pii_count": unconfirmed_pii_count,
            "waivers_count": waivers_count,
            "split_mode": split_mode,
        },
        "ai_requests": {
            "open_count": ai_reqs["open_count"],
            "resolved_count": ai_reqs["resolved_count"],
            "dismissed_count": ai_reqs["dismissed_count"],
            "total_count": ai_reqs["total_count"],
        },
        "query_heat": query_heat,
        "standards": standards,
        "exports": exports,
        "recommended_next_tools": tips,
    })
}

fn schema_table_to_meta(table: &SchemaTable) -> TableMeta {
    TableMeta {
        name: table.name.clone(),
        kind: table.kind.clone(),
        comment: table.comment.clone(),
        columns: table
            .columns
            .iter()
            .map(|c| ColumnMeta {
                name: c.name.clone(),
                data_type: c.data_type.clone(),
                nullable: c.nullable,
                comment: c.comment.clone(),
                primary_key: c.primary_key,
                unique: c.unique,
                comment_source: c.comment_source.clone(),
            })
            .collect(),
    }
}

fn policy_to_algorithm(policy: MaskPolicy, level: SecurityLevel) -> Option<MaskAlgorithm> {
    match policy {
        MaskPolicy::None => None,
        MaskPolicy::Partial => Some(MaskAlgorithm::PartialMask),
        MaskPolicy::Redact => Some(MaskAlgorithm::Nullify),
        MaskPolicy::Auto => match level {
            SecurityLevel::L4 => Some(MaskAlgorithm::Nullify),
            SecurityLevel::L3 => Some(MaskAlgorithm::PartialMask),
            _ => None,
        },
    }
}

impl<'a> McpServer<'a> {
    pub(super) fn build_project_assets_json(&self) -> Value {
        build_assets_from_context(&self.context)
    }

    pub(super) fn build_saved_sql_json(
        &self,
        query: Option<&str>,
        name: Option<&str>,
        include_sql: Option<bool>,
    ) -> Value {
        let project_root = self.context.project_root();
        let all_items = read_saved_sql_entries(&project_root);
        let q_lower = query
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase);
        let tokens = q_lower.as_deref().map(tokenize_query).unwrap_or_default();
        let name_lower = name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase);

        let mut matched: Vec<Value> = Vec::new();
        for item in all_items {
            if let Some(ref wanted_name) = name_lower {
                let item_name = item["name"].as_str().unwrap_or("").to_ascii_lowercase();
                let item_file = item["file"].as_str().unwrap_or("").to_ascii_lowercase();
                if item_name != *wanted_name && !item_file.ends_with(wanted_name.as_str()) {
                    continue;
                }
            }
            if let Some(ref ql) = q_lower {
                let haystack = format!(
                    "{} {} {} {} {}",
                    item["name"].as_str().unwrap_or(""),
                    item["title"].as_str().unwrap_or(""),
                    item["description"].as_str().unwrap_or(""),
                    item["tags"]
                        .as_array()
                        .map(|a| a
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(" "))
                        .unwrap_or_default(),
                    item["sql"].as_str().unwrap_or(""),
                )
                .to_ascii_lowercase();
                let direct_hit = haystack.contains(ql.as_str());
                let token_hit = !tokens.is_empty() && score_text(&haystack, &tokens, 1) > 0;
                if !direct_hit && !token_hit {
                    continue;
                }
            }
            matched.push(item);
        }

        let emit_sql = include_sql.unwrap_or_else(|| name_lower.is_some() || matched.len() <= 10);
        let items: Vec<Value> = matched
            .into_iter()
            .map(|mut item| {
                if !emit_sql {
                    if let Some(obj) = item.as_object_mut() {
                        obj.remove("sql");
                    }
                }
                item
            })
            .collect();
        json!({
            "total": items.len(),
            "include_sql": emit_sql,
            "items": items,
        })
    }

    pub(super) fn build_patrol_history_json(
        &self,
        limit: usize,
        archive_id: Option<&str>,
        include_diff: bool,
    ) -> Value {
        let project_root = self.context.project_root();
        read_patrol_data(&project_root, limit, archive_id, Some(include_diff))
    }

    pub(super) fn build_semantic_audit_json(
        &self,
        status: Option<&str>,
        table: Option<&str>,
        limit: usize,
    ) -> Value {
        let project_root = self.context.project_root();
        read_semantic_audit_raw(&project_root, status, table, limit)
    }

    pub(super) fn build_task_context_json(
        &self,
        query: &str,
        explicit_tables: &[String],
        max_tables: usize,
        include_saved_sql: bool,
    ) -> Value {
        let project_root = self.context.project_root();
        let glossary_aliases = collect_glossary_aliases(&project_root);
        let raw_tokens = tokenize_raw(query);
        let expanded_tokens = expand_query_terms(query, &glossary_aliases);
        let tokens = expanded_tokens.clone();
        let query_lower = query.trim().to_ascii_lowercase();
        let explicit_lower: BTreeSet<String> = explicit_tables
            .iter()
            .map(|t| t.trim().to_ascii_lowercase())
            .filter(|t| !t.is_empty())
            .collect();

        let mut scored_tables: Vec<(usize, &SchemaTable)> = Vec::new();
        for table in &self.context.tables {
            let t_lower = table.name.to_ascii_lowercase();
            let t_bare = t_lower.rsplit_once('.').map(|(_, r)| r).unwrap_or(&t_lower);
            let mut score = 0usize;
            if explicit_lower.contains(&t_lower) || explicit_lower.contains(t_bare) {
                score += 1000;
            }
            if !query_lower.is_empty() && (t_lower == query_lower || t_bare == query_lower) {
                score += 500;
            }
            let (ts, _) = score_text_with_synonyms(&t_lower, &raw_tokens, &expanded_tokens);
            score += (ts as usize) * 4;
            if let Some(comment) = table.comment.as_deref() {
                let (cs, _) = score_text_with_synonyms(comment, &raw_tokens, &expanded_tokens);
                score += (cs as usize) * 2;
            }
            if let Some(note) = self.context.lookup_table_note(&table.name) {
                let (ns, _) = score_text_with_synonyms(note, &raw_tokens, &expanded_tokens);
                score += (ns as usize) * 3;
            }
            for col in &table.columns {
                let (cs, _) = score_text_with_synonyms(&col.name, &raw_tokens, &expanded_tokens);
                score += cs as usize;
                if let Some(c) = col.comment.as_deref() {
                    let (ccs, _) = score_text_with_synonyms(c, &raw_tokens, &expanded_tokens);
                    score += (ccs as usize) * 2;
                }
                if let Some(n) = col.note.as_deref() {
                    let (cns, _) = score_text_with_synonyms(n, &raw_tokens, &expanded_tokens);
                    score += (cns as usize) * 2;
                }
            }
            if score > 0 {
                scored_tables.push((score, table));
            }
        }
        scored_tables.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        scored_tables.truncate(max_tables);

        let selected_names: BTreeSet<String> = scored_tables
            .iter()
            .map(|(_, t)| t.name.to_ascii_lowercase())
            .collect();
        let selected_bare: BTreeSet<String> = selected_names
            .iter()
            .map(|n| {
                n.rsplit_once('.')
                    .map(|(_, r)| r.to_string())
                    .unwrap_or_else(|| n.clone())
            })
            .collect();

        let matched_tables: Vec<Value> = scored_tables
            .iter()
            .map(|(score, table)| {
                let table_gov = lookup_table_governance(&self.context.governance, &table.name);
                let mut max_level = table_gov
                    .and_then(|g| g.security_level)
                    .unwrap_or(SecurityLevel::L2);
                let mut pii_cols = Vec::new();
                let mut col_rows: Vec<(usize, Value)> = Vec::new();
                for col in &table.columns {
                    let eff = resolve_column_governance(
                        &table.name,
                        &col.name,
                        Some(&self.context.governance),
                    );
                    if let Some(lvl) = eff.security_level {
                        if lvl > max_level {
                            max_level = lvl;
                        }
                    }
                    if matches!(
                        eff.pii_state,
                        Some(PiiState::Confirmed | PiiState::Suspected)
                    ) {
                        pii_cols.push(col.name.clone());
                    }
                    let (name_s, _) =
                        score_text_with_synonyms(&col.name, &raw_tokens, &expanded_tokens);
                    let mut cscore = (name_s as usize) * 2;
                    if let Some(c) = col.comment.as_deref() {
                        let (cs, _) = score_text_with_synonyms(c, &raw_tokens, &expanded_tokens);
                        cscore += (cs as usize) * 2;
                    }
                    if col.primary_key {
                        cscore += 5;
                    }
                    if col.comment.as_deref().is_some_and(|c| !c.trim().is_empty()) {
                        cscore += 2;
                    }
                    col_rows.push((
                        cscore,
                        json!({
                            "name": col.name,
                            "data_type": col.data_type,
                            "primary_key": col.primary_key,
                            "comment": col.comment,
                            "comment_source": col.comment_source,
                            "note": col.note,
                            "security_level": eff.security_level.map(|l| l.as_str()),
                        }),
                    ));
                }
                col_rows.sort_by_key(|a| std::cmp::Reverse(a.0));
                let top_columns: Vec<Value> =
                    col_rows.into_iter().take(20).map(|(_, v)| v).collect();
                json!({
                    "table": table.name,
                    "score": score,
                    "kind": table.kind,
                    "comment": table.comment,
                    "table_note": self.context.lookup_table_note(&table.name),
                    "governance": {
                        "security_level": max_level.as_str(),
                        "owner": table_gov.and_then(|g| g.owner.clone()),
                        "domain": table_gov.and_then(|g| g.domain.clone()),
                        "pii_columns": pii_cols,
                    },
                    "top_columns": top_columns,
                })
            })
            .collect();

        let matches_selected_table = |name: &str| -> bool {
            let nl = name.to_ascii_lowercase();
            let nb = nl.rsplit_once('.').map(|(_, r)| r).unwrap_or(&nl);
            selected_names.contains(&nl) || selected_bare.contains(nb)
        };

        let mut upstream = BTreeSet::new();
        let mut downstream = BTreeSet::new();
        let mut lineage_edges = Vec::new();
        for graph in &self.context.lineage_graphs {
            let node_names: BTreeMap<&str, &str> = graph
                .nodes
                .iter()
                .map(|n| (n.id.as_str(), n.name.as_str()))
                .collect();
            for edge in &graph.edges {
                let src = node_names
                    .get(edge.source_node_id.as_str())
                    .copied()
                    .unwrap_or(edge.source_node_id.as_str());
                let dst = node_names
                    .get(edge.target_node_id.as_str())
                    .copied()
                    .unwrap_or(edge.target_node_id.as_str());
                let src_hit = matches_selected_table(src);
                let dst_hit = matches_selected_table(dst);
                if src_hit || dst_hit {
                    if dst_hit && !src_hit {
                        upstream.insert(src.to_string());
                    }
                    if src_hit && !dst_hit {
                        downstream.insert(dst.to_string());
                    }
                    if lineage_edges.len() < 30 {
                        lineage_edges.push(json!({
                            "graph_id": graph.id,
                            "from": src,
                            "to": dst,
                            "relation_type": format!("{:?}", edge.relation_type).to_ascii_lowercase(),
                        }));
                    }
                }
            }
        }

        let bundle = load_standards_bundle(&project_root).unwrap_or_default();
        let matched_glossary: Vec<Value> = bundle
            .glossary
            .terms
            .iter()
            .filter(|t| {
                let text = format!(
                    "{} {} {} {} {}",
                    t.id,
                    t.cn_name,
                    t.en_name,
                    t.definition,
                    t.synonyms.join(" ")
                )
                .to_ascii_lowercase();
                score_text(&text, &tokens, 1) > 0
            })
            .take(10)
            .map(|t| {
                json!({
                    "id": t.id,
                    "cn_name": t.cn_name,
                    "en_name": t.en_name,
                    "definition": t.definition,
                    "security_level": t.security_level.map(|s| s.as_str()),
                })
            })
            .collect();
        let matched_metrics: Vec<Value> = bundle
            .metrics
            .metrics
            .iter()
            .filter(|m| {
                let text = format!(
                    "{} {} {} {}",
                    m.id,
                    m.name,
                    m.formula_sql,
                    m.base_tables.join(" ")
                )
                .to_ascii_lowercase();
                score_text(&text, &tokens, 1) > 0
                    || m.base_tables.iter().any(|b| matches_selected_table(b))
            })
            .take(10)
            .map(|m| {
                json!({
                    "id": m.id,
                    "name": m.name,
                    "formula_sql": m.formula_sql,
                    "filter_sql": m.filter_sql,
                    "base_tables": m.base_tables,
                })
            })
            .collect();
        let matched_codesets: Vec<Value> = bundle
            .codesets
            .codesets
            .iter()
            .filter(|c| {
                let text = format!("{} {} {}", c.id, c.name, c.description).to_ascii_lowercase();
                score_text(&text, &tokens, 1) > 0
            })
            .take(10)
            .map(|c| {
                json!({
                    "id": c.id,
                    "name": c.name,
                    "description": c.description,
                    "values": c.values,
                })
            })
            .collect();

        let saved_sql: Vec<Value> = if include_saved_sql {
            read_saved_sql_entries(&project_root)
                .into_iter()
                .filter(|item| {
                    let hay = format!(
                        "{} {} {} {}",
                        item["name"].as_str().unwrap_or(""),
                        item["title"].as_str().unwrap_or(""),
                        item["description"].as_str().unwrap_or(""),
                        item["sql"].as_str().unwrap_or(""),
                    )
                    .to_ascii_lowercase();
                    score_text(&hay, &tokens, 1) > 0
                        || selected_bare
                            .iter()
                            .any(|b| !b.is_empty() && hay.contains(b.as_str()))
                })
                .take(5)
                .collect()
        } else {
            Vec::new()
        };

        let (_, waivers_val) = read_waivers_json(&project_root);
        let active_waivers: Vec<Value> = waivers_val
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter(|w| {
                        let hay = w.to_string().to_ascii_lowercase();
                        score_text(&hay, &tokens, 1) > 0
                            || selected_bare
                                .iter()
                                .any(|b| !b.is_empty() && hay.contains(b.as_str()))
                    })
                    .take(10)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();

        let traps: Vec<Value> = self
            .context
            .traps
            .iter()
            .filter(|trap| {
                let hay = format!(
                    "{} {} {} {}",
                    trap.id,
                    trap.kind,
                    trap.summary,
                    trap.subjects.join(" ")
                )
                .to_ascii_lowercase();
                score_text(&hay, &tokens, 1) > 0
                    || trap.subjects.iter().any(|s| matches_selected_table(s))
            })
            .take(10)
            .map(|t| serde_json::to_value(t).unwrap_or(Value::Null))
            .collect();

        let ai_reqs = read_ai_requests_summary(&project_root);
        let open_all = ai_reqs
            .get("open_items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut open_ai_requests: Vec<Value> = open_all
            .iter()
            .filter(|r| {
                let hay = r.to_string().to_ascii_lowercase();
                score_text(&hay, &tokens, 1) > 0
                    || selected_bare
                        .iter()
                        .any(|b| !b.is_empty() && hay.contains(b.as_str()))
            })
            .take(10)
            .cloned()
            .collect();
        if open_ai_requests.is_empty() {
            open_ai_requests = open_all.into_iter().take(5).collect();
        }

        json!({
            "query": query,
            "tokens": tokens,
            "matched_tables": matched_tables,
            "lineage_neighbors": {
                "upstream_tables": upstream.into_iter().collect::<Vec<_>>(),
                "downstream_tables": downstream.into_iter().collect::<Vec<_>>(),
                "edges": lineage_edges,
            },
            "standards": {
                "glossary": matched_glossary,
                "metrics": matched_metrics,
                "codesets": matched_codesets,
            },
            "saved_sql": saved_sql,
            "active_waivers": active_waivers,
            "traps": traps,
            "open_ai_requests": open_ai_requests,
        })
    }

    pub(super) fn call_get_project_assets(
        &self,
        req_id: Value,
        _args: &Map<String, Value>,
    ) -> Value {
        let payload = self.build_project_assets_json();
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_assemble_task_context(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let query = match required_string_arg(args, "query") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let explicit_tables: Vec<String> = match args.get("tables") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(arr)) => {
                let mut out = Vec::new();
                for item in arr {
                    let Some(s) = item.as_str() else {
                        return jsonrpc_error(
                            req_id,
                            ERR_INVALID_PARAMS,
                            "Invalid params: 'tables' entries must be strings".to_string(),
                        );
                    };
                    out.push(s.to_string());
                }
                out
            }
            Some(_) => {
                return jsonrpc_error(
                    req_id,
                    ERR_INVALID_PARAMS,
                    "Invalid params: 'tables' must be an array of strings".to_string(),
                );
            }
        };
        let max_tables = match optional_positive_int_arg(
            args,
            "max_tables",
            MAX_ALLOWED_CONTEXT_TABLES as u64,
        ) {
            Ok(v) => v.map(|n| n as usize).unwrap_or(DEFAULT_MAX_CONTEXT_TABLES),
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let include_saved_sql = match optional_bool_arg(args, "include_saved_sql") {
            Ok(v) => v.unwrap_or(true),
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let payload =
            self.build_task_context_json(&query, &explicit_tables, max_tables, include_saved_sql);
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_list_saved_sql(&self, req_id: Value, args: &Map<String, Value>) -> Value {
        let query = match optional_string_arg(args, "query") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let name = match optional_string_arg(args, "name") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let include_sql = match optional_bool_arg(args, "include_sql") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let payload = self.build_saved_sql_json(query.as_deref(), name.as_deref(), include_sql);
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_get_patrol_history(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let limit = match optional_positive_int_arg(args, "limit", MAX_PATROL_LIMIT as u64) {
            Ok(v) => v.map(|n| n as usize).unwrap_or(DEFAULT_PATROL_LIMIT),
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let archive_id = match optional_string_arg(args, "archive_id") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let include_diff = match optional_bool_arg(args, "include_diff") {
            Ok(v) => v.unwrap_or(true),
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let payload = self.build_patrol_history_json(limit, archive_id.as_deref(), include_diff);
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_get_semantic_audit(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let status = match optional_string_arg(args, "status") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let table = match optional_string_arg(args, "table") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let limit = match optional_positive_int_arg(args, "limit", MAX_AUDIT_LIMIT as u64) {
            Ok(v) => v.map(|n| n as usize).unwrap_or(DEFAULT_AUDIT_LIMIT),
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let payload = self.build_semantic_audit_json(status.as_deref(), table.as_deref(), limit);
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_list_governance_waivers(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let include_cleaning = match optional_bool_arg(args, "include_cleaning_rules") {
            Ok(v) => v.unwrap_or(true),
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let project_root = self.context.project_root();
        let (waiver_count, waivers) = read_waivers_json(&project_root);
        let cleaning_rules = if include_cleaning {
            Some(read_lineage_cleaning_rules(&project_root))
        } else {
            None
        };
        let payload = json!({
            "waiver_count": waiver_count,
            "waivers": waivers,
            "lineage_cleaning_rules": cleaning_rules,
        });
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_get_masking_view_sql(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let table_name = match required_string_arg(args, "table") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let dialect = match optional_string_arg(args, "dialect") {
            Ok(v) => v.unwrap_or_else(|| "mysql".to_string()),
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let Some(table) = self.find_table_by_name(&table_name) else {
            return tool_result_error(req_id, format!("table not found: {table_name}"));
        };
        let project_root = self.context.project_root();
        let spec = load_masking_spec(&project_root).unwrap_or_default();
        let bare = table.name.rsplit('.').next().unwrap_or(&table.name);
        let mut bindings: Vec<ColumnMaskBinding> = spec
            .bindings
            .into_iter()
            .filter(|b| {
                b.enabled
                    && (b.table.eq_ignore_ascii_case(&table.name)
                        || b.table.eq_ignore_ascii_case(bare))
            })
            .collect();
        let explicit_cols: BTreeSet<String> = bindings
            .iter()
            .map(|b| b.column.to_ascii_lowercase())
            .collect();
        for col in &table.columns {
            if explicit_cols.contains(&col.name.to_ascii_lowercase()) {
                continue;
            }
            let eff =
                resolve_column_governance(&table.name, &col.name, Some(&self.context.governance));
            let level = eff.security_level.unwrap_or(SecurityLevel::L2);
            let alg = if matches!(eff.pii_state, Some(PiiState::Confirmed)) {
                policy_to_algorithm(eff.mask_policy, SecurityLevel::L3.max(level))
            } else {
                policy_to_algorithm(eff.mask_policy, level)
            };
            if let Some(algorithm) = alg {
                bindings.push(ColumnMaskBinding {
                    table: table.name.clone(),
                    column: col.name.clone(),
                    rule: None,
                    algorithm,
                    enabled: true,
                    note: Some("derived from governance.yaml".to_string()),
                });
            }
        }
        let table_meta = schema_table_to_meta(table);
        let raw_sql = generate_masking_view_sql(&table_meta, &bindings, &dialect);
        let sql = if !dialect.trim().eq_ignore_ascii_case("sqlite")
            && raw_sql.starts_with("CREATE VIEW ")
        {
            raw_sql.replacen("CREATE VIEW ", "CREATE OR REPLACE VIEW ", 1)
        } else {
            raw_sql
        };
        let view_name = format!("v_masked_{bare}");
        let payload = json!({
            "table": table.name,
            "view_name": view_name,
            "dialect": dialect,
            "binding_count": bindings.len(),
            "bindings": bindings,
            "sql": sql,
        });
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn build_query_heat_json(&self, tier: &str, limit: usize) -> Value {
        let project_root = self.context.project_root();
        let Some(report) = load_query_heat(&project_root) else {
            let templates: Vec<Value> = system_query_log_templates()
                .into_iter()
                .map(|(engine, sql)| json!({ "engine": engine, "sql": sql }))
                .collect();
            return json!({
                "available": false,
                "path": QUERY_HEAT_FILE,
                "system_query_log_templates": templates,
            });
        };
        let tier_lower = tier.trim().to_ascii_lowercase();
        let filter_all = tier_lower.is_empty() || tier_lower == "all";
        let tables: Vec<_> = report
            .tables
            .into_iter()
            .filter(|t| filter_all || t.tier.eq_ignore_ascii_case(&tier_lower))
            .take(limit)
            .collect();
        json!({
            "available": true,
            "path": QUERY_HEAT_FILE,
            "generated_at": report.generated_at,
            "source_format": report.source_format,
            "total_queries_parsed": report.total_queries_parsed,
            "hot_count": report.hot_count,
            "warm_count": report.warm_count,
            "cold_count": report.cold_count,
            "zombie_count": report.zombie_count,
            "tier_filter": if filter_all { "all".to_string() } else { tier_lower },
            "tables": tables,
            "frequent_joins": report.frequent_joins,
            "inferred_lineage": report.inferred_lineage,
            "zombie_tables": report.zombie_tables,
            "warnings": report.warnings,
        })
    }

    pub(super) fn call_get_table_heat_and_joins(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let tier = match optional_string_arg(args, "tier") {
            Ok(v) => v.unwrap_or_else(|| "all".to_string()),
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let tier_lower = tier.to_ascii_lowercase();
        if !matches!(
            tier_lower.as_str(),
            "hot" | "warm" | "cold" | "zombie" | "all"
        ) {
            return jsonrpc_error(
                req_id,
                ERR_INVALID_PARAMS,
                format!("Invalid params: unsupported tier '{tier}'"),
            );
        }
        let limit = match optional_positive_int_arg(args, "limit", MAX_HEAT_LIMIT as u64) {
            Ok(v) => v.map(|n| n as usize).unwrap_or(DEFAULT_HEAT_LIMIT),
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let payload = self.build_query_heat_json(&tier_lower, limit);
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_compile_metric_sql(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let metric = match required_string_arg(args, "metric") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let dimensions = match optional_string_array_arg(args, "dimensions") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let date_from = match optional_string_arg(args, "date_from") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let date_to = match optional_string_arg(args, "date_to") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let time_column = match optional_string_arg(args, "time_column") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let where_clauses = match optional_string_array_arg(args, "where_clauses") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let limit = match optional_positive_int_arg(args, "limit", 100_000) {
            Ok(v) => v.map(|n| n as usize),
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let dialect = match optional_string_arg(args, "dialect") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let req = MetricCompileRequest {
            metric,
            dimensions,
            date_from,
            date_to,
            time_column,
            where_clauses,
            limit,
            dialect,
        };
        let project_root = self.context.project_root();
        match compile_metric_from_project(&project_root, &req) {
            Ok(compiled) => tool_result_ok(req_id, &compiled),
            Err(err) => tool_result_error(req_id, err),
        }
    }

    pub(super) fn call_run_golden_sql_eval(
        &self,
        req_id: Value,
        _args: &Map<String, Value>,
    ) -> Value {
        let project_root = self.context.project_root();
        match run_golden_eval(&project_root) {
            Ok(report) => tool_result_ok(req_id, &report),
            Err(err) => tool_result_error(req_id, err),
        }
    }
}

fn optional_string_array_arg(args: &Map<String, Value>, key: &str) -> Result<Vec<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(arr)) => {
            let mut out = Vec::new();
            for item in arr {
                let Some(s) = item.as_str() else {
                    return Err(format!("Invalid params: '{key}' entries must be strings"));
                };
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    out.push(trimmed.to_string());
                }
            }
            Ok(out)
        }
        Some(_) => Err(format!(
            "Invalid params: '{key}' must be an array of strings"
        )),
    }
}
