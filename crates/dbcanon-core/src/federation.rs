//! Multi-engine federated catalog link detection and environment schema diffing.

use std::collections::{BTreeMap, BTreeSet};

use dbcanon_types::{ColumnMeta, ScanSnapshot, TableMeta};
use serde::{Deserialize, Serialize};

/// A single environment and engine snapshot registered in a federated catalog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FederatedSource {
    pub env_name: String,
    pub engine: String,
    pub database: String,
    pub snapshot: ScanSnapshot,
}

/// Detected cross-engine table synchronization link between two federated sources.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CrossEngineLink {
    pub from_env: String,
    pub from_engine: String,
    pub from_table: String,
    pub to_env: String,
    pub to_engine: String,
    pub to_table: String,
    pub reason: String,
}

/// Column-level drift entry reported between two environments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvColumnDrift {
    pub column: String,
    pub change_kind: String,
    pub from_type: Option<String>,
    pub to_type: Option<String>,
    pub breaking: bool,
}

/// Table-level drift entry reported between two environments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvTableDrift {
    pub table: String,
    pub status: String,
    pub column_drifts: Vec<EnvColumnDrift>,
    pub breaking: bool,
}

/// Aggregated schema diff report between two federated environment snapshots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvironmentDiffReport {
    pub from_env: String,
    pub to_env: String,
    pub tables_added: usize,
    pub tables_removed: usize,
    pub tables_modified: usize,
    pub breaking_count: usize,
    pub drifts: Vec<EnvTableDrift>,
}

fn clean_ident(raw: &str) -> String {
    raw.trim()
        .trim_matches(|ch| matches!(ch, '`' | '"' | '\'' | '[' | ']'))
        .to_ascii_lowercase()
}

fn normalize_bare_table_name(raw: &str) -> String {
    let bare = raw.trim().rsplit('.').next().unwrap_or(raw);
    clean_ident(bare)
}

fn strip_sync_prefix(bare: &str) -> Option<&str> {
    for prefix in ["ods_", "raw_", "stg_"] {
        if let Some(rest) = bare.strip_prefix(prefix) {
            if !rest.is_empty() {
                return Some(rest);
            }
        }
    }
    None
}

fn normalize_env_table_key(database: &str, table: &str) -> String {
    let parts: Vec<String> = table
        .split('.')
        .map(clean_ident)
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() {
        return String::new();
    }
    let db = clean_ident(database);
    if parts.len() >= 2 && !db.is_empty() && parts[0] == db {
        parts[1..].join(".")
    } else {
        parts.join(".")
    }
}

fn ordered_pair(
    a_env: &str,
    a_engine: &str,
    a_table: &str,
    b_env: &str,
    b_engine: &str,
    b_table: &str,
    reason: String,
) -> CrossEngineLink {
    let left_key = (
        a_engine.trim().to_ascii_lowercase(),
        a_env.trim().to_ascii_lowercase(),
        a_table.trim().to_ascii_lowercase(),
    );
    let right_key = (
        b_engine.trim().to_ascii_lowercase(),
        b_env.trim().to_ascii_lowercase(),
        b_table.trim().to_ascii_lowercase(),
    );
    if left_key <= right_key {
        CrossEngineLink {
            from_env: a_env.to_string(),
            from_engine: a_engine.to_string(),
            from_table: a_table.to_string(),
            to_env: b_env.to_string(),
            to_engine: b_engine.to_string(),
            to_table: b_table.to_string(),
            reason,
        }
    } else {
        CrossEngineLink {
            from_env: b_env.to_string(),
            from_engine: b_engine.to_string(),
            from_table: b_table.to_string(),
            to_env: a_env.to_string(),
            to_engine: a_engine.to_string(),
            to_table: a_table.to_string(),
            reason,
        }
    }
}

/// Detects cross-engine table sync links across federated sources deterministically.
pub fn detect_cross_engine_links(sources: &[FederatedSource]) -> Vec<CrossEngineLink> {
    let mut links = BTreeSet::new();
    for (i, left) in sources.iter().enumerate() {
        for right in &sources[i + 1..] {
            if left.engine.trim().eq_ignore_ascii_case(right.engine.trim()) {
                continue;
            }
            for left_table in &left.snapshot.catalog.tables {
                let left_bare = normalize_bare_table_name(&left_table.name);
                if left_bare.is_empty() {
                    continue;
                }
                let left_core = strip_sync_prefix(&left_bare).unwrap_or(left_bare.as_str());
                for right_table in &right.snapshot.catalog.tables {
                    let right_bare = normalize_bare_table_name(&right_table.name);
                    if right_bare.is_empty() {
                        continue;
                    }
                    let reason = if left_bare == right_bare {
                        Some(format!("normalized_table_name:{left_bare}"))
                    } else {
                        let right_core =
                            strip_sync_prefix(&right_bare).unwrap_or(right_bare.as_str());
                        if left_core == right_core {
                            Some(format!("prefixed_sync_table:{left_core}"))
                        } else {
                            None
                        }
                    };
                    if let Some(reason) = reason {
                        links.insert(ordered_pair(
                            &left.env_name,
                            &left.engine,
                            &left_table.name,
                            &right.env_name,
                            &right.engine,
                            &right_table.name,
                            reason,
                        ));
                    }
                }
            }
        }
    }
    links.into_iter().collect()
}

fn normalize_sql_type(raw: &str) -> String {
    let upper = raw.trim().to_ascii_uppercase();
    let mut compact = String::with_capacity(upper.len());
    let mut prev_space = false;
    for ch in upper.chars() {
        if ch.is_whitespace() {
            if !prev_space && !compact.is_empty() {
                compact.push(' ');
            }
            prev_space = true;
        } else {
            if ch == ')' && compact.ends_with(' ') {
                compact.pop();
            }
            if (ch == ',' || ch == '(') && compact.ends_with(' ') {
                compact.pop();
            }
            compact.push(ch);
            prev_space = ch == ',' || ch == '(';
        }
    }
    let normalized = compact.trim().to_string();
    match normalized.as_str() {
        "INT1" => "TINYINT".to_string(),
        "INT2" => "SMALLINT".to_string(),
        "INT4" | "INTEGER" => "INT".to_string(),
        "INT8" => "BIGINT".to_string(),
        "FLOAT4" | "REAL" => "FLOAT".to_string(),
        "FLOAT8" | "DOUBLE PRECISION" => "DOUBLE".to_string(),
        "BOOL" => "BOOLEAN".to_string(),
        _ => {
            if let Some(rest) = normalized.strip_prefix("CHARACTER VARYING") {
                format!("VARCHAR{rest}")
            } else if let Some(rest) = normalized.strip_prefix("NUMERIC") {
                format!("DECIMAL{rest}")
            } else {
                normalized
            }
        }
    }
}

fn parse_type_base_and_args(norm: &str) -> (&str, Vec<u32>) {
    if let Some((base, rest)) = norm.split_once('(') {
        let args = rest
            .trim_end_matches(')')
            .split(',')
            .filter_map(|part| part.trim().parse::<u32>().ok())
            .collect();
        (base.trim(), args)
    } else {
        (norm.trim(), Vec::new())
    }
}

fn int_rank(base: &str) -> Option<u8> {
    match base {
        "TINYINT" => Some(1),
        "SMALLINT" => Some(2),
        "MEDIUMINT" => Some(3),
        "INT" => Some(4),
        "BIGINT" => Some(5),
        _ => None,
    }
}

fn is_unbounded_text(base: &str) -> bool {
    matches!(
        base,
        "TEXT" | "TINYTEXT" | "MEDIUMTEXT" | "LONGTEXT" | "STRING" | "CLOB"
    )
}

fn is_safe_widening(from_norm: &str, to_norm: &str) -> bool {
    let (from_base, from_args) = parse_type_base_and_args(from_norm);
    let (to_base, to_args) = parse_type_base_and_args(to_norm);

    if let (Some(a), Some(b)) = (int_rank(from_base), int_rank(to_base)) {
        return b >= a;
    }
    if from_base == "FLOAT" && to_base == "DOUBLE" {
        return true;
    }
    if from_base == "DECIMAL" && to_base == "DECIMAL" {
        if let (Some(&p1), Some(&s1), Some(&p2), Some(&s2)) = (
            from_args.first(),
            from_args.get(1),
            to_args.first(),
            to_args.get(1),
        ) {
            return p2 >= p1 && s2 >= s1 && (p2.saturating_sub(s2)) >= (p1.saturating_sub(s1));
        }
    }
    if matches!(from_base, "CHAR" | "VARCHAR" | "NVARCHAR" | "VARCHAR2") {
        if is_unbounded_text(to_base) {
            return true;
        }
        if matches!(to_base, "VARCHAR" | "NVARCHAR" | "VARCHAR2") {
            if let (Some(&n1), Some(&n2)) = (from_args.first(), to_args.first()) {
                return n2 >= n1;
            }
        }
        if from_base == "CHAR" && to_base == "CHAR" {
            if let (Some(&n1), Some(&n2)) = (from_args.first(), to_args.first()) {
                return n2 >= n1;
            }
        }
    }
    from_base == "DATE" && matches!(to_base, "DATETIME" | "TIMESTAMP")
}

fn index_columns(table: &TableMeta) -> BTreeMap<String, &ColumnMeta> {
    let mut map = BTreeMap::new();
    for col in &table.columns {
        map.entry(clean_ident(&col.name)).or_insert(col);
    }
    map
}

fn diff_table_columns(from_table: &TableMeta, to_table: &TableMeta) -> Vec<EnvColumnDrift> {
    let from_cols = index_columns(from_table);
    let to_cols = index_columns(to_table);
    let mut keys = BTreeSet::new();
    keys.extend(from_cols.keys().cloned());
    keys.extend(to_cols.keys().cloned());

    let mut drifts = Vec::new();
    for key in keys {
        match (from_cols.get(&key), to_cols.get(&key)) {
            (Some(fc), None) => drifts.push(EnvColumnDrift {
                column: fc.name.clone(),
                change_kind: "removed".to_string(),
                from_type: Some(fc.data_type.clone()),
                to_type: None,
                breaking: true,
            }),
            (None, Some(tc)) => drifts.push(EnvColumnDrift {
                column: tc.name.clone(),
                change_kind: "added".to_string(),
                from_type: None,
                to_type: Some(tc.data_type.clone()),
                breaking: false,
            }),
            (Some(fc), Some(tc)) => {
                let from_norm = normalize_sql_type(&fc.data_type);
                let to_norm = normalize_sql_type(&tc.data_type);
                if from_norm != to_norm {
                    let breaking = !is_safe_widening(&from_norm, &to_norm);
                    drifts.push(EnvColumnDrift {
                        column: tc.name.clone(),
                        change_kind: "type_changed".to_string(),
                        from_type: Some(fc.data_type.clone()),
                        to_type: Some(tc.data_type.clone()),
                        breaking,
                    });
                }
            }
            (None, None) => {}
        }
    }
    drifts
}

fn index_tables(source: &FederatedSource) -> BTreeMap<String, &TableMeta> {
    let mut map = BTreeMap::new();
    for table in &source.snapshot.catalog.tables {
        let key = normalize_env_table_key(&source.database, &table.name);
        if !key.is_empty() {
            map.entry(key).or_insert(table);
        }
    }
    map
}

/// Computes a deterministic environment schema diff report from `from` to `to`.
pub fn diff_environments(from: &FederatedSource, to: &FederatedSource) -> EnvironmentDiffReport {
    let from_tables = index_tables(from);
    let to_tables = index_tables(to);
    let mut keys = BTreeSet::new();
    keys.extend(from_tables.keys().cloned());
    keys.extend(to_tables.keys().cloned());

    let mut tables_added = 0usize;
    let mut tables_removed = 0usize;
    let mut tables_modified = 0usize;
    let mut breaking_count = 0usize;
    let mut drifts = Vec::new();

    for key in keys {
        match (from_tables.get(&key), to_tables.get(&key)) {
            (Some(ft), None) => {
                tables_removed += 1;
                breaking_count += 1;
                drifts.push(EnvTableDrift {
                    table: ft.name.clone(),
                    status: "removed".to_string(),
                    column_drifts: Vec::new(),
                    breaking: true,
                });
            }
            (None, Some(tt)) => {
                tables_added += 1;
                drifts.push(EnvTableDrift {
                    table: tt.name.clone(),
                    status: "added".to_string(),
                    column_drifts: Vec::new(),
                    breaking: false,
                });
            }
            (Some(ft), Some(tt)) => {
                let column_drifts = diff_table_columns(ft, tt);
                if !column_drifts.is_empty() {
                    tables_modified += 1;
                    let col_breaking = column_drifts.iter().filter(|d| d.breaking).count();
                    breaking_count += col_breaking;
                    drifts.push(EnvTableDrift {
                        table: tt.name.clone(),
                        status: "modified".to_string(),
                        column_drifts,
                        breaking: col_breaking > 0,
                    });
                }
            }
            (None, None) => {}
        }
    }

    EnvironmentDiffReport {
        from_env: from.env_name.clone(),
        to_env: to.env_name.clone(),
        tables_added,
        tables_removed,
        tables_modified,
        breaking_count,
        drifts,
    }
}

fn escape_md_cell(value: &str) -> String {
    value.replace('|', "\\|")
}

/// Renders an `EnvironmentDiffReport` into deterministic PR-comment Markdown.
pub fn render_environment_diff_markdown(report: &EnvironmentDiffReport) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "### Environment Schema Diff: `{}` -> `{}`\n\n",
        escape_md_cell(&report.from_env),
        escape_md_cell(&report.to_env),
    ));
    out.push_str("| Metric | Value |\n");
    out.push_str("| --- | ---: |\n");
    out.push_str(&format!("| Tables Added | {} |\n", report.tables_added));
    out.push_str(&format!("| Tables Removed | {} |\n", report.tables_removed));
    out.push_str(&format!(
        "| Tables Modified | {} |\n",
        report.tables_modified
    ));
    out.push_str(&format!(
        "| Breaking Changes | {} |\n",
        report.breaking_count
    ));

    if report.drifts.is_empty() {
        out.push_str("\nNo schema drift detected.\n");
        return out;
    }

    out.push_str("\n| Table | Status | Breaking | Details |\n");
    out.push_str("| --- | --- | --- | --- |\n");
    for drift in &report.drifts {
        let breaking_label = if drift.breaking { "YES" } else { "no" };
        let details = match drift.status.as_str() {
            "added" => "table added".to_string(),
            "removed" => "table removed".to_string(),
            _ => drift
                .column_drifts
                .iter()
                .map(|col| match col.change_kind.as_str() {
                    "added" => format!(
                        "`{}`: added (`{}`)",
                        escape_md_cell(&col.column),
                        escape_md_cell(col.to_type.as_deref().unwrap_or(""))
                    ),
                    "removed" => format!(
                        "`{}`: removed (`{}`)",
                        escape_md_cell(&col.column),
                        escape_md_cell(col.from_type.as_deref().unwrap_or(""))
                    ),
                    _ => format!(
                        "`{}`: type_changed (`{}` -> `{}`)",
                        escape_md_cell(&col.column),
                        escape_md_cell(col.from_type.as_deref().unwrap_or("")),
                        escape_md_cell(col.to_type.as_deref().unwrap_or(""))
                    ),
                })
                .collect::<Vec<_>>()
                .join("; "),
        };
        out.push_str(&format!(
            "| `{}` | {} | {} | {} |\n",
            escape_md_cell(&drift.table),
            drift.status,
            breaking_label,
            details
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use dbcanon_types::{Catalog, ColumnMeta, TableMeta};

    use super::*;

    fn col(name: &str, data_type: &str) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable: true,
            comment: None,
            primary_key: false,
            unique: false,
            comment_source: None,
        }
    }

    fn source(
        env: &str,
        engine: &str,
        database: &str,
        tables: Vec<(&str, Vec<ColumnMeta>)>,
    ) -> FederatedSource {
        let catalog_tables = tables
            .into_iter()
            .map(|(name, columns)| TableMeta {
                name: name.to_string(),
                kind: "table".to_string(),
                comment: None,
                columns,
            })
            .collect();
        FederatedSource {
            env_name: env.to_string(),
            engine: engine.to_string(),
            database: database.to_string(),
            snapshot: ScanSnapshot {
                catalog: Catalog {
                    tables: catalog_tables,
                    foreign_keys: Default::default(),
                },
                routines: Vec::new(),
                profiles: Vec::new(),
            },
        }
    }

    #[test]
    fn cross_engine_links_are_deterministic_and_deduplicated() {
        let mysql = source(
            "prod",
            "mysql",
            "shop",
            vec![
                ("shop.orders", vec![col("id", "BIGINT")]),
                ("users", vec![col("id", "BIGINT")]),
            ],
        );
        let doris = source(
            "dw",
            "doris",
            "analytics",
            vec![
                ("analytics.ods_orders", vec![col("id", "BIGINT")]),
                ("analytics.orders", vec![col("id", "BIGINT")]),
                ("analytics.users", vec![col("id", "BIGINT")]),
            ],
        );
        let mysql_staging = source(
            "staging",
            "mysql",
            "shop_stg",
            vec![("orders", vec![col("id", "BIGINT")])],
        );

        let a = detect_cross_engine_links(&[mysql.clone(), doris.clone(), mysql_staging.clone()]);
        let b = detect_cross_engine_links(&[doris, mysql_staging, mysql]);
        assert_eq!(a, b);
        assert!(a.iter().all(|link| link.from_engine != link.to_engine));
        assert!(a
            .iter()
            .any(|link| link.reason == "normalized_table_name:orders"));
        assert!(a
            .iter()
            .any(|link| link.reason == "prefixed_sync_table:orders"));
        assert!(a
            .iter()
            .any(|link| link.reason == "normalized_table_name:users"));
    }

    #[test]
    fn diff_environments_detects_added_removed_modified_and_breaking_changes() {
        let dev = source(
            "dev",
            "postgres",
            "app_dev",
            vec![
                ("app_dev.legacy_logs", vec![col("id", "BIGINT")]),
                (
                    "app_dev.orders",
                    vec![
                        col("id", "INT"),
                        col("amount", "INT"),
                        col("code", "VARCHAR(64)"),
                        col("deprecated_note", "TEXT"),
                        col("status", "VARCHAR(32)"),
                    ],
                ),
            ],
        );
        let prod = source(
            "prod",
            "postgres",
            "app_prod",
            vec![
                (
                    "app_prod.orders",
                    vec![
                        col("id", "INTEGER"),
                        col("amount", "BIGINT"),
                        col("code", "VARCHAR(16)"),
                        col("status", "INT"),
                        col("currency", "VARCHAR(8)"),
                    ],
                ),
                ("app_prod.payments", vec![col("id", "BIGINT")]),
            ],
        );

        let report = diff_environments(&dev, &prod);
        assert_eq!(report.from_env, "dev");
        assert_eq!(report.to_env, "prod");
        assert_eq!(report.tables_added, 1);
        assert_eq!(report.tables_removed, 1);
        assert_eq!(report.tables_modified, 1);
        assert_eq!(report.breaking_count, 4);

        let orders = report
            .drifts
            .iter()
            .find(|d| d.table.ends_with("orders"))
            .unwrap();
        assert!(orders.breaking);
        let amount = orders
            .column_drifts
            .iter()
            .find(|c| c.column == "amount")
            .unwrap();
        assert!(!amount.breaking);
        let code = orders
            .column_drifts
            .iter()
            .find(|c| c.column == "code")
            .unwrap();
        assert!(code.breaking);
        let status = orders
            .column_drifts
            .iter()
            .find(|c| c.column == "status")
            .unwrap();
        assert!(status.breaking);
        let deprecated = orders
            .column_drifts
            .iter()
            .find(|c| c.column == "deprecated_note")
            .unwrap();
        assert!(deprecated.breaking);
        let currency = orders
            .column_drifts
            .iter()
            .find(|c| c.column == "currency")
            .unwrap();
        assert!(!currency.breaking);
        assert!(orders.column_drifts.iter().all(|c| c.column != "id"));
    }

    #[test]
    fn render_environment_diff_markdown_is_deterministic() {
        let dev = source(
            "dev",
            "sqlite",
            "main",
            vec![("orders", vec![col("id", "INT")])],
        );
        let prod = source(
            "prod",
            "sqlite",
            "main",
            vec![
                ("orders", vec![col("id", "BIGINT")]),
                ("audit", vec![col("id", "INT")]),
            ],
        );
        let report = diff_environments(&dev, &prod);
        let md1 = render_environment_diff_markdown(&report);
        let md2 = render_environment_diff_markdown(&report);
        assert_eq!(md1, md2);
        assert!(md1.contains("### Environment Schema Diff: `dev` -> `prod`"));
        assert!(md1.contains("| Tables Added | 1 |"));
        assert!(md1.contains("| Breaking Changes | 0 |"));
        assert!(md1.contains("`id`: type_changed (`INT` -> `BIGINT`)"));
    }

    #[test]
    fn render_environment_diff_markdown_handles_no_drift() {
        let env = source(
            "prod",
            "mysql",
            "shop",
            vec![("orders", vec![col("id", "INT")])],
        );
        let report = diff_environments(&env, &env);
        assert!(report.drifts.is_empty());
        let md = render_environment_diff_markdown(&report);
        assert!(md.contains("No schema drift detected."));
    }
}
