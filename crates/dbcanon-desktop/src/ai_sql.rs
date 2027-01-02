#![cfg_attr(not(feature = "ai"), allow(dead_code))]

use dbcanon_sql::check_readonly_sql;
use dbcanon_sql::dialect::SqlDialect;
use dbcanon_types::DriverKind;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadonlyCheck {
    pub allowed: bool,
    pub reason: Option<String>,
}

pub fn dialect_for_driver(driver: &str) -> SqlDialect {
    let trimmed = driver.trim();
    if trimmed.is_empty() {
        return SqlDialect::Generic;
    }
    if let Ok(kind) = DriverKind::parse(trimmed) {
        return SqlDialect::for_driver(kind);
    }
    SqlDialect::from_name(trimmed).unwrap_or(SqlDialect::Generic)
}

pub fn verify_readonly_sql(sql: &str, dialect: SqlDialect) -> ReadonlyCheck {
    let trimmed = sql.trim();
    if trimmed.is_empty() {
        return ReadonlyCheck {
            allowed: false,
            reason: Some("SQL statement is empty".to_string()),
        };
    }
    match check_readonly_sql(trimmed, dialect) {
        Ok(_) => ReadonlyCheck {
            allowed: true,
            reason: None,
        },
        Err(reason) => ReadonlyCheck {
            allowed: false,
            reason: Some(reason.to_string()),
        },
    }
}

fn is_sql_fence_tag(tag: &str) -> bool {
    matches!(
        tag,
        "sql"
            | "mysql"
            | "postgres"
            | "postgresql"
            | "sqlite"
            | "doris"
            | "starrocks"
            | "clickhouse"
            | "mssql"
            | "tsql"
    )
}

fn remaining_outside_fence(text: &str, fence_start: usize, fence_end: usize) -> String {
    let mut rest = String::new();
    rest.push_str(text[..fence_start].trim());
    let tail = text[fence_end..].trim();
    if !tail.is_empty() {
        if !rest.is_empty() {
            rest.push('\n');
        }
        rest.push_str(tail);
    }
    rest
}

pub fn extract_fenced_sql(text: &str) -> Option<(String, String)> {
    let mut search_from = 0usize;
    let mut first_generic: Option<(usize, usize, String)> = None;
    while let Some(rel_start) = text[search_from..].find("```") {
        let fence_start = search_from + rel_start;
        let after_ticks = fence_start + 3;
        let line_end_rel = text[after_ticks..]
            .find('\n')
            .unwrap_or(text.len() - after_ticks);
        let raw_info = text[after_ticks..after_ticks + line_end_rel].trim();
        let tag = raw_info
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let content_start = (after_ticks + line_end_rel + 1).min(text.len());
        let Some(rel_close) = text[content_start..].find("```") else {
            break;
        };
        let content_end = content_start + rel_close;
        let fence_end = content_end + 3;
        let body = text[content_start..content_end].trim().to_string();
        if is_sql_fence_tag(&tag) && !body.is_empty() {
            return Some((body, remaining_outside_fence(text, fence_start, fence_end)));
        }
        if tag.is_empty() && first_generic.is_none() && !body.is_empty() {
            first_generic = Some((fence_start, fence_end, body));
        }
        search_from = fence_end;
    }
    first_generic.map(|(fence_start, fence_end, body)| {
        (body, remaining_outside_fence(text, fence_start, fence_end))
    })
}

#[cfg_attr(not(feature = "ai"), allow(dead_code))]
pub fn extract_verified_sql_draft(
    text: &str,
    dialect: SqlDialect,
) -> (Option<String>, bool, Option<String>) {
    let Some((sql, _)) = extract_fenced_sql(text) else {
        return (None, false, None);
    };
    let check = verify_readonly_sql(&sql, dialect);
    if check.allowed {
        (Some(sql), true, None)
    } else {
        (None, false, check.reason)
    }
}

#[cfg_attr(not(feature = "ai"), allow(dead_code))]
pub fn split_and_verify_sql_assist(
    text: &str,
    dialect: SqlDialect,
) -> (String, String, bool, Option<String>) {
    if let Some((sql, rest)) = extract_fenced_sql(text) {
        let check = verify_readonly_sql(&sql, dialect);
        return (sql, rest, check.allowed, check.reason);
    }
    let trimmed = text.trim();
    let first = trimmed
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(
        first.as_str(),
        "select" | "with" | "show" | "explain" | "describe" | "pragma"
    ) {
        let check = verify_readonly_sql(trimmed, dialect);
        (
            trimmed.to_string(),
            String::new(),
            check.allowed,
            check.reason,
        )
    } else {
        (String::new(), trimmed.to_string(), false, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialect_mapping_covers_all_supported_drivers() {
        assert_eq!(dialect_for_driver("postgres"), SqlDialect::PostgreSql);
        assert_eq!(dialect_for_driver("postgresql"), SqlDialect::PostgreSql);
        assert_eq!(dialect_for_driver("mysql"), SqlDialect::Mysql);
        assert_eq!(dialect_for_driver("sqlite"), SqlDialect::Sqlite);
        assert_eq!(dialect_for_driver("doris"), SqlDialect::Doris);
        assert_eq!(dialect_for_driver("starrocks"), SqlDialect::StarRocks);
        assert_eq!(dialect_for_driver("clickhouse"), SqlDialect::ClickHouse);
        assert_eq!(dialect_for_driver("mssql"), SqlDialect::Mssql);
        assert_eq!(dialect_for_driver("tsql"), SqlDialect::Mssql);
        assert_eq!(dialect_for_driver(""), SqlDialect::Generic);
    }

    #[test]
    fn verify_readonly_allows_leading_comments_and_select() {
        let sql = "-- leading note\nSELECT id, name FROM users LIMIT 10";
        for driver in [
            "postgres",
            "mysql",
            "sqlite",
            "doris",
            "starrocks",
            "clickhouse",
            "mssql",
        ] {
            let query = if driver == "mssql" {
                "-- leading note\nSELECT TOP 10 id, name FROM users"
            } else {
                sql
            };
            let check = verify_readonly_sql(query, dialect_for_driver(driver));
            assert!(
                check.allowed,
                "driver {driver} rejected: {:?}",
                check.reason
            );
            assert!(check.reason.is_none());
        }
    }

    #[test]
    fn verify_readonly_blocks_multistatement_and_write_cte() {
        let multi = verify_readonly_sql("SELECT 1; DROP TABLE t;", SqlDialect::PostgreSql);
        assert!(!multi.allowed);
        assert!(multi.reason.is_some());

        let write_cte = verify_readonly_sql(
            "WITH d AS (DELETE FROM t RETURNING *) SELECT * FROM d",
            SqlDialect::PostgreSql,
        );
        assert!(!write_cte.allowed);
        assert!(write_cte.reason.is_some());

        let outfile = verify_readonly_sql(
            "SELECT * INTO OUTFILE '/tmp/a.csv' FROM users",
            SqlDialect::Mysql,
        );
        assert!(!outfile.allowed);
        assert!(outfile.reason.is_some());

        let cmdshell =
            verify_readonly_sql("SELECT master.dbo.xp_cmdshell('whoami')", SqlDialect::Mssql);
        assert!(!cmdshell.allowed);
        assert!(cmdshell.reason.is_some());
    }

    #[test]
    fn extract_fenced_sql_supports_dialect_tags_and_skips_json() {
        let reply =
            "```json\n{\"a\":1}\n```\n```postgres\nSELECT id FROM orders LIMIT 5\n```\nSummary.";
        let (sql, rest) = extract_fenced_sql(reply).expect("should extract postgres fence");
        assert_eq!(sql, "SELECT id FROM orders LIMIT 5");
        assert!(rest.contains("Summary."));
    }

    #[test]
    fn extract_verified_sql_draft_blocks_unsafe_sql() {
        let unsafe_reply = "Run this:\n```sql\nSELECT 1; DROP TABLE t;\n```";
        let (draft, verified, warning) =
            extract_verified_sql_draft(unsafe_reply, SqlDialect::PostgreSql);
        assert!(draft.is_none());
        assert!(!verified);
        assert!(warning.is_some());

        let safe_reply = "Run this:\n```mysql\n-- comment\nSELECT 1 FROM orders LIMIT 5\n```";
        let (draft, verified, warning) = extract_verified_sql_draft(safe_reply, SqlDialect::Mysql);
        assert_eq!(
            draft.as_deref(),
            Some("-- comment\nSELECT 1 FROM orders LIMIT 5")
        );
        assert!(verified);
        assert!(warning.is_none());
    }

    #[test]
    fn split_and_verify_sql_assist_flags_unsafe_and_safe_queries() {
        let unsafe_reply = "```tsql\nDELETE FROM dbo.orders WHERE id = 1\n```\nDone.";
        let (sql, explanation, verified, warning) =
            split_and_verify_sql_assist(unsafe_reply, SqlDialect::Mssql);
        assert_eq!(sql, "DELETE FROM dbo.orders WHERE id = 1");
        assert_eq!(explanation, "Done.");
        assert!(!verified);
        assert!(warning.is_some());

        let safe_reply = "```clickhouse\nSELECT count() FROM events\n```\nCounts rows.";
        let (sql, explanation, verified, warning) =
            split_and_verify_sql_assist(safe_reply, SqlDialect::ClickHouse);
        assert_eq!(sql, "SELECT count() FROM events");
        assert_eq!(explanation, "Counts rows.");
        assert!(verified);
        assert!(warning.is_none());
    }
}
