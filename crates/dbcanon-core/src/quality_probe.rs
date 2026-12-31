//! Lightweight, strictly read-only table quality probe planning and evaluation.

use dbcanon_sql::dialect::SqlDialect;
use dbcanon_types::TableMeta;
use serde::{Deserialize, Serialize};

const DEFAULT_SAMPLE_LIMIT: u64 = 10_000;
const MIN_SAMPLE_LIMIT: u64 = 100;
const MAX_SAMPLE_LIMIT: u64 = 100_000;
const DEFAULT_MAX_COLUMNS: usize = 12;
const MIN_MAX_COLUMNS: usize = 1;
const MAX_MAX_COLUMNS: usize = 32;

const FRESHNESS_NAME_PRIORITY: &[&str] = &[
    "updated_at",
    "update_time",
    "modified_at",
    "etl_time",
    "created_at",
    "biz_date",
    "dt",
    "ds",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProbeDialect {
    Sqlite,
    Postgres,
    Mysql,
    Doris,
    StarRocks,
    Clickhouse,
    Mssql,
}

impl ProbeDialect {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "sqlite" | "sqlite3" => Some(Self::Sqlite),
            "postgres" | "postgresql" | "pg" => Some(Self::Postgres),
            "mysql" | "mariadb" => Some(Self::Mysql),
            "doris" => Some(Self::Doris),
            "starrocks" | "star-rocks" | "star_rocks" => Some(Self::StarRocks),
            "clickhouse" | "ch" => Some(Self::Clickhouse),
            "mssql" | "sqlserver" | "sql-server" | "sql_server" | "tsql" | "azuresql" => {
                Some(Self::Mssql)
            }
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Postgres => "postgres",
            Self::Mysql => "mysql",
            Self::Doris => "doris",
            Self::StarRocks => "starrocks",
            Self::Clickhouse => "clickhouse",
            Self::Mssql => "mssql",
        }
    }

    pub fn to_sql_dialect(self) -> SqlDialect {
        match self {
            Self::Sqlite => SqlDialect::Sqlite,
            Self::Postgres => SqlDialect::PostgreSql,
            Self::Mysql => SqlDialect::Mysql,
            Self::Doris => SqlDialect::Doris,
            Self::StarRocks => SqlDialect::StarRocks,
            Self::Clickhouse => SqlDialect::ClickHouse,
            Self::Mssql => SqlDialect::Mssql,
        }
    }

    pub fn quote_ident(self, ident: &str) -> String {
        match self {
            Self::Sqlite | Self::Postgres => {
                format!("\"{}\"", ident.replace('"', "\"\""))
            }
            Self::Mysql | Self::Doris | Self::StarRocks | Self::Clickhouse => {
                format!("`{}`", ident.replace('`', "``"))
            }
            Self::Mssql => {
                format!("[{}]", ident.replace(']', "]]"))
            }
        }
    }

    pub fn quote_table(self, table: &str) -> String {
        let parts: Vec<String> = table
            .split('.')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(|part| self.quote_ident(part))
            .collect();
        if parts.is_empty() {
            self.quote_ident(table.trim())
        } else {
            parts.join(".")
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbeOptions {
    pub sample_limit: u64,
    pub max_columns: usize,
}

impl Default for ProbeOptions {
    fn default() -> Self {
        Self {
            sample_limit: DEFAULT_SAMPLE_LIMIT,
            max_columns: DEFAULT_MAX_COLUMNS,
        }
    }
}

impl ProbeOptions {
    pub fn normalized(self) -> Self {
        Self {
            sample_limit: self.sample_limit.clamp(MIN_SAMPLE_LIMIT, MAX_SAMPLE_LIMIT),
            max_columns: self.max_columns.clamp(MIN_MAX_COLUMNS, MAX_MAX_COLUMNS),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableProbeSqlPlan {
    pub dialect: ProbeDialect,
    pub table: String,
    pub sample_limit: u64,
    pub freshness_column: Option<String>,
    pub pk_columns: Vec<String>,
    pub sql: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityHealthBadge {
    Healthy,
    Warning,
    Critical,
}

impl QualityHealthBadge {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Warning => "warning",
            Self::Critical => "critical",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Healthy => "健康",
            Self::Warning => "警告",
            Self::Critical => "严重",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnQualityMetric {
    pub column: String,
    pub null_count: u64,
    pub null_rate: f64,
    pub distinct_count: u64,
    pub distinct_ratio: f64,
    pub health: QualityHealthBadge,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableQualityProbeReport {
    pub table: String,
    pub sampled_rows: u64,
    pub freshness_column: Option<String>,
    pub latest_freshness: Option<String>,
    pub pk_duplicate_count: Option<u64>,
    pub columns: Vec<ColumnQualityMetric>,
    pub health: QualityHealthBadge,
    pub warnings: Vec<String>,
}

fn is_temporal_type(data_type: &str) -> bool {
    let lower = data_type.trim().to_ascii_lowercase();
    lower.contains("timestamp")
        || lower.contains("datetime")
        || lower.contains("date")
        || lower.contains("time")
}

/// Identifies the best candidate column for table freshness probing.
pub fn detect_freshness_column(table: &TableMeta) -> Option<String> {
    for target in FRESHNESS_NAME_PRIORITY {
        if let Some(col) = table
            .columns
            .iter()
            .find(|col| col.name.trim().eq_ignore_ascii_case(target))
        {
            return Some(col.name.clone());
        }
    }

    for hint in ["update", "modif", "etl", "create", "biz_date"] {
        if let Some(col) = table.columns.iter().find(|col| {
            is_temporal_type(&col.data_type) && col.name.to_ascii_lowercase().contains(hint)
        }) {
            return Some(col.name.clone());
        }
    }

    table
        .columns
        .iter()
        .find(|col| is_temporal_type(&col.data_type))
        .map(|col| col.name.clone())
}

fn build_pk_duplicate_expr(dialect: ProbeDialect, pk_columns: &[String]) -> Option<String> {
    match pk_columns {
        [] => None,
        [single] => {
            let quoted = dialect.quote_ident(single);
            Some(format!("COUNT({quoted}) - COUNT(DISTINCT {quoted})"))
        }
        many => {
            let key_expr = match dialect {
                ProbeDialect::Sqlite | ProbeDialect::Postgres => {
                    let parts: Vec<String> = many
                        .iter()
                        .map(|col| {
                            format!(
                                "COALESCE(CAST({} AS TEXT), '__DBCANON_NULL__')",
                                dialect.quote_ident(col)
                            )
                        })
                        .collect();
                    format!("({})", parts.join(" || '|' || "))
                }
                ProbeDialect::Mysql | ProbeDialect::Doris | ProbeDialect::StarRocks => {
                    let parts: Vec<String> = many
                        .iter()
                        .map(|col| {
                            format!(
                                "COALESCE(CAST({} AS CHAR), '__DBCANON_NULL__')",
                                dialect.quote_ident(col)
                            )
                        })
                        .collect();
                    format!("CONCAT({})", parts.join(", '|', "))
                }
                ProbeDialect::Mssql => {
                    let parts: Vec<String> = many
                        .iter()
                        .map(|col| {
                            format!(
                                "COALESCE(CAST({} AS NVARCHAR(MAX)), '__DBCANON_NULL__')",
                                dialect.quote_ident(col)
                            )
                        })
                        .collect();
                    format!("CONCAT({})", parts.join(", '|', "))
                }
                ProbeDialect::Clickhouse => {
                    let parts: Vec<String> = many
                        .iter()
                        .map(|col| {
                            format!(
                                "COALESCE(CAST({} AS String), '__DBCANON_NULL__')",
                                dialect.quote_ident(col)
                            )
                        })
                        .collect();
                    format!("CONCAT({})", parts.join(", '|', "))
                }
            };
            Some(format!("COUNT(*) - COUNT(DISTINCT {key_expr})"))
        }
    }
}

fn push_unique_name(target: &mut Vec<String>, candidate: &str) {
    if !target
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(candidate))
    {
        target.push(candidate.to_string());
    }
}

/// Generates a single strictly read-only probe SQL query that passes `dbcanon_sql::check_readonly_sql`.
///
/// Because `dbcanon_sql::check_readonly_sql` forbids `LIMIT` inside subqueries, sampling bounds
/// rows via `ROW_NUMBER() OVER (...) AS _probe_rn` and an outer `WHERE _probe_rn <= sample_limit`.
pub fn generate_table_probe_sql(
    dialect: ProbeDialect,
    table: &TableMeta,
    opts: ProbeOptions,
) -> TableProbeSqlPlan {
    let opts = opts.normalized();
    let freshness_column = detect_freshness_column(table);
    let pk_columns: Vec<String> = table
        .columns
        .iter()
        .filter(|col| col.primary_key)
        .map(|col| col.name.clone())
        .collect();

    let mut selected_columns: Vec<String> = Vec::new();
    for pk in &pk_columns {
        if selected_columns.len() >= opts.max_columns {
            break;
        }
        push_unique_name(&mut selected_columns, pk);
    }
    if let Some(ref fresh) = freshness_column {
        if selected_columns.len() < opts.max_columns {
            push_unique_name(&mut selected_columns, fresh);
        }
    }
    for col in &table.columns {
        if selected_columns.len() >= opts.max_columns {
            break;
        }
        push_unique_name(&mut selected_columns, &col.name);
    }

    let mut inner_columns: Vec<String> = Vec::new();
    for col in &selected_columns {
        push_unique_name(&mut inner_columns, col);
    }
    for pk in &pk_columns {
        push_unique_name(&mut inner_columns, pk);
    }
    if let Some(ref fresh) = freshness_column {
        push_unique_name(&mut inner_columns, fresh);
    }

    let order_clause = if let Some(ref fresh) = freshness_column {
        format!("ORDER BY {} DESC", dialect.quote_ident(fresh))
    } else if let Some(first_pk) = pk_columns.first() {
        format!("ORDER BY {}", dialect.quote_ident(first_pk))
    } else if let Some(first_col) = selected_columns.first() {
        format!("ORDER BY {}", dialect.quote_ident(first_col))
    } else {
        String::new()
    };

    let mut inner_projection: Vec<String> = if inner_columns.is_empty() {
        vec!["1 AS _probe_one".to_string()]
    } else {
        inner_columns
            .iter()
            .map(|col| dialect.quote_ident(col))
            .collect()
    };
    inner_projection.push(format!("ROW_NUMBER() OVER ({order_clause}) AS _probe_rn"));

    let mut outer_projection = vec!["COUNT(*) AS _sampled_rows".to_string()];
    if let Some(ref fresh) = freshness_column {
        outer_projection.push(format!(
            "MAX({}) AS _latest_freshness",
            dialect.quote_ident(fresh)
        ));
    }
    if let Some(pk_expr) = build_pk_duplicate_expr(dialect, &pk_columns) {
        outer_projection.push(format!("{pk_expr} AS _pk_dup_count"));
    }
    for (idx, col) in selected_columns.iter().enumerate() {
        let quoted = dialect.quote_ident(col);
        outer_projection.push(format!(
            "SUM(CASE WHEN {quoted} IS NULL THEN 1 ELSE 0 END) AS _null_{idx}"
        ));
        outer_projection.push(format!("COUNT(DISTINCT {quoted}) AS _distinct_{idx}"));
    }

    let quoted_table = dialect.quote_table(&table.name);
    let sql = format!(
        "SELECT {} FROM (SELECT {} FROM {}) AS _probe_sample WHERE _probe_rn <= {}",
        outer_projection.join(", "),
        inner_projection.join(", "),
        quoted_table,
        opts.sample_limit
    );

    TableProbeSqlPlan {
        dialect,
        table: table.name.clone(),
        sample_limit: opts.sample_limit,
        freshness_column,
        pk_columns,
        sql,
    }
}

/// Evaluates raw aggregated probe counters into health badges and warnings.
pub fn evaluate_probe_metrics(
    table: &str,
    sampled_rows: u64,
    freshness_column: Option<String>,
    latest_freshness: Option<String>,
    pk_duplicate_count: Option<u64>,
    raw_columns: Vec<(String, u64, u64)>,
) -> TableQualityProbeReport {
    let mut warnings = Vec::new();
    let mut health = QualityHealthBadge::Healthy;

    if sampled_rows == 0 {
        warnings.push("采样行数为 0，无法评估空值率与基数分布。".to_string());
    }

    if let Some(dups) = pk_duplicate_count {
        if dups > 0 {
            health = QualityHealthBadge::Critical;
            warnings.push(format!("主键存在 {dups} 条重复记录。"));
        }
    }

    let mut columns = Vec::with_capacity(raw_columns.len());
    for (column, null_count, distinct_count) in raw_columns {
        let clamped_null = null_count.min(sampled_rows);
        let clamped_distinct = distinct_count.min(sampled_rows);
        let null_rate = if sampled_rows == 0 {
            0.0
        } else {
            clamped_null as f64 / sampled_rows as f64
        };
        let distinct_ratio = if sampled_rows == 0 {
            0.0
        } else {
            clamped_distinct as f64 / sampled_rows as f64
        };

        let col_health = if sampled_rows > 0 && null_rate >= 0.9 {
            warnings.push(format!(
                "字段 {column} 空值率达到 {:.1}%，属于严重缺失。",
                null_rate * 100.0
            ));
            QualityHealthBadge::Critical
        } else if sampled_rows > 0 && null_rate >= 0.5 {
            warnings.push(format!(
                "字段 {column} 空值率达到 {:.1}%，需关注数据完整性。",
                null_rate * 100.0
            ));
            QualityHealthBadge::Warning
        } else {
            QualityHealthBadge::Healthy
        };

        if col_health > health {
            health = col_health;
        }

        columns.push(ColumnQualityMetric {
            column,
            null_count: clamped_null,
            null_rate,
            distinct_count: clamped_distinct,
            distinct_ratio,
            health: col_health,
        });
    }

    TableQualityProbeReport {
        table: table.to_string(),
        sampled_rows,
        freshness_column,
        latest_freshness,
        pk_duplicate_count,
        columns,
        health,
        warnings,
    }
}

/// Renders a deterministic Markdown summary for a table quality probe report.
pub fn render_quality_probe_markdown(report: &TableQualityProbeReport) -> String {
    let mut out = format!("# 表质量探查报告：{}\n\n", report.table);
    out.push_str(&format!(
        "- 整体健康度：{} (`{}`)\n",
        report.health.label_zh(),
        report.health.as_str()
    ));
    out.push_str(&format!("- 采样行数：{}\n", report.sampled_rows));
    match (&report.freshness_column, &report.latest_freshness) {
        (Some(col), Some(val)) => {
            out.push_str(&format!("- 新鲜度字段：`{col}`（最新值：`{val}`）\n"));
        }
        (Some(col), None) => {
            out.push_str(&format!("- 新鲜度字段：`{col}`（无有效值）\n"));
        }
        _ => {
            out.push_str("- 新鲜度字段：未检测到\n");
        }
    }
    if let Some(dups) = report.pk_duplicate_count {
        out.push_str(&format!("- 主键重复计数：{dups}\n"));
    }

    if !report.warnings.is_empty() {
        out.push_str("\n## 风险提示\n\n");
        for warning in &report.warnings {
            out.push_str(&format!("- {warning}\n"));
        }
    }

    out.push_str("\n## 字段质量明细\n\n");
    out.push_str("| 字段 | 空值数 | 空值率 | 去重基数 | 唯一率 | 健康度 |\n");
    out.push_str("| --- | ---: | ---: | ---: | ---: | --- |\n");
    for col in &report.columns {
        out.push_str(&format!(
            "| {} | {} | {:.1}% | {} | {:.1}% | {} |\n",
            col.column,
            col.null_count,
            col.null_rate * 100.0,
            col.distinct_count,
            col.distinct_ratio * 100.0,
            col.health.label_zh(),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_sql::check_readonly_sql;
    use dbcanon_types::ColumnMeta;

    fn col(name: &str, data_type: &str, primary_key: bool) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable: !primary_key,
            comment: None,
            primary_key,
            unique: primary_key,
            comment_source: None,
        }
    }

    fn sample_table(name: &str) -> TableMeta {
        TableMeta {
            name: name.to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![
                col("tenant_id", "BIGINT", true),
                col("order_id", "BIGINT", true),
                col("amount", "DECIMAL(12,2)", false),
                col("note", "TEXT", false),
                col("created_at", "TIMESTAMP", false),
                col("updated_at", "TIMESTAMP", false),
            ],
        }
    }

    #[test]
    fn dialect_parse_and_identifier_quoting_work() {
        assert_eq!(ProbeDialect::parse("pg"), Some(ProbeDialect::Postgres));
        assert_eq!(ProbeDialect::parse("SQLite3"), Some(ProbeDialect::Sqlite));
        assert_eq!(ProbeDialect::parse("mariadb"), Some(ProbeDialect::Mysql));
        assert_eq!(
            ProbeDialect::parse("starrocks"),
            Some(ProbeDialect::StarRocks)
        );
        assert_eq!(ProbeDialect::parse("mssql"), Some(ProbeDialect::Mssql));
        assert_eq!(
            ProbeDialect::Mssql.quote_table("dbo.orders"),
            "[dbo].[orders]"
        );
        assert_eq!(ProbeDialect::parse("ch"), Some(ProbeDialect::Clickhouse));
        assert_eq!(ProbeDialect::parse("oracle"), None);

        assert_eq!(
            ProbeDialect::Postgres.quote_table("app.orders"),
            "\"app\".\"orders\""
        );
        assert_eq!(
            ProbeDialect::Mysql.quote_table("app.orders"),
            "`app`.`orders`"
        );
        assert_eq!(ProbeDialect::Sqlite.quote_ident("a\"b"), "\"a\"\"b\"");
        assert_eq!(ProbeDialect::Doris.quote_ident("a`b"), "`a``b`");
    }

    #[test]
    fn detect_freshness_column_prefers_named_candidates_then_temporal_types() {
        let table = sample_table("orders");
        assert_eq!(
            detect_freshness_column(&table).as_deref(),
            Some("updated_at")
        );

        let fallback = TableMeta {
            name: "events".to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![
                col("id", "BIGINT", true),
                col("occurred_on", "DATE", false),
                col("payload", "TEXT", false),
            ],
        };
        assert_eq!(
            detect_freshness_column(&fallback).as_deref(),
            Some("occurred_on")
        );

        let none = TableMeta {
            name: "dim_code".to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![
                col("code", "VARCHAR(16)", true),
                col("label", "TEXT", false),
            ],
        };
        assert_eq!(detect_freshness_column(&none), None);
    }

    #[test]
    fn probe_options_clamp_bounds() {
        let opts = ProbeOptions {
            sample_limit: 1,
            max_columns: 0,
        }
        .normalized();
        assert_eq!(opts.sample_limit, 100);
        assert_eq!(opts.max_columns, 1);

        let high = ProbeOptions {
            sample_limit: 9_999_999,
            max_columns: 99,
        }
        .normalized();
        assert_eq!(high.sample_limit, 100_000);
        assert_eq!(high.max_columns, 32);
    }

    #[test]
    fn generated_sql_passes_readonly_validator_for_all_dialects() {
        let table = sample_table("dwd.dwd_orders");
        for dialect in [
            ProbeDialect::Sqlite,
            ProbeDialect::Postgres,
            ProbeDialect::Mysql,
            ProbeDialect::Doris,
            ProbeDialect::Clickhouse,
        ] {
            let plan = generate_table_probe_sql(dialect, &table, ProbeOptions::default());
            assert!(plan.sql.starts_with("SELECT "));
            assert!(!plan.sql.contains(';'));
            assert_eq!(plan.freshness_column.as_deref(), Some("updated_at"));
            assert_eq!(plan.pk_columns, vec!["tenant_id", "order_id"]);
            let checked = check_readonly_sql(&plan.sql, dialect.to_sql_dialect());
            assert!(
                checked.is_ok(),
                "dialect {dialect:?} failed readonly check: {:?}\nsql: {}",
                checked.err(),
                plan.sql
            );
        }
    }

    #[test]
    fn generated_sql_handles_single_pk_and_empty_table() {
        let single_pk = TableMeta {
            name: "users".to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![col("id", "BIGINT", true), col("name", "VARCHAR", false)],
        };
        let plan =
            generate_table_probe_sql(ProbeDialect::Postgres, &single_pk, ProbeOptions::default());
        assert!(plan
            .sql
            .contains("COUNT(\"id\") - COUNT(DISTINCT \"id\") AS _pk_dup_count"));
        assert!(check_readonly_sql(&plan.sql, ProbeDialect::Postgres.to_sql_dialect()).is_ok());

        let empty = TableMeta {
            name: "empty_tbl".to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: Vec::new(),
        };
        let empty_plan =
            generate_table_probe_sql(ProbeDialect::Sqlite, &empty, ProbeOptions::default());
        assert!(check_readonly_sql(&empty_plan.sql, ProbeDialect::Sqlite.to_sql_dialect()).is_ok());
    }

    #[test]
    fn evaluate_probe_metrics_and_markdown_classify_health() {
        let report = evaluate_probe_metrics(
            "orders",
            100,
            Some("updated_at".to_string()),
            Some("2026-12-23T12:00:00Z".to_string()),
            Some(2),
            vec![
                ("id".to_string(), 0, 98),
                ("note".to_string(), 60, 10),
                ("legacy_code".to_string(), 95, 2),
            ],
        );
        assert_eq!(report.health, QualityHealthBadge::Critical);
        assert_eq!(report.columns[0].health, QualityHealthBadge::Healthy);
        assert_eq!(report.columns[1].health, QualityHealthBadge::Warning);
        assert_eq!(report.columns[2].health, QualityHealthBadge::Critical);
        assert!(report.warnings.len() >= 3);

        let md = render_quality_probe_markdown(&report);
        assert!(md.contains("# 表质量探查报告：orders"));
        assert!(md.contains("legacy_code"));
        assert!(md.contains("95.0%"));
        assert!(md.contains("主键存在 2 条重复记录"));
    }

    #[test]
    fn evaluate_probe_metrics_handles_zero_rows() {
        let report = evaluate_probe_metrics(
            "empty_orders",
            0,
            None,
            None,
            Some(0),
            vec![("id".to_string(), 0, 0)],
        );
        assert_eq!(report.health, QualityHealthBadge::Healthy);
        assert_eq!(report.columns[0].null_rate, 0.0);
        assert_eq!(report.columns[0].distinct_ratio, 0.0);
        assert_eq!(report.warnings.len(), 1);
    }
}
