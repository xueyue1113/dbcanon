use std::fs;
use std::path::Path;

use dbcanon_core::ask::{EvaluationCase, EvaluationResult};
use dbcanon_export::registry::RegistryDocument;
use dbcanon_types::{QueryLimits, QueryResult};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct CaseEntry {
    id: String,
    question: String,
    registry: Option<RegistryDocument>,
    dialect: Option<String>,
    expected_sql: Option<String>,
    expected_result: Option<QueryResult>,
    limits: Option<QueryLimits>,
}

impl CaseEntry {
    fn into_case(
        self,
        project_registry: &RegistryDocument,
        project_dialect: &str,
    ) -> EvaluationCase {
        EvaluationCase {
            id: self.id,
            question: self.question,
            registry: self.registry.unwrap_or_else(|| project_registry.clone()),
            dialect: self.dialect.unwrap_or_else(|| project_dialect.to_string()),
            expected_sql: self.expected_sql,
            expected_result: self.expected_result,
            limits: self.limits.unwrap_or_default(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CaseDocument {
    #[serde(default)]
    cases: Vec<CaseEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum CaseFile {
    List(Vec<CaseEntry>),
    Document(CaseDocument),
}

pub fn parse_cases_text(
    text: &str,
    project_registry: &RegistryDocument,
    project_dialect: &str,
) -> Result<Vec<EvaluationCase>, String> {
    let file = match serde_json::from_str::<CaseFile>(text) {
        Ok(file) => file,
        Err(json_error) => match serde_yaml::from_str::<CaseFile>(text) {
            Ok(file) => file,
            Err(yaml_error) => {
                return Err(format!(
                    "cases file is neither a valid JSON nor YAML evaluation case list: JSON error: {json_error}; YAML error: {yaml_error}"
                ));
            }
        },
    };
    let entries = match file {
        CaseFile::List(entries) => entries,
        CaseFile::Document(document) => document.cases,
    };
    Ok(entries
        .into_iter()
        .map(|entry| entry.into_case(project_registry, project_dialect))
        .collect())
}

pub fn load_cases_file(
    path: &Path,
    project_registry: &RegistryDocument,
    project_dialect: &str,
) -> Result<Vec<EvaluationCase>, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read cases file {}: {error}", path.display()))?;
    parse_cases_text(&text, project_registry, project_dialect)
}

pub fn invalid_reason(case: &EvaluationCase) -> Option<String> {
    if case.id.trim().is_empty() {
        return Some("missing case id".to_string());
    }
    if case.question.trim().is_empty() {
        return Some("missing question".to_string());
    }
    if case.dialect.trim().is_empty() {
        return Some("missing dialect".to_string());
    }
    if case.expected_sql.is_none() && case.expected_result.is_none() {
        return Some(
            "no expected SQL or expected result, so the answer cannot be verified".to_string(),
        );
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidCase {
    pub id: String,
    pub question: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default)]
pub struct EvalOutcome {
    pub total: usize,
    pub valid: usize,
    pub passed: usize,
    pub invalid: Vec<InvalidCase>,
    pub results: Vec<EvaluationResult>,
}

impl EvalOutcome {
    pub fn new(cases: &[EvaluationCase]) -> Self {
        let invalid: Vec<InvalidCase> = cases
            .iter()
            .filter_map(|case| {
                invalid_reason(case).map(|reason| InvalidCase {
                    id: case.id.clone(),
                    question: case.question.clone(),
                    reason,
                })
            })
            .collect();
        Self {
            total: cases.len(),
            valid: cases.len() - invalid.len(),
            passed: 0,
            invalid,
            results: Vec::new(),
        }
    }

    pub fn record(&mut self, result: EvaluationResult) {
        if result.passed {
            self.passed += 1;
        }
        self.results.push(result);
    }

    pub fn accuracy(&self) -> Option<f64> {
        if self.valid == 0 {
            None
        } else {
            Some(self.passed as f64 / self.valid as f64)
        }
    }
}

pub fn format_eval_report(outcome: &EvalOutcome) -> String {
    let mut out = String::new();
    out.push_str(&format!("cases: {}\n", outcome.total));
    out.push_str(&format!("valid cases: {}\n", outcome.valid));
    out.push_str(&format!("passed: {}\n", outcome.passed));
    out.push_str(&format!(
        "failed: {}\n",
        outcome.valid.saturating_sub(outcome.passed)
    ));
    out.push_str(&format!("invalid cases: {}\n", outcome.invalid.len()));
    match outcome.accuracy() {
        Some(accuracy) => out.push_str(&format!(
            "accuracy: {:.2}% ({}/{})\n",
            accuracy * 100.0,
            outcome.passed,
            outcome.valid
        )),
        None => out.push_str("accuracy: not available (0 valid cases)\n"),
    }
    for result in &outcome.results {
        out.push_str(&format!(
            "  {}: {} {}\n",
            result.id,
            if result.passed { "pass" } else { "fail" },
            result.question
        ));
        if !result.passed {
            for reason in &result.reasons {
                out.push_str(&format!("    reason: {reason}\n"));
            }
        }
    }
    for invalid in &outcome.invalid {
        out.push_str(&format!(
            "  {}: invalid {}: {}\n",
            invalid.id, invalid.question, invalid.reason
        ));
    }
    out
}

pub fn failed_result(case: &EvaluationCase, message: String) -> EvaluationResult {
    EvaluationResult {
        id: case.id.clone(),
        question: case.question.clone(),
        passed: false,
        reasons: vec![format!("execution failed: {message}")],
        actual_sql: None,
        actual_result: None,
        expected_sql: case.expected_sql.clone(),
        expected_result: case.expected_result.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::AssetStatus;

    fn project_registry() -> RegistryDocument {
        let mut registry = RegistryDocument::new();
        registry.concepts.push(dbcanon_types::Concept {
            id: "c1".to_string(),
            name: "成交金额".to_string(),
            kind: "measure".to_string(),
            entity: None,
            definition: None,
            aliases: Vec::new(),
            status: AssetStatus::Confirmed,
            confidence: None,
        });
        registry
    }

    fn case(
        id: &str,
        expected_sql: Option<&str>,
        expected_result: Option<QueryResult>,
    ) -> EvaluationCase {
        EvaluationCase {
            id: id.to_string(),
            question: format!("question {id}"),
            registry: project_registry(),
            dialect: "sqlite".to_string(),
            expected_sql: expected_sql.map(str::to_string),
            expected_result,
            limits: QueryLimits::default(),
        }
    }

    #[test]
    fn json_case_list_uses_the_project_registry_and_dialect() {
        let text = r#"[{"id":"c1","question":"销售额是多少","expected_sql":"SELECT SUM(amount) FROM orders"}]"#;
        let cases = parse_cases_text(text, &project_registry(), "sqlite").unwrap();
        assert_eq!(cases.len(), 1);
        assert_eq!(cases[0].id, "c1");
        assert_eq!(cases[0].dialect, "sqlite");
        assert_eq!(cases[0].registry, project_registry());
        assert_eq!(cases[0].limits, QueryLimits::default());
        assert_eq!(
            cases[0].expected_sql.as_deref(),
            Some("SELECT SUM(amount) FROM orders")
        );
    }

    #[test]
    fn yaml_case_list_keeps_explicit_dialect_result_and_limits() {
        let text = r#"
- id: c2
  question: 订单数
  dialect: doris
  expected_result:
    columns: [total]
    rows: [["3"]]
    truncated: false
  limits:
    max_rows: 10
    timeout_seconds: 3
    max_result_bytes: 1024
"#;
        let cases = parse_cases_text(text, &project_registry(), "sqlite").unwrap();
        assert_eq!(cases.len(), 1);
        assert_eq!(cases[0].dialect, "doris");
        assert_eq!(cases[0].limits.max_rows, 10);
        let expected = cases[0].expected_result.as_ref().unwrap();
        assert_eq!(expected.columns, vec!["total".to_string()]);
        assert_eq!(expected.rows, vec![vec!["3".to_string()]]);
    }

    #[test]
    fn wrapped_yaml_cases_are_supported() {
        let text = r#"
cases:
  - id: c3
    question: 客户数
    expected_sql: SELECT COUNT(*) FROM customers
"#;
        let cases = parse_cases_text(text, &project_registry(), "sqlite").unwrap();
        assert_eq!(cases.len(), 1);
        assert_eq!(cases[0].id, "c3");
    }

    #[test]
    fn a_case_can_embed_its_own_registry() {
        let embedded = RegistryDocument::new();
        let text = format!(
            r#"[{{"id":"c4","question":"q","dialect":"sqlite","expected_sql":"SELECT 1","registry":{}}}]"#,
            serde_json::to_string(&embedded).unwrap()
        );
        let cases = parse_cases_text(&text, &project_registry(), "doris").unwrap();
        assert_eq!(cases[0].registry, embedded);
        assert_eq!(cases[0].dialect, "sqlite");
    }

    #[test]
    fn malformed_cases_file_is_an_explicit_parse_error() {
        let error =
            parse_cases_text("not: a case file", &project_registry(), "sqlite").unwrap_err();
        assert!(error.contains("JSON error"), "{error}");
        assert!(error.contains("YAML error"), "{error}");
    }

    #[test]
    fn missing_cases_file_path_is_reported() {
        let root = std::env::temp_dir().join(format!(
            "dbcanon-cli-cases-missing-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let error =
            load_cases_file(&root.join("absent.yaml"), &project_registry(), "sqlite").unwrap_err();
        assert!(error.contains("cannot read cases file"), "{error}");
        assert!(error.contains("absent.yaml"), "{error}");
    }

    #[test]
    fn cases_without_an_expectation_are_invalid() {
        let cases = vec![case("c1", None, None), case("c2", Some("SELECT 1"), None)];
        let outcome = EvalOutcome::new(&cases);
        assert_eq!(outcome.total, 2);
        assert_eq!(outcome.valid, 1);
        assert_eq!(outcome.invalid.len(), 1);
        assert_eq!(outcome.invalid[0].id, "c1");
        assert!(outcome.invalid[0].reason.contains("cannot be verified"));
    }

    #[test]
    fn no_valid_case_never_reports_one_hundred_percent() {
        let cases = vec![case("c1", None, None)];
        let outcome = EvalOutcome::new(&cases);
        assert_eq!(outcome.accuracy(), None);
        let report = format_eval_report(&outcome);
        assert!(report.contains("cases: 1"), "{report}");
        assert!(report.contains("valid cases: 0"), "{report}");
        assert!(report.contains("invalid cases: 1"), "{report}");
        assert!(report.contains("accuracy: not available"), "{report}");
        assert!(!report.contains("100"), "{report}");
    }

    #[test]
    fn accuracy_uses_passed_over_valid_and_shows_failure_reasons() {
        let cases = vec![
            case("c1", Some("SELECT 1"), None),
            case("c2", Some("SELECT 2"), None),
        ];
        let mut outcome = EvalOutcome::new(&cases);
        outcome.record(EvaluationResult {
            id: "c1".to_string(),
            question: "question c1".to_string(),
            passed: true,
            reasons: vec!["execution result matched the baseline".to_string()],
            actual_sql: Some("SELECT 1".to_string()),
            actual_result: Some(QueryResult::default()),
            expected_sql: Some("SELECT 1".to_string()),
            expected_result: None,
        });
        outcome.record(EvaluationResult {
            id: "c2".to_string(),
            question: "question c2".to_string(),
            passed: false,
            reasons: vec!["SQL mismatch: expected SELECT 2, got SELECT 3".to_string()],
            actual_sql: Some("SELECT 3".to_string()),
            actual_result: Some(QueryResult::default()),
            expected_sql: Some("SELECT 2".to_string()),
            expected_result: None,
        });
        assert_eq!(outcome.accuracy(), Some(0.5));
        let report = format_eval_report(&outcome);
        assert!(report.contains("passed: 1"), "{report}");
        assert!(report.contains("failed: 1"), "{report}");
        assert!(report.contains("accuracy: 50.00% (1/2)"), "{report}");
        assert!(report.contains("SQL mismatch"), "{report}");
    }
}
