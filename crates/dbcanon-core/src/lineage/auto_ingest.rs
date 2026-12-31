use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::lineage::LineageInputFile;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoIngestSummary {
    pub format: String,
    pub task_count: usize,
    pub table_names: Vec<String>,
}

const DML_DDL_PREFIXES: [&str; 6] = ["INSERT", "CREATE", "MERGE", "UPDATE", "REPLACE", "DROP"];

pub fn is_dbt_manifest(val: &Value) -> bool {
    let Some(obj) = val.as_object() else {
        return false;
    };
    let has_nodes = obj.get("nodes").is_some_and(Value::is_object);
    if !has_nodes {
        return false;
    }
    let has_metadata = obj
        .get("metadata")
        .and_then(Value::as_object)
        .is_some_and(|meta| {
            meta.contains_key("dbt_schema_version") || meta.contains_key("dbt_version")
        });
    let has_sources = obj.get("sources").is_some_and(Value::is_object);
    has_metadata || has_sources
}

pub fn is_dolphinscheduler_workflow(val: &Value) -> bool {
    match val {
        Value::Object(obj) => {
            if obj.get("taskDefinitionList").is_some_and(Value::is_array) {
                return true;
            }
            obj.get("processDefinition")
                .and_then(Value::as_object)
                .is_some_and(|pd| pd.get("taskDefinitionList").is_some_and(Value::is_array))
        }
        Value::Array(items) => items.iter().any(is_dolphinscheduler_workflow),
        _ => false,
    }
}

pub fn is_scheduler_tasks_json(val: &Value) -> bool {
    let Some(tasks) = val
        .as_object()
        .and_then(|o| o.get("tasks"))
        .and_then(Value::as_array)
    else {
        return false;
    };
    tasks.iter().any(|item| extract_task_sql(item).is_some())
}

fn sanitize_name(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() {
        "task".to_string()
    } else {
        trimmed.to_string()
    }
}

fn first_non_empty<'a>(obj: &'a serde_json::Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    for key in keys {
        if let Some(s) = obj.get(*key).and_then(Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    None
}

fn replace_dbt_jinja(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut rest = sql;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        let Some(end) = after_open.find("}}") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let expr = after_open[..end].trim();
        let replacement = extract_dbt_macro_table(expr);
        if let Some(tbl) = replacement {
            out.push_str(&tbl);
        } else {
            out.push_str(&rest[start..start + 2 + end + 2]);
        }
        rest = &after_open[end + 2..];
    }
    out.push_str(rest);
    out
}

fn extract_dbt_macro_table(expr: &str) -> Option<String> {
    let quoted = extract_quoted_args(expr);
    if expr.starts_with("ref(") || expr.starts_with("ref ") {
        return quoted.into_iter().last();
    }
    if expr.starts_with("source(") || expr.starts_with("source ") {
        return quoted.into_iter().last();
    }
    None
}

fn extract_quoted_args(expr: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut chars = expr.chars();
    while let Some(ch) = chars.next() {
        if ch == '\'' || ch == '"' {
            let quote = ch;
            let mut value = String::new();
            for next in chars.by_ref() {
                if next == quote {
                    break;
                }
                value.push(next);
            }
            if !value.trim().is_empty() {
                args.push(value.trim().to_string());
            }
        }
    }
    args
}

fn leading_keyword(sql: &str) -> Option<String> {
    let mut s = sql.trim_start();
    loop {
        if let Some(rest) = s.strip_prefix("--") {
            s = rest
                .split_once('\n')
                .map(|(_, r)| r)
                .unwrap_or("")
                .trim_start();
        } else if let Some(rest) = s.strip_prefix("/*") {
            s = rest
                .split_once("*/")
                .map(|(_, r)| r)
                .unwrap_or("")
                .trim_start();
        } else {
            break;
        }
    }
    s.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .find(|tok| !tok.is_empty())
        .map(|tok| tok.to_ascii_uppercase())
}

fn normalize_dbt_sql(target: &str, raw_sql: &str) -> String {
    let replaced = replace_dbt_jinja(raw_sql);
    let trimmed = replaced.trim().trim_end_matches(';').trim();
    let has_target =
        leading_keyword(trimmed).is_some_and(|kw| DML_DDL_PREFIXES.contains(&kw.as_str()));
    if has_target {
        format!("{trimmed};")
    } else {
        format!("CREATE OR REPLACE VIEW {target} AS\n{trimmed};")
    }
}

fn synthesize_depends_sql(target: &str, deps: &[String]) -> String {
    let mut sql = format!("INSERT INTO {target}\nSELECT * FROM {}", deps[0]);
    for dep in deps.iter().skip(1) {
        sql.push_str(&format!("\nJOIN {dep} ON 1 = 1"));
    }
    sql.push(';');
    sql
}

fn extract_dbt_entries(val: &Value) -> (Vec<LineageInputFile>, Vec<String>) {
    let Some(nodes) = val
        .as_object()
        .and_then(|o| o.get("nodes"))
        .and_then(Value::as_object)
    else {
        return (Vec::new(), Vec::new());
    };
    let mut files = Vec::new();
    let mut tables = BTreeSet::new();
    let mut keys: Vec<&String> = nodes.keys().collect();
    keys.sort();
    for key in keys {
        let Some(node) = nodes.get(key).and_then(Value::as_object) else {
            continue;
        };
        let resource_type = node
            .get("resource_type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !matches!(resource_type.as_str(), "model" | "seed" | "snapshot") {
            continue;
        }
        let target = first_non_empty(node, &["alias", "name"])
            .unwrap_or_else(|| key.rsplit('.').next().unwrap_or(key.as_str()));
        let safe = sanitize_name(target);
        let sql_text = first_non_empty(
            node,
            &["compiled_code", "compiled_sql", "raw_code", "raw_sql"],
        );
        let mut deps = Vec::new();
        if let Some(dep_nodes) = node
            .get("depends_on")
            .and_then(Value::as_object)
            .and_then(|d| d.get("nodes"))
            .and_then(Value::as_array)
        {
            let mut seen = BTreeSet::new();
            for dep in dep_nodes {
                if let Some(s) = dep.as_str() {
                    let bare = s.rsplit('.').next().unwrap_or(s).trim();
                    if !bare.is_empty() && seen.insert(bare.to_ascii_lowercase()) {
                        deps.push(bare.to_string());
                    }
                }
            }
        }
        let final_sql = if let Some(raw) = sql_text {
            tables.insert(target.to_string());
            for d in &deps {
                tables.insert(d.clone());
            }
            Some(normalize_dbt_sql(&safe, raw))
        } else if !deps.is_empty() {
            tables.insert(target.to_string());
            for d in &deps {
                tables.insert(d.clone());
            }
            Some(synthesize_depends_sql(&safe, &deps))
        } else {
            None
        };
        if let Some(sql) = final_sql {
            files.push(LineageInputFile::new(format!("dbt:{safe}.sql"), sql));
        }
    }
    (files, tables.into_iter().collect())
}

fn extract_task_sql(item: &Value) -> Option<String> {
    let obj = item.as_object()?;
    if let Some(s) = first_non_empty(obj, &["sql", "rawScript", "script", "hql", "query"]) {
        return Some(s.to_string());
    }
    if let Some(params) = obj.get("taskParams") {
        let parsed_storage;
        let params_obj = match params {
            Value::Object(map) => Some(map),
            Value::String(text) => {
                parsed_storage = serde_json::from_str::<Value>(text).ok();
                parsed_storage.as_ref().and_then(Value::as_object)
            }
            _ => None,
        };
        if let Some(map) = params_obj {
            if let Some(s) = first_non_empty(map, &["sql", "rawScript", "script", "hql", "query"]) {
                return Some(s.to_string());
            }
        }
    }
    None
}

fn collect_dolphinscheduler_lists<'a>(val: &'a Value, lists: &mut Vec<&'a Vec<Value>>) {
    match val {
        Value::Object(obj) => {
            if let Some(list) = obj.get("taskDefinitionList").and_then(Value::as_array) {
                lists.push(list);
            }
            if let Some(pd) = obj.get("processDefinition") {
                collect_dolphinscheduler_lists(pd, lists);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_dolphinscheduler_lists(item, lists);
            }
        }
        _ => {}
    }
}

fn extract_scheduler_entries(val: &Value, is_ds: bool) -> (Vec<LineageInputFile>, Vec<String>) {
    let mut task_lists = Vec::new();
    if is_ds {
        collect_dolphinscheduler_lists(val, &mut task_lists);
    } else if let Some(list) = val
        .as_object()
        .and_then(|o| o.get("tasks"))
        .and_then(Value::as_array)
    {
        task_lists.push(list);
    }
    let mut files = Vec::new();
    let mut tables = BTreeSet::new();
    let mut counter = 0usize;
    for list in task_lists {
        for item in list {
            let Some(sql) = extract_task_sql(item) else {
                continue;
            };
            counter += 1;
            let raw_name = item
                .as_object()
                .and_then(|o| {
                    first_non_empty(o, &["name", "taskName", "task_name", "id"])
                        .map(str::to_string)
                        .or_else(|| o.get("code").and_then(Value::as_i64).map(|c| c.to_string()))
                })
                .unwrap_or_else(|| format!("task_{counter}"));
            let safe = sanitize_name(&raw_name);
            let trimmed = sql.trim().trim_end_matches(';').trim();
            let normalized = format!("{trimmed};");
            tables.insert(safe.clone());
            files.push(LineageInputFile::new(
                format!("scheduler:{safe}.sql"),
                normalized,
            ));
        }
    }
    (files, tables.into_iter().collect())
}

pub fn expand_json_input(content: &str) -> Option<Vec<LineageInputFile>> {
    let val: Value = serde_json::from_str(content.trim()).ok()?;
    if is_dbt_manifest(&val) {
        let (files, _) = extract_dbt_entries(&val);
        return (!files.is_empty()).then_some(files);
    }
    if is_dolphinscheduler_workflow(&val) {
        let (files, _) = extract_scheduler_entries(&val, true);
        return (!files.is_empty()).then_some(files);
    }
    if is_scheduler_tasks_json(&val) {
        let (files, _) = extract_scheduler_entries(&val, false);
        return (!files.is_empty()).then_some(files);
    }
    None
}

pub fn parse_dbt_or_scheduler_summary(_filename: &str, content: &str) -> Option<AutoIngestSummary> {
    let val: Value = serde_json::from_str(content.trim()).ok()?;
    if is_dbt_manifest(&val) {
        let (files, table_names) = extract_dbt_entries(&val);
        if files.is_empty() {
            return None;
        }
        return Some(AutoIngestSummary {
            format: "dbt_manifest".to_string(),
            task_count: files.len(),
            table_names,
        });
    }
    if is_dolphinscheduler_workflow(&val) {
        let (files, table_names) = extract_scheduler_entries(&val, true);
        if files.is_empty() {
            return None;
        }
        return Some(AutoIngestSummary {
            format: "dolphinscheduler".to_string(),
            task_count: files.len(),
            table_names,
        });
    }
    if is_scheduler_tasks_json(&val) {
        let (files, table_names) = extract_scheduler_entries(&val, false);
        if files.is_empty() {
            return None;
        }
        return Some(AutoIngestSummary {
            format: "scheduler_json".to_string(),
            task_count: files.len(),
            table_names,
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lineage::{analyze_files, expand_input_files};

    #[test]
    fn expands_dbt_manifest_with_compiled_sql_and_depends_only() {
        let manifest = r#"{
            "metadata": { "dbt_schema_version": "https://schemas.getdbt.com/dbt/manifest/v11.json" },
            "nodes": {
                "model.retail.dwd_orders": {
                    "resource_type": "model",
                    "name": "dwd_orders",
                    "compiled_code": "SELECT o.order_id, o.amount FROM ods_orders o JOIN ods_users u ON o.user_id = u.user_id",
                    "depends_on": { "nodes": ["source.retail.ods_orders", "source.retail.ods_users"] }
                },
                "model.retail.ads_summary": {
                    "resource_type": "model",
                    "name": "ads_summary",
                    "depends_on": { "nodes": ["model.retail.dwd_orders"] }
                },
                "test.retail.not_null_order_id": {
                    "resource_type": "test",
                    "name": "not_null_order_id"
                }
            }
        }"#;
        let summary = parse_dbt_or_scheduler_summary("manifest.json", manifest).unwrap();
        assert_eq!(summary.format, "dbt_manifest");
        assert_eq!(summary.task_count, 2);
        let expanded = expand_input_files(&[LineageInputFile::new("manifest.json", manifest)]);
        assert_eq!(expanded.len(), 2);
        assert!(expanded.iter().any(|f| f.name == "dbt:dwd_orders.sql"
            && f.content.contains("CREATE OR REPLACE VIEW dwd_orders AS")));
        assert!(expanded
            .iter()
            .any(|f| f.name == "dbt:ads_summary.sql"
                && f.content.contains("INSERT INTO ads_summary")));
        let graph = analyze_files(&[LineageInputFile::new("manifest.json", manifest)]);
        assert!(graph.edges.len() >= 2);
    }

    #[test]
    fn expands_dolphinscheduler_workflow_with_string_task_params() {
        let workflow = r#"{
            "name": "daily_etl",
            "taskDefinitionList": [
                {
                    "name": "load_dwd_orders",
                    "taskParams": "{\"sql\":\"INSERT INTO dwd_orders SELECT id, amount FROM ods_orders\"}"
                },
                {
                    "name": "load_ads_gmv",
                    "taskParams": { "sql": "INSERT INTO ads_gmv SELECT SUM(amount) FROM dwd_orders" }
                }
            ]
        }"#;
        let summary = parse_dbt_or_scheduler_summary("workflow.json", workflow).unwrap();
        assert_eq!(summary.format, "dolphinscheduler");
        assert_eq!(summary.task_count, 2);
        let expanded = expand_input_files(&[LineageInputFile::new("workflow.json", workflow)]);
        assert_eq!(expanded.len(), 2);
        assert!(expanded
            .iter()
            .any(|f| f.name == "scheduler:load_dwd_orders.sql"));
        assert!(expanded
            .iter()
            .any(|f| f.name == "scheduler:load_ads_gmv.sql"));
    }

    #[test]
    fn expands_generic_scheduler_tasks_json() {
        let json = r#"{
            "tasks": [
                { "name": "job_one", "sql": "INSERT INTO dws_sales SELECT * FROM dwd_sales" }
            ]
        }"#;
        let summary = parse_dbt_or_scheduler_summary("jobs.json", json).unwrap();
        assert_eq!(summary.format, "scheduler_json");
        assert_eq!(summary.task_count, 1);
    }
}
