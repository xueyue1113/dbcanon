use std::fs;
use std::path::Path;

use dbcanon_types::standards::{MetricSpec, MetricsDocument};
use serde::{Deserialize, Serialize};

use crate::standards::{DBCANON_DIR, METRICS_FILE};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetricCompileRequest {
    pub metric: String,
    #[serde(default)]
    pub dimensions: Vec<String>,
    #[serde(default)]
    pub date_from: Option<String>,
    #[serde(default)]
    pub date_to: Option<String>,
    #[serde(default)]
    pub time_column: Option<String>,
    #[serde(default)]
    pub where_clauses: Vec<String>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub dialect: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledMetricSql {
    pub metric_name: String,
    pub display_name: String,
    pub sql: String,
    pub source_tables: Vec<String>,
    pub dimensions: Vec<String>,
    pub formula: String,
    pub grain: Option<String>,
    pub warnings: Vec<String>,
}

const FORBIDDEN_KEYWORDS: [&str; 14] = [
    "DROP", "DELETE", "UPDATE", "INSERT", "ALTER", "TRUNCATE", "CREATE", "MERGE", "GRANT",
    "REVOKE", "EXEC", "EXECUTE", "UNION", "REPLACE",
];

fn reject_unsafe_fragment(label: &str, fragment: &str) -> Result<(), String> {
    if fragment.contains(';')
        || fragment.contains("--")
        || fragment.contains("/*")
        || fragment.contains("*/")
    {
        return Err(format!(
            "Unsafe SQL syntax rejected in {label}: semicolons and comments are not allowed"
        ));
    }
    let words: Vec<String> = fragment
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
        .map(|w| w.to_ascii_uppercase())
        .collect();
    for kw in FORBIDDEN_KEYWORDS {
        if words.iter().any(|w| w == kw) {
            return Err(format!(
                "Unsafe keyword '{kw}' rejected in {label}: only read-only expressions are allowed"
            ));
        }
    }
    Ok(())
}

fn is_mssql_dialect(dialect: &str) -> bool {
    matches!(
        dialect,
        "mssql" | "sqlserver" | "sql-server" | "sql_server" | "tsql" | "azuresql"
    )
}

fn quote_ident(name: &str, dialect: &str) -> String {
    if is_mssql_dialect(dialect) {
        return name
            .split('.')
            .map(|part| {
                let clean = part
                    .trim()
                    .trim_matches(|c: char| matches!(c, '`' | '"' | '[' | ']'))
                    .replace(']', "]]");
                format!("[{clean}]")
            })
            .collect::<Vec<_>>()
            .join(".");
    }
    let quote_char = match dialect {
        "mysql" | "mariadb" | "tidb" | "doris" | "starrocks" | "clickhouse" => '`',
        _ => '"',
    };
    name.split('.')
        .map(|part| {
            let clean = part
                .trim()
                .trim_matches(|c: char| matches!(c, '`' | '"' | '[' | ']'));
            format!("{quote_char}{clean}{quote_char}")
        })
        .collect::<Vec<_>>()
        .join(".")
}

fn normalize_key(s: &str) -> String {
    s.trim().to_ascii_lowercase().replace(['-', ' '], "_")
}

fn sanitize_alias(name: &str) -> String {
    let raw: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = raw.trim_matches('_');
    if trimmed.is_empty() {
        "metric_value".to_string()
    } else if trimmed.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("m_{trimmed}")
    } else {
        trimmed.to_string()
    }
}

fn load_metrics_doc(project_root: &Path) -> Result<MetricsDocument, String> {
    let path = project_root.join(DBCANON_DIR).join(METRICS_FILE);
    if !path.is_file() {
        return Err(format!("metrics file not found at {}", path.display()));
    }
    let text = fs::read_to_string(&path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;
    if text.trim().is_empty() {
        return Ok(MetricsDocument::default());
    }
    serde_yaml::from_str(&text).map_err(|err| format!("failed to parse {}: {err}", path.display()))
}

fn find_metric<'a>(doc: &'a MetricsDocument, query: &str) -> Option<&'a MetricSpec> {
    let q_lower = query.trim().to_ascii_lowercase();
    let q_norm = normalize_key(query);
    if q_lower.is_empty() {
        return None;
    }
    doc.metrics.iter().find(|m| {
        m.id.trim().to_ascii_lowercase() == q_lower
            || m.name.trim().to_ascii_lowercase() == q_lower
            || normalize_key(&m.id) == q_norm
            || normalize_key(&m.name) == q_norm
    })
}

fn detect_dialect(project_root: &Path, requested: Option<&str>) -> String {
    if let Some(d) = requested.map(str::trim).filter(|s| !s.is_empty()) {
        return d.to_ascii_lowercase();
    }
    let meta_path = project_root.join(crate::project::PROJECT_META_FILE);
    if let Ok(text) = fs::read_to_string(meta_path) {
        if let Ok(meta) = serde_json::from_str::<crate::project::ProjectMeta>(&text) {
            return meta.db_type.as_str().to_string();
        }
    }
    "postgres".to_string()
}

fn validate_dimension_expr(dim: &str) -> Result<String, String> {
    let trimmed = dim.trim();
    if trimmed.is_empty() {
        return Err("dimension name must not be empty".to_string());
    }
    reject_unsafe_fragment("dimensions", trimmed)?;
    let valid = trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '`' | '"' | '[' | ']'));
    if !valid {
        return Err(format!(
            "Unsafe dimension identifier '{trimmed}': only alphanumeric, '_', and '.' are allowed"
        ));
    }
    Ok(trimmed.to_string())
}

fn validate_date_literal(label: &str, value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    reject_unsafe_fragment(label, trimmed)?;
    if trimmed.contains('\'') {
        return Err(format!(
            "Unsafe character in {label}: single quotes are not allowed"
        ));
    }
    if trimmed.is_empty() {
        return Err(format!("{label} must not be empty"));
    }
    Ok(trimmed.to_string())
}

pub fn compile_metric_from_project(
    project_root: &Path,
    req: &MetricCompileRequest,
) -> Result<CompiledMetricSql, String> {
    let doc = load_metrics_doc(project_root)?;
    let metric = find_metric(&doc, &req.metric).ok_or_else(|| {
        format!(
            "metric '{}' not found in {}",
            req.metric,
            project_root.join(DBCANON_DIR).join(METRICS_FILE).display()
        )
    })?;

    let formula = metric.formula_sql.trim();
    if formula.is_empty() {
        return Err(format!("metric '{}' has an empty formula_sql", metric.id));
    }
    if metric.base_tables.is_empty() {
        return Err(format!("metric '{}' has no base_tables defined", metric.id));
    }

    let dialect = detect_dialect(project_root, req.dialect.as_deref());
    let mut warnings = Vec::new();
    let mut clean_dims = Vec::new();
    for dim in &req.dimensions {
        clean_dims.push(validate_dimension_expr(dim)?);
    }

    let mut filters = Vec::new();
    if let Some(base_filter) = metric
        .filter_sql
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        filters.push(format!("({base_filter})"));
    }

    let time_col = req
        .time_column
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(col) = time_col {
        validate_dimension_expr(col)?;
    }

    if let Some(from_val) = req
        .date_from
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let safe_from = validate_date_literal("date_from", from_val)?;
        let col = time_col.unwrap_or("dt");
        if time_col.is_none() {
            warnings
                .push("No time_column specified; defaulted date filter column to 'dt'".to_string());
        }
        filters.push(format!("{} >= '{safe_from}'", quote_ident(col, &dialect)));
    }
    if let Some(to_val) = req
        .date_to
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let safe_to = validate_date_literal("date_to", to_val)?;
        let col = time_col.unwrap_or("dt");
        if time_col.is_none() && req.date_from.as_deref().is_none_or(|s| s.trim().is_empty()) {
            warnings
                .push("No time_column specified; defaulted date filter column to 'dt'".to_string());
        }
        filters.push(format!("{} <= '{safe_to}'", quote_ident(col, &dialect)));
    }

    for clause in &req.where_clauses {
        let trimmed = clause.trim();
        if trimmed.is_empty() {
            continue;
        }
        reject_unsafe_fragment("where_clauses", trimmed)?;
        filters.push(format!("({trimmed})"));
    }

    if metric.base_tables.len() > 1 {
        warnings.push(format!(
            "Metric declares {} base tables ({}); compiled FROM '{}' as primary source",
            metric.base_tables.len(),
            metric.base_tables.join(", "),
            metric.base_tables[0]
        ));
    }

    let metric_alias = sanitize_alias(&metric.id);
    let quoted_metric_alias = quote_ident(&metric_alias, &dialect);
    let mut select_items = Vec::new();
    let mut group_items = Vec::new();
    for dim in &clean_dims {
        let qd = quote_ident(dim, &dialect);
        select_items.push(qd.clone());
        group_items.push(qd);
    }
    select_items.push(format!("{formula} AS {quoted_metric_alias}"));

    let from_table = quote_ident(&metric.base_tables[0], &dialect);
    let mssql = is_mssql_dialect(&dialect);
    let select_head = match req.limit.filter(|l| *l > 0) {
        Some(limit) if mssql && group_items.is_empty() => format!("SELECT TOP {limit} "),
        _ => "SELECT ".to_string(),
    };
    let mut sql = format!(
        "{select_head}{}\nFROM {from_table}",
        select_items.join(", ")
    );
    if !filters.is_empty() {
        sql.push_str(&format!("\nWHERE {}", filters.join("\n  AND ")));
    }
    if !group_items.is_empty() {
        sql.push_str(&format!("\nGROUP BY {}", group_items.join(", ")));
        sql.push_str(&format!("\nORDER BY {quoted_metric_alias} DESC"));
    }
    if let Some(limit) = req.limit.filter(|l| *l > 0) {
        if mssql {
            if !group_items.is_empty() {
                sql.push_str(&format!("\nOFFSET 0 ROWS FETCH NEXT {limit} ROWS ONLY"));
            }
        } else {
            sql.push_str(&format!("\nLIMIT {limit}"));
        }
    }
    sql.push(';');

    let grain = metric.period.clone().or_else(|| {
        if clean_dims.is_empty() {
            None
        } else {
            Some(clean_dims.join(", "))
        }
    });

    Ok(CompiledMetricSql {
        metric_name: metric.id.clone(),
        display_name: metric.name.clone(),
        sql,
        source_tables: metric.base_tables.clone(),
        dimensions: clean_dims,
        formula: formula.to_string(),
        grain,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::init_demo_workspace;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("dbcanon_mc_{tag}_{}_{nanos}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn compiles_metric_with_dialect_quoting_and_filters() {
        let dir = temp_dir("compile");
        init_demo_workspace(&dir).unwrap();
        let compiled = compile_metric_from_project(
            &dir,
            &MetricCompileRequest {
                metric: "gmv".to_string(),
                dimensions: vec!["shop_id".to_string()],
                date_from: Some("2026-12-01".to_string()),
                date_to: Some("2026-12-31".to_string()),
                time_column: Some("order_dt".to_string()),
                where_clauses: vec!["shop_id > 0".to_string()],
                limit: Some(10),
                dialect: Some("mysql".to_string()),
            },
        )
        .unwrap();
        assert!(compiled.sql.contains("`dwd_trd_order_detail`"));
        assert!(compiled.sql.contains("SUM(amount)"));
        assert!(compiled.sql.contains("GROUP BY `shop_id`"));
        assert!(compiled.sql.contains("LIMIT 10;"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_write_keywords_in_user_inputs() {
        let dir = temp_dir("reject");
        init_demo_workspace(&dir).unwrap();
        let err = compile_metric_from_project(
            &dir,
            &MetricCompileRequest {
                metric: "gmv".to_string(),
                dimensions: vec![],
                date_from: None,
                date_to: None,
                time_column: None,
                where_clauses: vec!["1=1; DROP TABLE ods_orders".to_string()],
                limit: None,
                dialect: None,
            },
        )
        .unwrap_err();
        assert!(err.contains("rejected"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn compiles_metric_for_starrocks_and_mssql() {
        let dir = temp_dir("sr_mssql");
        init_demo_workspace(&dir).unwrap();

        let sr = compile_metric_from_project(
            &dir,
            &MetricCompileRequest {
                metric: "gmv".to_string(),
                dimensions: vec!["shop_id".to_string()],
                date_from: None,
                date_to: None,
                time_column: None,
                where_clauses: vec![],
                limit: Some(5),
                dialect: Some("starrocks".to_string()),
            },
        )
        .unwrap();
        assert!(sr.sql.contains("`dwd_trd_order_detail`"));
        assert!(sr.sql.contains("LIMIT 5;"));

        let mssql_grouped = compile_metric_from_project(
            &dir,
            &MetricCompileRequest {
                metric: "gmv".to_string(),
                dimensions: vec!["shop_id".to_string()],
                date_from: None,
                date_to: None,
                time_column: None,
                where_clauses: vec![],
                limit: Some(5),
                dialect: Some("mssql".to_string()),
            },
        )
        .unwrap();
        assert!(mssql_grouped.sql.contains("[dwd_trd_order_detail]"));
        assert!(mssql_grouped.sql.contains("GROUP BY [shop_id]"));
        assert!(mssql_grouped
            .sql
            .contains("OFFSET 0 ROWS FETCH NEXT 5 ROWS ONLY;"));

        let mssql_flat = compile_metric_from_project(
            &dir,
            &MetricCompileRequest {
                metric: "gmv".to_string(),
                dimensions: vec![],
                date_from: None,
                date_to: None,
                time_column: None,
                where_clauses: vec![],
                limit: Some(1),
                dialect: Some("sqlserver".to_string()),
            },
        )
        .unwrap();
        assert!(mssql_flat.sql.starts_with("SELECT TOP 1 "));
        assert!(mssql_flat.sql.contains("[dwd_trd_order_detail]"));

        let _ = fs::remove_dir_all(&dir);
    }
}
