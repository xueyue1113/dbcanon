use gov_types::{AssetStatus, Evidence, Issue};

pub const SOURCE_APPLICATION: &str = "application";
pub const KIND_PARSE_FAILURE: &str = "sql_parse_failure";
pub const KIND_METRIC_CONFLICT: &str = "metric_conflict";
pub const SEVERITY_HIGH: &str = "high";
pub const SEVERITY_MEDIUM: &str = "medium";

pub fn parse_failure_issue(
    sequence: usize,
    source_name: &str,
    relative_path: Option<&str>,
    reason: &str,
) -> Issue {
    Issue {
        id: format!("issue_sql_parse_failure_{sequence}"),
        kind: KIND_PARSE_FAILURE.to_string(),
        severity: SEVERITY_HIGH.to_string(),
        evidence: vec![Evidence {
            kind: "parse_error".to_string(),
            summary: format!(
                "source {} ({}): {reason}",
                source_name,
                relative_path.unwrap_or("no relative path")
            ),
            source: Some(source_name.to_string()),
            score: None,
            data_verified: false,
        }],
        status: AssetStatus::Pending,
        source: Some(SOURCE_APPLICATION.to_string()),
    }
}

pub fn metric_conflict_issue(
    sequence: usize,
    _metric_name: &str,
    evidence: Vec<Evidence>,
    source_name: Option<String>,
) -> Issue {
    Issue {
        id: format!("issue_metric_conflict_{sequence}"),
        kind: KIND_METRIC_CONFLICT.to_string(),
        severity: SEVERITY_MEDIUM.to_string(),
        evidence,
        status: AssetStatus::Conflict,
        source: source_name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_failure_issue_carries_source_and_reason() {
        let issue = parse_failure_issue(
            3,
            "broken_report",
            Some("queries/broken_report.sql"),
            "unexpected token",
        );
        assert_eq!(issue.id, "issue_sql_parse_failure_3");
        assert_eq!(issue.kind, KIND_PARSE_FAILURE);
        assert_eq!(issue.severity, SEVERITY_HIGH);
        assert_eq!(issue.evidence[0].source.as_deref(), Some("broken_report"));
        assert!(issue.evidence[0]
            .summary
            .contains("queries/broken_report.sql"));
    }

    #[test]
    fn metric_conflict_issue_carries_evidence() {
        let evidence = vec![Evidence {
            kind: "expression".to_string(),
            summary: "SUM(amount)".to_string(),
            source: Some("monthly_report".to_string()),
            score: None,
            data_verified: false,
        }];
        let issue =
            metric_conflict_issue(1, "sales_amount", evidence, Some("monthly_report".into()));
        assert_eq!(issue.id, "issue_metric_conflict_1");
        assert_eq!(issue.kind, KIND_METRIC_CONFLICT);
        assert_eq!(issue.status, AssetStatus::Conflict);
        assert_eq!(issue.evidence.len(), 1);
    }
}
