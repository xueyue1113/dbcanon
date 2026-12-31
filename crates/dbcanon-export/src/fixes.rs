use std::fmt::Write as FmtWrite;

use dbcanon_types::{DbCanonError, DriverKind, Issue, Metric};

use crate::registry::{CoverageEntry, CoverageInfo, IssueDocument, RegistryDocument};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixDialect {
    Sqlite,
    Mysql,
    Postgres,
}

impl FixDialect {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Mysql => "mysql",
            Self::Postgres => "postgres",
        }
    }

    pub fn for_driver(kind: DriverKind) -> Self {
        match kind {
            DriverKind::Sqlite => Self::Sqlite,
            DriverKind::Mysql
            | DriverKind::Doris
            | DriverKind::StarRocks
            | DriverKind::ClickHouse => Self::Mysql,
            DriverKind::Postgres | DriverKind::Mssql => Self::Postgres,
        }
    }

    pub fn from_name(name: &str) -> Result<Self, DbCanonError> {
        match name.trim().to_ascii_lowercase().as_str() {
            "sqlite" | "sqlite3" => Ok(Self::Sqlite),
            "mysql" | "mariadb" | "doris" | "starrocks" | "clickhouse" | "ch" => Ok(Self::Mysql),
            "postgres" | "postgresql" | "pg" | "mssql" | "sqlserver" | "tsql" | "azuresql" => {
                Ok(Self::Postgres)
            }
            other => Err(DbCanonError::Unsupported(format!(
                "unsupported fix dialect: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixSuggestion {
    pub subject: String,
    pub kind: String,
    pub text: String,
}

impl FixSuggestion {
    fn new(subject: impl Into<String>, kind: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            subject: subject.into(),
            kind: kind.into(),
            text: text.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixReport {
    pub dialect: FixDialect,
    pub suggestions: Vec<FixSuggestion>,
    pub skipped: Vec<String>,
}

impl FixReport {
    pub fn is_empty(&self) -> bool {
        self.suggestions.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FixOptions {
    pub include_metric_suggestions: bool,
}

fn render_report(
    suggestions: Vec<FixSuggestion>,
    dialect: FixDialect,
    skipped: Vec<String>,
) -> FixReport {
    FixReport {
        dialect,
        suggestions,
        skipped,
    }
}

fn metric_suggestion(metric: &Metric) -> FixSuggestion {
    let sources = if metric.sources.is_empty() {
        "未知".to_string()
    } else {
        metric.sources.join("、")
    };
    FixSuggestion::new(
        metric.id.clone(),
        "metric",
        format!(
            "为指标「{}」(id={}) 补充口径说明：定义={}；算法={}；来源={}。本条仅为文本建议。",
            metric.name,
            metric.id,
            metric.definition.as_deref().unwrap_or("未定义"),
            metric.expression,
            sources
        ),
    )
}

fn issue_suggestion(issue: &Issue) -> FixSuggestion {
    FixSuggestion::new(
        issue.id.clone(),
        "issue",
        format!(
            "复核问题「{}」（类型 {}，严重度 {}，来源 {}）：请人工确认口径或补齐依据；本条仅为文本建议。",
            issue.id,
            issue.kind,
            issue.severity,
            issue.source.as_deref().unwrap_or("未标注")
        ),
    )
}

fn coverage_suggestion(entry: &CoverageEntry) -> FixSuggestion {
    FixSuggestion::new(
        entry.subject.clone(),
        "coverage",
        format!(
            "补齐对象「{}」的元数据或解析：{}。本条仅为文本建议。",
            entry.subject, entry.reason
        ),
    )
}

pub fn fixes_for_metric(metric: &Metric, dialect: FixDialect) -> FixReport {
    render_report(vec![metric_suggestion(metric)], dialect, Vec::new())
}

pub fn fixes_for_issue(issue: &Issue, dialect: FixDialect) -> FixReport {
    render_report(vec![issue_suggestion(issue)], dialect, Vec::new())
}

pub fn fixes_for_issues_document(document: &IssueDocument, dialect: FixDialect) -> FixReport {
    let mut suggestions = Vec::new();
    let mut skipped = Vec::new();
    for issue in &document.issues {
        match issue.source.as_deref() {
            Some(source) if !source.is_empty() => suggestions.push(issue_suggestion(issue)),
            _ => skipped.push(format!("问题 {} 缺少来源，需人工复核", issue.id)),
        }
    }
    render_report(suggestions, dialect, skipped)
}

pub fn fixes_for_coverage(coverage: &CoverageInfo, dialect: FixDialect) -> FixReport {
    let mut suggestions = Vec::new();
    for entry in coverage.uncovered.iter().chain(coverage.failures.iter()) {
        suggestions.push(coverage_suggestion(entry));
    }
    render_report(suggestions, dialect, Vec::new())
}

pub fn fixes_for_registry(
    registry: &RegistryDocument,
    dialect: FixDialect,
    options: FixOptions,
) -> FixReport {
    let mut suggestions = Vec::new();
    if options.include_metric_suggestions {
        for metric in &registry.metrics {
            suggestions.push(metric_suggestion(metric));
        }
    }
    let mut skipped = Vec::new();
    for issue in &registry.issues {
        suggestions.push(issue_suggestion(issue));
        if issue.source.is_none() {
            skipped.push(format!("问题 {} 缺少来源，需人工复核", issue.id));
        }
    }
    for failure in &registry.coverage.failures {
        suggestions.push(coverage_suggestion(failure));
    }
    render_report(suggestions, dialect, skipped)
}

pub fn render_fixes_markdown(report: &FixReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# 治理修复建议\n");
    let _ = writeln!(out, "数据库方言：{}\n", report.dialect.as_str());
    let _ = writeln!(
        out,
        "以下全部为纯文本治理建议，供人工确认后自行决定是否在目标库处理；本工具只读，不生成任何可执行的写库 SQL。\n"
    );
    if report.suggestions.is_empty() {
        let _ = writeln!(out, "（无修复建议）");
    } else {
        for (index, suggestion) in report.suggestions.iter().enumerate() {
            let _ = writeln!(
                out,
                "{}. [{}] {}：{}",
                index + 1,
                suggestion.kind,
                suggestion.subject,
                suggestion.text
            );
        }
    }
    if !report.skipped.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "## 未生成建议");
        for skipped in &report.skipped {
            let _ = writeln!(out, "- {skipped}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{RegistrySource, SCHEMA_VERSION, SOURCE_COVERED};
    use dbcanon_types::{
        AssetStatus, ColumnRef, Evidence, FieldMapping, Metric, SourceKind, SqlDocument,
    };

    fn fix_document() -> RegistryDocument {
        RegistryDocument {
            schema_version: SCHEMA_VERSION.to_string(),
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
                draft: None,
                updated_at: None,
                updated_by: None,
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
                SOURCE_COVERED,
                None,
            )],
            coverage: CoverageInfo::default(),
        }
    }

    fn assert_no_write_sql(text: &str) {
        let upper = text.to_ascii_uppercase();
        for keyword in [
            "ALTER ",
            "COMMENT ON",
            "CREATE ",
            "DROP ",
            "INSERT ",
            "UPDATE ",
            "DELETE ",
            "TRUNCATE ",
            "GRANT ",
            "REVOKE ",
            "PRAGMA ",
        ] {
            assert!(
                !upper.contains(keyword),
                "suggestion output must not contain write SQL keyword {keyword:?}: {text}"
            );
        }
    }

    #[test]
    fn fix_dialect_follows_the_driver_catalog() {
        assert_eq!(
            FixDialect::for_driver(DriverKind::Sqlite),
            FixDialect::Sqlite
        );
        assert_eq!(FixDialect::for_driver(DriverKind::Mysql), FixDialect::Mysql);
        assert_eq!(
            FixDialect::for_driver(DriverKind::Postgres),
            FixDialect::Postgres
        );
        assert_eq!(FixDialect::for_driver(DriverKind::Doris), FixDialect::Mysql);
        assert_eq!(FixDialect::from_name("sqlite").unwrap(), FixDialect::Sqlite);
        assert_eq!(
            FixDialect::from_name("PostgreSQL").unwrap(),
            FixDialect::Postgres
        );
        assert_eq!(FixDialect::from_name("pg").unwrap(), FixDialect::Postgres);
        assert_eq!(FixDialect::from_name(" Doris ").unwrap(), FixDialect::Mysql);
        assert!(FixDialect::from_name("oracle").is_err());
    }

    #[test]
    fn registry_fixes_are_plain_text_without_executable_sql() {
        let report = fixes_for_registry(
            &fix_document(),
            FixDialect::Mysql,
            FixOptions {
                include_metric_suggestions: true,
            },
        );
        assert!(!report.is_empty());
        assert!(report
            .suggestions
            .iter()
            .any(|s| s.subject == "metric-sales"));
        assert!(report.suggestions.iter().any(|s| s.subject == "i1"));
        let markdown = render_fixes_markdown(&report);
        assert!(markdown.contains("metric-sales"));
        assert!(markdown.contains("纯文本"));
        assert_no_write_sql(&markdown);
    }

    #[test]
    fn coverage_fixes_are_plain_text_and_empty_when_no_coverage_gap() {
        let empty = fixes_for_coverage(&CoverageInfo::default(), FixDialect::Sqlite);
        assert!(empty.is_empty());
        assert!(empty.suggestions.is_empty());
        let coverage = CoverageInfo {
            covered_tables: Vec::new(),
            uncovered: vec![CoverageEntry::new("refunds", "无元数据", None)],
            failures: Vec::new(),
        };
        let report = fixes_for_coverage(&coverage, FixDialect::Sqlite);
        assert!(report.suggestions.iter().any(|s| s.subject == "refunds"));
        assert_no_write_sql(&render_fixes_markdown(&report));
    }

    #[test]
    fn generated_fixes_are_deterministic_and_readonly() {
        let a = fixes_for_registry(&fix_document(), FixDialect::Sqlite, FixOptions::default());
        let b = fixes_for_registry(&fix_document(), FixDialect::Sqlite, FixOptions::default());
        assert_eq!(a, b);
        let markdown = render_fixes_markdown(&a);
        assert_no_write_sql(&markdown);
    }
}
