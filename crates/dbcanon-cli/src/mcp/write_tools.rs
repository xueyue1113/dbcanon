use std::collections::HashSet;
use std::fs;
use std::path::Path;

use dbcanon_export::write_text_atomic;
use dbcanon_types::digest::sha256_hex;
use dbcanon_types::time::now_iso8601;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use serde_yaml::{Mapping, Value as YamlValue};

use super::context::{ANNOTATIONS_FILE, TABLE_NOTE_COLUMN};
use super::handlers::{optional_bool_arg, optional_string_arg, required_string_arg};
use super::protocol::{jsonrpc_error, tool_result_ok, ERR_INVALID_PARAMS};
use super::*;

const MAX_CLEANING_RULES: usize = 50;
const QUERIES_DIR: &str = "queries";
const SAVED_META_DIR: &str = ".saved";
const CLEANING_RULES_REL: &str = ".dbcanon/lineage-cleaning-rules.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct CleaningRuleItem {
    pub id: String,
    pub name: String,
    pub hint: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct CleaningRulesStore {
    #[serde(default)]
    pub active_rule_id: Option<String>,
    #[serde(default)]
    pub last_hint: String,
    #[serde(default)]
    pub rules: Vec<CleaningRuleItem>,
}

fn validate_safe_filename_stem(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("filename must not be empty".to_string());
    }
    if trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains(':')
        || trimmed.contains('\0')
        || Path::new(trimmed).is_absolute()
        || trimmed
            .chars()
            .any(|c| matches!(c, '*' | '?' | '"' | '<' | '>' | '|') || c.is_control())
    {
        return Err(format!(
            "invalid filename (path traversal or forbidden characters): {raw}"
        ));
    }
    let stem = trimmed
        .strip_suffix(".sql")
        .or_else(|| trimmed.strip_suffix(".SQL"))
        .unwrap_or(trimmed)
        .trim();
    if stem.is_empty() || stem == "." || stem == ".." || stem.starts_with('.') {
        return Err(format!("invalid filename stem: {raw}"));
    }
    Ok(stem.to_string())
}

fn slugify_identifier(input: &str, prefix: &str) -> String {
    let mut slug = String::new();
    let mut last_sep = false;
    for ch in input.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_sep = false;
        } else if (ch == '-' || ch == '_' || ch.is_whitespace()) && !slug.is_empty() && !last_sep {
            slug.push('-');
            last_sep = true;
        }
    }
    let trimmed = slug.trim_matches('-').to_string();
    if trimmed.is_empty() {
        let digest = sha256_hex(input.trim().as_bytes());
        format!("{prefix}-{}", &digest[..8])
    } else if trimmed.len() > 64 {
        trimmed[..64].trim_end_matches('-').to_string()
    } else {
        trimmed
    }
}

pub(crate) fn save_sql_query_file(
    project_root: &Path,
    title: &str,
    sql: &str,
    description: Option<&str>,
    tags: &[String],
    filename: Option<&str>,
) -> Result<Value, String> {
    let clean_title = title.trim();
    if clean_title.is_empty() {
        return Err("title must not be empty".to_string());
    }
    if sql.trim().is_empty() {
        return Err("sql must not be empty".to_string());
    }
    let stem = match filename.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => validate_safe_filename_stem(raw)?,
        None => slugify_identifier(clean_title, "query"),
    };
    let queries_dir = project_root.join(QUERIES_DIR);
    let meta_dir = queries_dir.join(SAVED_META_DIR);
    fs::create_dir_all(&meta_dir)
        .map_err(|err| format!("failed to create queries metadata directory: {err}"))?;

    let sql_file = format!("{stem}.sql");
    let sql_rel = format!("{QUERIES_DIR}/{sql_file}");
    let meta_rel = format!("{QUERIES_DIR}/{SAVED_META_DIR}/{stem}.json");
    let sql_path = queries_dir.join(&sql_file);
    let meta_path = meta_dir.join(format!("{stem}.json"));

    let now = now_iso8601();
    let normalized_sql = if sql.ends_with('\n') {
        sql.to_string()
    } else {
        format!("{sql}\n")
    };
    let clean_tags: Vec<String> = tags
        .iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect();
    let clean_desc = description
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(str::to_string);

    let metadata = json!({
        "id": stem,
        "path": sql_rel,
        "title": clean_title,
        "name": clean_title,
        "description": clean_desc,
        "tags": clean_tags,
        "saved_at": now,
        "updated_at": now,
    });
    let meta_text = serde_json::to_string_pretty(&metadata)
        .map_err(|err| format!("failed to serialize saved sql metadata: {err}"))?;

    write_text_atomic(&sql_path, &normalized_sql)
        .map_err(|err| format!("failed to write saved sql file: {err}"))?;
    write_text_atomic(&meta_path, &meta_text)
        .map_err(|err| format!("failed to write saved sql metadata: {err}"))?;

    Ok(json!({
        "status": "saved",
        "id": stem,
        "title": clean_title,
        "path": sql_rel,
        "metadata_path": meta_rel,
        "description": clean_desc,
        "tags": clean_tags,
        "updated_at": now,
    }))
}

fn read_yaml_root(path: &Path) -> Result<Mapping, String> {
    if !path.is_file() {
        return Ok(Mapping::new());
    }
    let text = fs::read_to_string(path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;
    if text.trim().is_empty() {
        return Ok(Mapping::new());
    }
    let value: YamlValue = serde_yaml::from_str(&text)
        .map_err(|err| format!("failed to parse {}: {err}", path.display()))?;
    match value {
        YamlValue::Mapping(map) => Ok(map),
        YamlValue::Null => Ok(Mapping::new()),
        _ => Err(format!("{} must contain a YAML mapping", path.display())),
    }
}

fn get_or_empty_mapping(parent: &Mapping, key: &str) -> Mapping {
    parent
        .get(YamlValue::String(key.to_string()))
        .and_then(YamlValue::as_mapping)
        .cloned()
        .unwrap_or_default()
}

fn yaml_entry_is_confirmed_human(entry: &Mapping) -> bool {
    let confirmed = entry
        .get(YamlValue::String("confirmed".to_string()))
        .and_then(YamlValue::as_bool);
    if confirmed == Some(true) {
        return true;
    }
    let source = entry
        .get(YamlValue::String("source".to_string()))
        .and_then(YamlValue::as_str)
        .map(|s| s.trim().to_ascii_lowercase());
    source.as_deref() == Some("human") && confirmed != Some(false)
}

fn yaml_mapping_to_json(entry: &Mapping) -> Value {
    serde_json::to_value(YamlValue::Mapping(entry.clone())).unwrap_or(Value::Null)
}

pub(crate) fn propose_annotation_note_file(
    project_root: &Path,
    table: &str,
    column: Option<&str>,
    note: &str,
    reason: Option<&str>,
) -> Result<Value, String> {
    let table_key = table.trim();
    if table_key.is_empty() {
        return Err("table must not be empty".to_string());
    }
    let note_text = note.trim();
    if note_text.is_empty() {
        return Err("note must not be empty".to_string());
    }
    let col_key = column
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .unwrap_or(TABLE_NOTE_COLUMN);

    let path = project_root.join(ANNOTATIONS_FILE);
    let mut root = read_yaml_root(&path)?;
    let mut tables = get_or_empty_mapping(&root, "tables");
    let mut table_entry = get_or_empty_mapping(&tables, table_key);
    let mut columns = get_or_empty_mapping(&table_entry, "columns");

    if let Some(existing_map) = columns
        .get(YamlValue::String(col_key.to_string()))
        .and_then(YamlValue::as_mapping)
    {
        if yaml_entry_is_confirmed_human(existing_map) {
            return Ok(json!({
                "status": "skipped_confirmed",
                "path": ANNOTATIONS_FILE,
                "table": table_key,
                "column": col_key,
                "existing": yaml_mapping_to_json(existing_map),
                "guidance": "Existing annotation is confirmed by a human. Call request_human_review to propose a revision instead.",
            }));
        }
    }

    let now = now_iso8601();
    let mut proposal = Mapping::new();
    proposal.insert(
        YamlValue::String("comment".to_string()),
        YamlValue::String(note_text.to_string()),
    );
    proposal.insert(
        YamlValue::String("source".to_string()),
        YamlValue::String("ai".to_string()),
    );
    proposal.insert(
        YamlValue::String("confirmed".to_string()),
        YamlValue::Bool(false),
    );
    proposal.insert(
        YamlValue::String("updated_at".to_string()),
        YamlValue::String(now.clone()),
    );
    proposal.insert(
        YamlValue::String("updated_by".to_string()),
        YamlValue::String("agent".to_string()),
    );
    if let Some(r) = reason.map(str::trim).filter(|s| !s.is_empty()) {
        proposal.insert(
            YamlValue::String("reason".to_string()),
            YamlValue::String(r.to_string()),
        );
    }

    columns.insert(
        YamlValue::String(col_key.to_string()),
        YamlValue::Mapping(proposal),
    );
    table_entry.insert(
        YamlValue::String("columns".to_string()),
        YamlValue::Mapping(columns),
    );
    tables.insert(
        YamlValue::String(table_key.to_string()),
        YamlValue::Mapping(table_entry),
    );
    root.insert(
        YamlValue::String("tables".to_string()),
        YamlValue::Mapping(tables),
    );

    let serialized = serde_yaml::to_string(&YamlValue::Mapping(root))
        .map_err(|err| format!("failed to serialize annotations.yaml: {err}"))?;
    write_text_atomic(&path, &serialized)
        .map_err(|err| format!("failed to write annotations.yaml: {err}"))?;

    Ok(json!({
        "status": "proposed",
        "path": ANNOTATIONS_FILE,
        "table": table_key,
        "column": col_key,
        "level": if col_key == TABLE_NOTE_COLUMN { "table" } else { "column" },
        "note": note_text,
        "source": "ai",
        "confirmed": false,
        "updated_at": now,
    }))
}

pub(crate) fn save_lineage_cleaning_rule_file(
    project_root: &Path,
    name: &str,
    hint: &str,
    id: Option<&str>,
    set_active: bool,
) -> Result<Value, String> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err("name must not be empty".to_string());
    }
    let clean_hint = hint.trim();
    if clean_hint.is_empty() {
        return Err("hint must not be empty".to_string());
    }
    let rule_id = match id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => raw.to_string(),
        None => slugify_identifier(clean_name, "rule"),
    };

    let target = project_root
        .join(".dbcanon")
        .join("lineage-cleaning-rules.json");
    let mut store = match fs::read_to_string(&target) {
        Ok(content) if !content.trim().is_empty() => {
            serde_json::from_str::<CleaningRulesStore>(&content)
                .map_err(|err| format!("failed to parse lineage-cleaning-rules.json: {err}"))?
        }
        Ok(_) => CleaningRulesStore::default(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => CleaningRulesStore::default(),
        Err(err) => return Err(format!("failed to read lineage-cleaning-rules.json: {err}")),
    };

    let now = now_iso8601();
    let new_item = CleaningRuleItem {
        id: rule_id.clone(),
        name: clean_name.to_string(),
        hint: clean_hint.to_string(),
        updated_at: now.clone(),
    };

    let mut updated = false;
    let mut seen = HashSet::new();
    let mut next_rules = Vec::with_capacity(store.rules.len() + 1);
    for existing in store.rules {
        let eid = existing.id.trim().to_string();
        let ename = existing.name.trim().to_string();
        let ehint = existing.hint.trim().to_string();
        if eid.is_empty() || ename.is_empty() || ehint.is_empty() {
            continue;
        }
        if !seen.insert(eid.clone()) {
            continue;
        }
        if eid == rule_id {
            next_rules.push(new_item.clone());
            updated = true;
        } else {
            next_rules.push(CleaningRuleItem {
                id: eid,
                name: ename,
                hint: ehint,
                updated_at: existing.updated_at.trim().to_string(),
            });
        }
        if next_rules.len() >= MAX_CLEANING_RULES {
            break;
        }
    }
    if !updated {
        if next_rules.len() >= MAX_CLEANING_RULES {
            return Err(format!(
                "lineage cleaning rules limit reached ({MAX_CLEANING_RULES}); pass an existing id to update"
            ));
        }
        next_rules.push(new_item.clone());
    }

    store.rules = next_rules;
    store.last_hint = clean_hint.to_string();
    if set_active {
        store.active_rule_id = Some(rule_id.clone());
    } else if let Some(active) = store.active_rule_id.clone() {
        if !store.rules.iter().any(|r| r.id == active) {
            store.active_rule_id = None;
        }
    }

    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("failed to create .dbcanon directory: {err}"))?;
    }
    let payload = serde_json::to_string_pretty(&store)
        .map_err(|err| format!("failed to serialize lineage-cleaning-rules.json: {err}"))?;
    write_text_atomic(&target, &payload)
        .map_err(|err| format!("failed to write lineage-cleaning-rules.json: {err}"))?;

    Ok(json!({
        "status": if updated { "updated" } else { "created" },
        "path": CLEANING_RULES_REL,
        "rule": new_item,
        "active_rule_id": store.active_rule_id,
        "last_hint": store.last_hint,
        "rule_count": store.rules.len(),
    }))
}

fn optional_string_array_arg(args: &Map<String, Value>, key: &str) -> Result<Vec<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let Some(text) = item.as_str() else {
                    return Err(format!("Invalid params: '{key}' items must be strings"));
                };
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    out.push(trimmed.to_string());
                }
            }
            Ok(out)
        }
        Some(_) => Err(format!(
            "Invalid params: field '{key}' must be an array of strings"
        )),
    }
}

impl<'a> McpServer<'a> {
    pub(super) fn call_save_sql_query(&self, req_id: Value, args: &Map<String, Value>) -> Value {
        let title = match required_string_arg(args, "title") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let sql = match required_string_arg(args, "sql") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let description = match optional_string_arg(args, "description") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let tags = match optional_string_array_arg(args, "tags") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let filename = match optional_string_arg(args, "filename") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let project_root = self.context.project_root();
        match save_sql_query_file(
            &project_root,
            &title,
            &sql,
            description.as_deref(),
            &tags,
            filename.as_deref(),
        ) {
            Ok(payload) => tool_result_ok(req_id, &payload),
            Err(message) => jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        }
    }

    pub(super) fn call_propose_annotation_note(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let table = match required_string_arg(args, "table") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let column = match optional_string_arg(args, "column") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let note = match required_string_arg(args, "note") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let reason = match optional_string_arg(args, "reason") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let project_root = self.context.project_root();
        match propose_annotation_note_file(
            &project_root,
            &table,
            column.as_deref(),
            &note,
            reason.as_deref(),
        ) {
            Ok(payload) => tool_result_ok(req_id, &payload),
            Err(message) => jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        }
    }

    pub(super) fn call_save_lineage_cleaning_rule(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let name = match required_string_arg(args, "name") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let hint = match required_string_arg(args, "hint") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let id = match optional_string_arg(args, "id") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let set_active = match optional_bool_arg(args, "set_active") {
            Ok(v) => v.unwrap_or(true),
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let project_root = self.context.project_root();
        match save_lineage_cleaning_rule_file(
            &project_root,
            &name,
            &hint,
            id.as_deref(),
            set_active,
        ) {
            Ok(payload) => tool_result_ok(req_id, &payload),
            Err(message) => jsonrpc_error(req_id, ERR_INVALID_PARAMS, message),
        }
    }
}
