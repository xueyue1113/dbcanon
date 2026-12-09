use std::fmt::Write as FmtWrite;

use gov_types::{DriverKind, GovError, Issue, Metric};

use crate::registry::{CoverageEntry, CoverageInfo, IssueDocument, RegistryDocument};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixDialect {
    Sqlite,
    Mysql,
}

impl FixDialect {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Mysql => "mysql",
        }
    }

    pub fn for_driver(kind: DriverKind) -> Self {
        match kind {
            DriverKind::Sqlite => Self::Sqlite,
            DriverKind::Mysql | DriverKind::Doris => Self::Mysql,
        }
    }

    pub fn from_name(name: &str) -> Result<Self, GovError> {
        match name.trim().to_ascii_lowercase().as_str() {
            "sqlite" | "sqlite3" => Ok(Self::Sqlite),
            "mysql" | "mariadb" | "doris" => Ok(Self::Mysql),
            other => Err(GovError::Unsupported(format!(
                "unsupported fix dialect: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FixStatement {
    Comment {
        table: String,
        column: String,
        text: String,
    },
    Sql {
        sql: String,
    },
}

impl FixStatement {
    pub fn comment(
        table: impl Into<String>,
        column: impl Into<String>,
        text: impl Into<String>,
    ) -> Self {
        Self::Comment {
            table: table.into(),
            column: column.into(),
            text: text.into(),
        }
    }

    pub fn sql(sql: impl Into<String>) -> Self {
        Self::Sql { sql: sql.into() }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FixReport {
    pub dialect: FixDialect,
    pub statements: Vec<FixStatement>,
    pub sql: String,
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FixOptions {
    pub include_metric_suggestions: bool,
}

fn is_dangerous_sql(sql: &str) -> bool {
    let stripped = strip_sql_quotes(sql);
    let upper = stripped.to_ascii_uppercase();
    let words: Vec<&str> = upper
        .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
        .filter(|value| !value.is_empty())
        .collect();
    if words.is_empty() {
        return true;
    }
    if words.len() > 1 && words[1] == "INTO" && matches!(words[0], "SELECT" | "WITH") {
        return true;
    }
    words.iter().any(|word| {
        matches!(
            *word,
            "INSERT"
                | "UPDATE"
                | "DELETE"
                | "DROP"
                | "ALTER"
                | "TRUNCATE"
                | "CREATE"
                | "REPLACE"
                | "GRANT"
                | "REVOKE"
                | "COMMIT"
                | "ROLLBACK"
                | "VACUUM"
                | "ATTACH"
                | "DETACH"
                | "PRAGMA"
                | "CALL"
                | "EXEC"
                | "EXECUTE"
                | "USE"
                | "SET"
                | "LOAD"
                | "COPY"
                | "IMPORT"
                | "EXPORT"
                | "MERGE"
                | "UPSERT"
                | "LOCK"
                | "UNLOCK"
                | "BEGIN"
                | "SAVEPOINT"
                | "REINDEX"
                | "ANALYZE"
        )
    })
}

fn strip_sql_quotes(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();
    let mut quote: Option<char> = None;
    while let Some(ch) = chars.next() {
        if let Some(active) = quote {
            if ch == active {
                if chars.peek() == Some(&active) {
                    chars.next();
                } else {
                    quote = None;
                }
            }
            out.push(' ');
        } else if ch == '\'' || ch == '"' || ch == '`' {
            quote = Some(ch);
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out
}

fn validate_statement(statement: &FixStatement, dialect: FixDialect) -> Result<(), GovError> {
    match statement {
        FixStatement::Comment {
            table,
            column,
            text,
        } => {
            if !is_safe_identifier(table) || !is_safe_identifier(column) {
                return Err(GovError::InvalidInput(format!(
                    "unsafe comment target: {}.{}",
                    table, column
                )));
            }
            if text.contains('\0') {
                return Err(GovError::InvalidInput(
                    "comment text contains NUL".to_string(),
                ));
            }
        }
        FixStatement::Sql { sql } => {
            if is_dangerous_sql(sql) {
                return Err(GovError::Unsupported(format!(
                    "dangerous fix statement rejected: {}",
                    sql.chars().take(120).collect::<String>()
                )));
            }
        }
    }
    let _ = dialect;
    Ok(())
}

fn is_safe_identifier(identifier: &str) -> bool {
    let mut chars = identifier.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() || first == '_' => {}
        _ => return false,
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

fn render_statement(statement: &FixStatement, dialect: FixDialect) -> String {
    match statement {
        FixStatement::Comment {
            table,
            column,
            text,
        } => {
            let _ = dialect;
            format!(
                "SELECT '{}' AS table_name, '{}' AS column_name, '{}' AS suggested_comment",
                escape_sql_string(table),
                escape_sql_string(column),
                escape_sql_string(text)
            )
        }
        FixStatement::Sql { sql } => {
            let trimmed = sql.trim();
            if trimmed.ends_with(';') {
                trimmed.to_string()
            } else {
                format!("{trimmed};")
            }
        }
    }
}

fn escape_sql_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('\'', "''")
}

pub fn render_sql(statements: &[FixStatement], dialect: FixDialect) -> Result<String, GovError> {
    let mut rendered = Vec::new();
    for statement in statements {
        validate_statement(statement, dialect)?;
        rendered.push(render_statement(statement, dialect));
    }
    let mut out = String::new();
    for sql in rendered {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&sql);
    }
    if !out.is_empty() {
        out.push('\n');
    }
    Ok(out)
}

pub fn fixes_for_metric(metric: &Metric, dialect: FixDialect) -> Result<FixReport, GovError> {
    let statement = FixStatement::comment(
        "metric_registry",
        &metric.id,
        format!(
            "指标 {} 定义：{}；算法：{}；来源：{}",
            metric.name,
            metric.definition.as_deref().unwrap_or("未定义"),
            metric.expression,
            metric.sources.join("、")
        ),
    );
    render_report(vec![statement], dialect, Vec::new())
}

pub fn fixes_for_issue(issue: &Issue, dialect: FixDialect) -> Result<FixReport, GovError> {
    let statement = FixStatement::sql(format!(
        "SELECT '{}' AS issue_id, '{}' AS kind, '{}' AS severity, '{}' AS source",
        escape_sql_string(&issue.id),
        escape_sql_string(&issue.kind),
        escape_sql_string(&issue.severity),
        escape_sql_string(issue.source.as_deref().unwrap_or(""))
    ));
    render_report(vec![statement], dialect, Vec::new())
}

pub fn fixes_for_registry(
    registry: &RegistryDocument,
    dialect: FixDialect,
    options: FixOptions,
) -> Result<FixReport, GovError> {
    let mut statements = Vec::new();
    if options.include_metric_suggestions {
        for metric in &registry.metrics {
            statements.push(FixStatement::sql(format!(
                "SELECT '{}' AS metric_id, '{}' AS name, '{}' AS expression",
                escape_sql_string(&metric.id),
                escape_sql_string(&metric.name),
                escape_sql_string(&metric.expression),
            )));
        }
    }
    for issue in &registry.issues {
        statements.push(FixStatement::sql(format!(
            "SELECT '{}' AS issue_id, '{}' AS kind, '{}' AS severity",
            escape_sql_string(&issue.id),
            escape_sql_string(&issue.kind),
            escape_sql_string(&issue.severity)
        )));
    }
    let skipped = registry
        .issues
        .iter()
        .filter(|issue| issue.source.is_none())
        .map(|issue| {
            format!(
                "issue {} missing source; evidence review required",
                issue.id
            )
        })
        .collect();
    render_report(statements, dialect, skipped)
}

pub fn fixes_for_issues_document(
    document: &IssueDocument,
    dialect: FixDialect,
) -> Result<FixReport, GovError> {
    let mut statements = Vec::new();
    let mut skipped = Vec::new();
    for issue in &document.issues {
        match issue.source.as_deref() {
            Some(source) if !source.is_empty() => {
                statements.push(FixStatement::sql(format!(
                    "SELECT '{}' AS issue_id, '{}' AS kind, '{}' AS severity, '{}' AS source",
                    escape_sql_string(&issue.id),
                    escape_sql_string(&issue.kind),
                    escape_sql_string(&issue.severity),
                    escape_sql_string(source)
                )));
            }
            _ => skipped.push(format!("issue {} missing source", issue.id)),
        }
    }
    render_report(statements, dialect, skipped)
}

pub fn fixes_for_coverage(
    coverage: &CoverageInfo,
    dialect: FixDialect,
) -> Result<FixReport, GovError> {
    let mut statements = Vec::new();
    let all: Vec<&CoverageEntry> = coverage
        .uncovered
        .iter()
        .chain(coverage.failures.iter())
        .collect();
    for entry in all {
        statements.push(FixStatement::sql(format!(
            "SELECT '{}' AS subject, '{}' AS reason",
            escape_sql_string(&entry.subject),
            escape_sql_string(&entry.reason)
        )));
    }
    render_report(statements, dialect, Vec::new())
}

pub fn render_fixes_markdown(report: &FixReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "方言：{}", report.dialect.as_str());
    let _ = writeln!(out, "建议语句数：{}", report.statements.len());
    for skipped in &report.skipped {
        let _ = writeln!(out, "未生成：{skipped}");
    }
    out
}

fn render_report(
    statements: Vec<FixStatement>,
    dialect: FixDialect,
    skipped: Vec<String>,
) -> Result<FixReport, GovError> {
    for statement in &statements {
        validate_statement(statement, dialect)?;
    }
    let sql = render_sql(&statements, dialect)?;
    Ok(FixReport {
        dialect,
        statements,
        sql,
        skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::RegistrySource;
    use gov_types::{AssetStatus, ColumnRef, Evidence, FieldMapping, SourceKind, SqlDocument};

    #[test]
    fn fix_dialect_follows_the_driver_catalog() {
        assert_eq!(
            FixDialect::for_driver(DriverKind::Sqlite),
            FixDialect::Sqlite
        );
        assert_eq!(FixDialect::for_driver(DriverKind::Mysql), FixDialect::Mysql);
        assert_eq!(FixDialect::for_driver(DriverKind::Doris), FixDialect::Mysql);
        assert_eq!(FixDialect::from_name("sqlite").unwrap(), FixDialect::Sqlite);
        assert_eq!(FixDialect::from_name(" Doris ").unwrap(), FixDialect::Mysql);
        assert!(FixDialect::from_name("oracle").is_err());
    }

    fn fix_document() -> RegistryDocument {
        RegistryDocument {
            schema_version: crate::registry::SCHEMA_VERSION.to_string(),
            concepts: Vec::new(),
            field_mappings: vec![FieldMapping {
                field: ColumnRef {
                    table: "orders".to_string(),
                    column: "amount".to_string(),
                },
                concept_id: None,
                status: AssetStatus::Pending,
                confidence: None,
                evidence: vec![Evidence {
                    kind: "comment".to_string(),
                    summary: "金额".to_string(),
                    source: None,
                    score: None,
                    data_verified: false,
                }],
            }],
            metrics: vec![Metric {
                id: "metric-sales".to_string(),
                name: "销售额".to_string(),
                definition: None,
                expression: "SUM(amount)".to_string(),
                sources: vec!["monthly_report".to_string()],
                status: AssetStatus::Confirmed,
                confidence: None,
            }],
            issues: vec![Issue {
                id: "i1".to_string(),
                kind: "metric_conflict".to_string(),
                severity: "high".to_string(),
                evidence: Vec::new(),
                status: AssetStatus::Conflict,
                source: Some("monthly_report".to_string()),
            }],
            sources: vec![RegistrySource::from_document(
                &SqlDocument {
                    source_kind: SourceKind::SqlFile,
                    source_name: "monthly_report".to_string(),
                    relative_path: None,
                    dialect: "sqlite".to_string(),
                    text: String::new(),
                },
                crate::registry::SOURCE_COVERED,
                None,
            )],
            coverage: CoverageInfo::default(),
        }
    }

    #[test]
    fn explicit_comment_fix_is_readonly_and_dialect_neutral() {
        let statement = FixStatement::comment("orders", "amount", "客户金额");
        let sqlite = render_sql(std::slice::from_ref(&statement), FixDialect::Sqlite).unwrap();
        let mysql = render_sql(&[statement], FixDialect::Mysql).unwrap();
        assert_eq!(sqlite, mysql);
        assert!(sqlite.contains("SELECT"));
        assert!(sqlite.contains("suggested_comment"));
        assert!(sqlite.contains("客户金额"));
        assert!(!sqlite.contains("ALTER"));
        assert!(!sqlite.contains("ADD COLUMN"));
    }

    #[test]
    fn dangerous_fixes_are_rejected() {
        for sql in [
            "DELETE FROM orders",
            "DROP TABLE orders",
            "UPDATE orders SET amount = 0",
            "SELECT * INTO backup FROM orders",
            "INSERT INTO orders VALUES (1)",
            "PRAGMA table_info(orders)",
        ] {
            assert!(render_sql(&[FixStatement::sql(sql)], FixDialect::Sqlite).is_err());
        }
    }

    #[test]
    fn quoted_dangerous_keywords_are_not_false_positives() {
        let sql = "SELECT 'DELETE' AS label, '客户' AS name FROM orders";
        let rendered = render_sql(&[FixStatement::sql(sql)], FixDialect::Sqlite).unwrap();
        assert!(rendered.contains("DELETE"));
        assert!(rendered.contains("客户"));
    }

    #[test]
    fn unsafe_identifiers_are_rejected() {
        let statement = FixStatement::comment("orders; DROP TABLE x", "amount", "x");
        assert!(render_sql(&[statement], FixDialect::Mysql).is_err());
    }

    #[test]
    fn sql_contains_no_comments() {
        let report = fixes_for_registry(
            &fix_document(),
            FixDialect::Mysql,
            FixOptions {
                include_metric_suggestions: true,
            },
        )
        .unwrap();
        assert!(!report.sql.contains("--"));
        assert!(!report.sql.contains("/*"));
        assert!(report.sql.contains("metric-sales"));
        assert!(report.sql.contains("issue_id"));
    }

    #[test]
    fn generated_files_are_deterministic() {
        let a = fixes_for_registry(&fix_document(), FixDialect::Sqlite, FixOptions::default())
            .unwrap()
            .sql;
        let b = fixes_for_registry(&fix_document(), FixDialect::Sqlite, FixOptions::default())
            .unwrap()
            .sql;
        assert_eq!(a, b);
    }

    #[test]
    fn fixes_from_empty_coverage_are_empty() {
        let report = fixes_for_coverage(&CoverageInfo::default(), FixDialect::Sqlite).unwrap();
        assert!(report.sql.is_empty());
    }
}
