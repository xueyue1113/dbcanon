use std::collections::{HashMap, HashSet};

use dbcanon_export::registry::RegistryDocument;
use dbcanon_types::{AssetStatus, DbCanonError, Evidence, Issue};

pub const SOURCE_APPLICATION: &str = "application";
pub const SOURCE_MANUAL: &str = "manual";
pub const KIND_PARSE_FAILURE: &str = "sql_parse_failure";
pub const KIND_METRIC_CONFLICT: &str = "metric_conflict";
pub const KIND_METRIC_NAME: &str = "metric_name";
pub const KIND_ISSUE_RESOLUTION: &str = "issue_resolution";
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
    metric_name: &str,
    evidence: Vec<Evidence>,
    source_name: Option<String>,
) -> Issue {
    let mut evidence = evidence;
    evidence.push(Evidence {
        kind: KIND_METRIC_NAME.to_string(),
        summary: metric_name.to_string(),
        source: None,
        score: None,
        data_verified: false,
    });
    Issue {
        id: format!("issue_metric_conflict_{sequence}"),
        kind: KIND_METRIC_CONFLICT.to_string(),
        severity: SEVERITY_MEDIUM.to_string(),
        evidence,
        status: AssetStatus::Conflict,
        source: source_name,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueChoice {
    KeepFirst,
    KeepSecond,
    KeepBoth,
}

impl IssueChoice {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "keep_first" | "first" => Some(Self::KeepFirst),
            "keep_second" | "second" => Some(Self::KeepSecond),
            "keep_both" | "both" => Some(Self::KeepBoth),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::KeepFirst => "keep_first",
            Self::KeepSecond => "keep_second",
            Self::KeepBoth => "keep_both",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::KeepFirst => "以第一个口径为准",
            Self::KeepSecond => "以第二个口径为准",
            Self::KeepBoth => "两者都保留并注明差异",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolutionOutcome {
    pub issue_id: String,
    pub choice: String,
    pub note: Option<String>,
    pub metric_id: Option<String>,
}

pub fn is_resolved(issue: &Issue) -> bool {
    issue
        .evidence
        .iter()
        .any(|entry| entry.kind == KIND_ISSUE_RESOLUTION)
}

pub fn resolution_note(issue: &Issue) -> Option<String> {
    issue
        .evidence
        .iter()
        .find(|entry| entry.kind == KIND_ISSUE_RESOLUTION)
        .map(|entry| entry.summary.clone())
}

fn candidates(issue: &Issue) -> Vec<&Evidence> {
    issue
        .evidence
        .iter()
        .filter(|entry| {
            entry.kind != KIND_ISSUE_RESOLUTION
                && entry.kind != KIND_METRIC_NAME
                && entry.kind != dbcanon_types::semantic::EVIDENCE_KIND_SEMANTIC_SIGNATURE
        })
        .collect()
}

fn evidence_expression(summary: &str) -> Option<String> {
    let (head, rest) = summary.split_once(" @ ")?;
    if head.trim().is_empty() || rest.trim().is_empty() {
        return None;
    }
    Some(head.trim().to_string())
}

#[allow(dead_code)]
fn evidence_source(summary: &str) -> Option<String> {
    let (_, rest) = summary.split_once(" @ ")?;
    let rest = rest.trim();
    let without_suffix = rest.strip_suffix(')')?;
    let (_, source) = without_suffix.rsplit_once('(')?;
    let source = source.trim();
    if source.is_empty() {
        None
    } else {
        Some(source.to_string())
    }
}

fn resolution_summary(choice: IssueChoice, note: Option<&str>) -> String {
    match note {
        Some(note) => format!("{}：{}", choice.label(), note),
        None => choice.label().to_string(),
    }
}

pub fn issue_metric_name(issue: &Issue) -> Option<String> {
    metric_name(issue)
}

fn issue_signature(issue: &Issue) -> Vec<(String, String)> {
    issue
        .evidence
        .iter()
        .filter(|entry| {
            entry.kind != KIND_ISSUE_RESOLUTION
                && entry.kind != KIND_METRIC_NAME
                && entry.kind != dbcanon_types::semantic::EVIDENCE_KIND_SEMANTIC_SIGNATURE
        })
        .map(|entry| (entry.kind.clone(), entry.summary.clone()))
        .collect()
}

pub fn preserve_semantic_issues(issues: &mut Vec<Issue>, previous: &[Issue]) -> Vec<String> {
    let mut notes = Vec::new();
    let mut seen_ids: HashSet<String> = issues.iter().map(|issue| issue.id.clone()).collect();
    for prev in previous {
        if prev.kind != dbcanon_types::semantic::ISSUE_KIND_SEMANTIC_MISMATCH {
            continue;
        }
        if !seen_ids.insert(prev.id.clone()) {
            continue;
        }
        issues.push(prev.clone());
        notes.push(format!("preserved_issue:{}", prev.id));
    }
    notes
}

pub fn preserve_resolved_issues(issues: &mut [Issue], previous: &[Issue]) -> Vec<String> {
    let mut notes = Vec::new();
    let mut by_metric: HashMap<String, usize> = HashMap::new();
    let mut by_id_kind: HashMap<(String, String), usize> = HashMap::with_capacity(issues.len());
    let mut by_kind_sig: HashMap<(String, Vec<(String, String)>), usize> = HashMap::new();

    for (index, curr) in issues.iter().enumerate() {
        if curr.kind == KIND_METRIC_CONFLICT {
            if let Some(name) = issue_metric_name(curr) {
                by_metric.entry(name.to_ascii_lowercase()).or_insert(index);
            }
        }
        by_id_kind
            .entry((curr.id.clone(), curr.kind.clone()))
            .or_insert(index);
        let sig = issue_signature(curr);
        if !sig.is_empty() {
            by_kind_sig.entry((curr.kind.clone(), sig)).or_insert(index);
        }
    }

    for prev in previous {
        if !is_resolved(prev) {
            continue;
        }
        let prev_metric = if prev.kind == KIND_METRIC_CONFLICT {
            issue_metric_name(prev).map(|name| name.to_ascii_lowercase())
        } else {
            None
        };
        let prev_sig = issue_signature(prev);
        let matched_index = prev_metric
            .as_deref()
            .and_then(|metric| by_metric.get(metric).copied())
            .or_else(|| {
                by_id_kind
                    .get(&(prev.id.clone(), prev.kind.clone()))
                    .copied()
            })
            .or_else(|| {
                if prev_sig.is_empty() {
                    None
                } else {
                    by_kind_sig.get(&(prev.kind.clone(), prev_sig)).copied()
                }
            });
        if let Some(index) = matched_index {
            let curr = &mut issues[index];
            curr.status = AssetStatus::Confirmed;
            curr.evidence
                .retain(|entry| entry.kind != KIND_ISSUE_RESOLUTION);
            for entry in &prev.evidence {
                if entry.kind == KIND_ISSUE_RESOLUTION {
                    curr.evidence.push(entry.clone());
                }
            }
            notes.push(format!("preserved_issue:{}", curr.id));
        }
    }
    notes
}

fn metric_name(issue: &Issue) -> Option<String> {
    issue
        .evidence
        .iter()
        .find(|entry| entry.kind == KIND_METRIC_NAME)
        .map(|entry| entry.summary.trim().to_string())
        .filter(|name| !name.is_empty())
}

pub fn resolve_issue(
    registry: &mut RegistryDocument,
    issue_id: &str,
    choice: IssueChoice,
    note: Option<&str>,
) -> Result<ResolutionOutcome, DbCanonError> {
    let note = note.map(str::trim).filter(|value| !value.is_empty());
    if choice == IssueChoice::KeepBoth && note.is_none() {
        return Err(DbCanonError::InvalidInput(
            "keep both needs a note describing the difference".to_string(),
        ));
    }
    let issue_id = issue_id.trim();
    let index = registry
        .issues
        .iter()
        .position(|issue| issue.id == issue_id)
        .ok_or_else(|| DbCanonError::InvalidInput(format!("issue not found: {issue_id}")))?;
    let picks: Vec<(String, Option<String>)> = candidates(&registry.issues[index])
        .iter()
        .map(|entry| (entry.summary.clone(), entry.source.clone()))
        .collect();
    if picks.is_empty() {
        return Err(DbCanonError::InvalidInput(format!(
            "issue has no evidence to resolve: {issue_id}"
        )));
    }
    if registry.issues[index].kind == KIND_METRIC_CONFLICT
        && choice != IssueChoice::KeepBoth
        && picks.len() < 2
    {
        return Err(DbCanonError::InvalidInput(format!(
            "metric conflict needs two candidates: {issue_id}"
        )));
    }
    let selected = match choice {
        IssueChoice::KeepFirst => picks.first().cloned(),
        IssueChoice::KeepSecond => picks.get(1).cloned(),
        IssueChoice::KeepBoth => None,
    };
    let name = metric_name(&registry.issues[index]);
    let summary = resolution_summary(choice, note);
    let issue = &mut registry.issues[index];
    issue
        .evidence
        .retain(|entry| entry.kind != KIND_ISSUE_RESOLUTION);
    issue.evidence.push(Evidence {
        kind: KIND_ISSUE_RESOLUTION.to_string(),
        summary: summary.clone(),
        source: Some(SOURCE_MANUAL.to_string()),
        score: None,
        data_verified: false,
    });
    issue.status = AssetStatus::Confirmed;
    let metric_id = match (name, selected) {
        (Some(name), Some((evidence_summary, source))) => {
            let expression = evidence_expression(&evidence_summary);
            registry
                .metrics
                .iter_mut()
                .find(|metric| metric.name.eq_ignore_ascii_case(&name))
                .map(|metric| {
                    if let Some(expression) = expression {
                        metric.expression = expression;
                    }
                    metric.status = AssetStatus::Confirmed;
                    metric.definition = Some(match (source.as_deref(), note) {
                        (Some(source), Some(note)) => format!("以来源 {} 为准：{}", source, note),
                        (Some(source), None) => format!("以来源 {} 为准", source),
                        (None, Some(note)) => note.to_string(),
                        (None, None) => summary.clone(),
                    });
                    metric.id.clone()
                })
        }
        _ => None,
    };
    Ok(ResolutionOutcome {
        issue_id: issue_id.to_string(),
        choice: choice.as_str().to_string(),
        note: note.map(str::to_string),
        metric_id,
    })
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

    fn registry_with_conflict() -> RegistryDocument {
        let evidence = vec![
            Evidence {
                kind: "expression".to_string(),
                summary: "SUM(amount) @ orders (monthly_report)".to_string(),
                source: Some("monthly_report".to_string()),
                score: None,
                data_verified: false,
            },
            Evidence {
                kind: "expression".to_string(),
                summary: "SUM(total) @ orders (yearly_report)".to_string(),
                source: Some("yearly_report".to_string()),
                score: None,
                data_verified: false,
            },
        ];
        let mut registry = RegistryDocument::new();
        registry.issues.push(metric_conflict_issue(
            1,
            "sales_amount",
            evidence,
            Some("monthly_report".into()),
        ));
        registry.metrics.push(dbcanon_types::Metric {
            id: "metric_sales_amount".to_string(),
            name: "sales_amount".to_string(),
            definition: None,
            expression: "SUM(amount)".to_string(),
            sources: vec!["monthly_report".to_string(), "yearly_report".to_string()],
            status: AssetStatus::Conflict,
            confidence: None,
        });
        registry
    }

    #[test]
    fn metric_conflict_issue_carries_evidence_and_metric_name() {
        let issue = registry_with_conflict().issues[0].clone();
        assert_eq!(issue.id, "issue_metric_conflict_1");
        assert_eq!(issue.kind, KIND_METRIC_CONFLICT);
        assert_eq!(issue.status, AssetStatus::Conflict);
        assert_eq!(issue.evidence.len(), 3);
        let name = issue.evidence.last().unwrap();
        assert_eq!(name.kind, KIND_METRIC_NAME);
        assert_eq!(name.summary, "sales_amount");
        assert!(!is_resolved(&issue));
    }

    #[test]
    fn resolving_a_conflict_writes_status_note_and_metric_expression() {
        let mut registry = registry_with_conflict();
        let outcome = resolve_issue(
            &mut registry,
            "issue_metric_conflict_1",
            IssueChoice::KeepSecond,
            Some("以年度口径为准"),
        )
        .unwrap();
        assert_eq!(outcome.choice, "keep_second");
        assert_eq!(outcome.metric_id.as_deref(), Some("metric_sales_amount"));
        let issue = &registry.issues[0];
        assert!(is_resolved(issue));
        assert_eq!(issue.status, AssetStatus::Confirmed);
        assert!(resolution_note(issue).unwrap().contains("以年度口径为准"));
        let metric = &registry.metrics[0];
        assert_eq!(metric.status, AssetStatus::Confirmed);
        assert_eq!(metric.expression, "SUM(total)");
        assert_eq!(
            metric.definition.as_deref(),
            Some("以来源 yearly_report 为准：以年度口径为准")
        );
    }

    #[test]
    fn keeping_both_requires_a_note_and_leaves_metric_expression() {
        let mut registry = registry_with_conflict();
        assert!(resolve_issue(
            &mut registry,
            "issue_metric_conflict_1",
            IssueChoice::KeepBoth,
            None,
        )
        .is_err());
        let outcome = resolve_issue(
            &mut registry,
            "issue_metric_conflict_1",
            IssueChoice::KeepBoth,
            Some("报告口径不同，各保留"),
        )
        .unwrap();
        assert_eq!(outcome.metric_id, None);
        assert_eq!(registry.metrics[0].expression, "SUM(amount)");
        let note = resolution_note(&registry.issues[0]).unwrap();
        assert!(note.starts_with("两者都保留并注明差异"));
        assert!(note.contains("报告口径不同，各保留"));
    }

    #[test]
    fn resolving_twice_replaces_the_previous_resolution() {
        let mut registry = registry_with_conflict();
        resolve_issue(
            &mut registry,
            "issue_metric_conflict_1",
            IssueChoice::KeepFirst,
            None,
        )
        .unwrap();
        resolve_issue(
            &mut registry,
            "issue_metric_conflict_1",
            IssueChoice::KeepBoth,
            Some("两者都保留"),
        )
        .unwrap();
        let resolutions: Vec<&Evidence> = registry.issues[0]
            .evidence
            .iter()
            .filter(|entry| entry.kind == KIND_ISSUE_RESOLUTION)
            .collect();
        assert_eq!(resolutions.len(), 1);
        assert!(resolutions[0].summary.contains("两者都保留"));
    }

    #[test]
    fn resolving_an_unknown_issue_fails() {
        let mut registry = registry_with_conflict();
        assert!(
            resolve_issue(&mut registry, "issue_missing", IssueChoice::KeepFirst, None,).is_err()
        );
    }

    #[test]
    fn preserve_resolved_issues_matches_by_metric_name_even_when_id_shifts() {
        let mut prev = registry_with_conflict();
        resolve_issue(
            &mut prev,
            "issue_metric_conflict_1",
            IssueChoice::KeepSecond,
            Some("Use yearly report"),
        )
        .unwrap();
        let mut current = vec![metric_conflict_issue(
            2,
            "sales_amount",
            vec![Evidence {
                kind: "expression".to_string(),
                summary: "SUM(amount) @ orders (monthly_report)".to_string(),
                source: Some("monthly_report".to_string()),
                score: None,
                data_verified: false,
            }],
            Some("monthly_report".into()),
        )];
        let notes = preserve_resolved_issues(&mut current, &prev.issues);
        assert_eq!(
            notes,
            vec!["preserved_issue:issue_metric_conflict_2".to_string()]
        );
        assert_eq!(current[0].status, AssetStatus::Confirmed);
        assert!(is_resolved(&current[0]));
        assert!(resolution_note(&current[0])
            .unwrap()
            .contains("Use yearly report"));
    }

    #[test]
    fn preserve_semantic_issues_keeps_previous_semantic_findings() {
        let semantic = Issue {
            id: "issue_semantic_mismatch_orders_status".to_string(),
            kind: dbcanon_types::semantic::ISSUE_KIND_SEMANTIC_MISMATCH.to_string(),
            severity: "medium".to_string(),
            evidence: Vec::new(),
            status: AssetStatus::Confirmed,
            source: Some("semantic_check".to_string()),
        };
        let mut issues = Vec::new();
        let notes = preserve_semantic_issues(&mut issues, std::slice::from_ref(&semantic));
        assert_eq!(
            notes,
            vec!["preserved_issue:issue_semantic_mismatch_orders_status".to_string()]
        );
        assert_eq!(issues, vec![semantic.clone()]);
        let notes = preserve_semantic_issues(&mut issues, &[semantic]);
        assert!(notes.is_empty());
        assert_eq!(issues.len(), 1);
    }
}
