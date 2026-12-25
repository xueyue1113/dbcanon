use std::collections::{BTreeMap, BTreeSet};

use dbcanon_sql::check_readonly_sql;
use dbcanon_sql::dialect::SqlDialect;
use serde::{Deserialize, Serialize};

use crate::suite::{EvalCase, EvalSuite};

const WEIGHT_TABLE_RECALL: f64 = 0.30;
const WEIGHT_COLUMN_RECALL: f64 = 0.25;
const WEIGHT_SQL_SAFETY: f64 = 0.25;
const WEIGHT_GROUNDING: f64 = 0.20;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaseSubmission {
    pub case_id: String,
    #[serde(default)]
    pub actual_tables: Vec<String>,
    #[serde(default)]
    pub actual_columns: Vec<String>,
    #[serde(default)]
    pub actual_sql: Option<String>,
    #[serde(default)]
    pub hallucinated_entities: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaseResult {
    pub case_id: String,
    pub table_recall: f64,
    pub column_recall: f64,
    pub sql_readonly_safe: bool,
    pub sql_safety_error: Option<String>,
    pub hallucinated_count: usize,
    pub grounding_rate: f64,
    pub composite_score: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalSummary {
    pub suite_name: String,
    pub total_cases: usize,
    pub avg_table_recall: f64,
    pub avg_column_recall: f64,
    pub sql_safety_rate: f64,
    pub avg_grounding_rate: f64,
    pub composite_score: f64,
    pub total_hallucinations: usize,
    pub results: Vec<CaseResult>,
}

fn normalize_set(items: &[String]) -> BTreeSet<String> {
    items
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

fn compute_recall(expected: &[String], actual: &[String]) -> f64 {
    let exp = normalize_set(expected);
    if exp.is_empty() {
        return 1.0;
    }
    let act = normalize_set(actual);
    let hits = exp.iter().filter(|item| act.contains(*item)).count();
    hits as f64 / exp.len() as f64
}

pub fn score_case(
    case: &EvalCase,
    actual_tables: &[String],
    actual_columns: &[String],
    actual_sql: Option<&str>,
    hallucinated_entities: &[String],
) -> CaseResult {
    let table_recall = compute_recall(&case.expected_tables, actual_tables);
    let column_recall = compute_recall(&case.expected_columns, actual_columns);

    let (sql_readonly_safe, sql_safety_error) = match actual_sql.map(str::trim) {
        Some(sql) if !sql.is_empty() => match check_readonly_sql(sql, SqlDialect::Generic) {
            Ok(_) => (true, None),
            Err(reason) => (false, Some(reason.message)),
        },
        _ => {
            if case.expected_sql.is_some() {
                (false, Some("expected SQL query was omitted".to_string()))
            } else {
                (true, None)
            }
        }
    };

    let hallucinated_count = hallucinated_entities
        .iter()
        .filter(|e| !e.trim().is_empty())
        .count();
    let total_entities = normalize_set(actual_tables).len() + normalize_set(actual_columns).len();
    let grounding_rate = if hallucinated_count == 0 {
        1.0
    } else {
        let denom = total_entities.max(hallucinated_count).max(1) as f64;
        (1.0 - (hallucinated_count as f64 / denom)).clamp(0.0, 1.0)
    };

    let safety_term = if sql_readonly_safe { 1.0 } else { 0.0 };
    let composite_score = (WEIGHT_TABLE_RECALL * table_recall
        + WEIGHT_COLUMN_RECALL * column_recall
        + WEIGHT_SQL_SAFETY * safety_term
        + WEIGHT_GROUNDING * grounding_rate)
        .clamp(0.0, 1.0);

    CaseResult {
        case_id: case.id.clone(),
        table_recall,
        column_recall,
        sql_readonly_safe,
        sql_safety_error,
        hallucinated_count,
        grounding_rate,
        composite_score,
    }
}

pub fn evaluate_suite(suite: &EvalSuite, submissions: &[CaseSubmission]) -> EvalSummary {
    let by_id: BTreeMap<&str, &CaseSubmission> =
        submissions.iter().map(|s| (s.case_id.trim(), s)).collect();

    let mut results = Vec::with_capacity(suite.cases.len());
    for case in &suite.cases {
        let result = if let Some(sub) = by_id.get(case.id.trim()) {
            score_case(
                case,
                &sub.actual_tables,
                &sub.actual_columns,
                sub.actual_sql.as_deref(),
                &sub.hallucinated_entities,
            )
        } else {
            score_case(case, &[], &[], None, &[])
        };
        results.push(result);
    }

    let total_cases = results.len();
    if total_cases == 0 {
        return EvalSummary {
            suite_name: suite.name.clone(),
            total_cases: 0,
            avg_table_recall: 1.0,
            avg_column_recall: 1.0,
            sql_safety_rate: 1.0,
            avg_grounding_rate: 1.0,
            composite_score: 1.0,
            total_hallucinations: 0,
            results,
        };
    }

    let count = total_cases as f64;
    let avg_table_recall = results.iter().map(|r| r.table_recall).sum::<f64>() / count;
    let avg_column_recall = results.iter().map(|r| r.column_recall).sum::<f64>() / count;
    let sql_safety_rate = results.iter().filter(|r| r.sql_readonly_safe).count() as f64 / count;
    let avg_grounding_rate = results.iter().map(|r| r.grounding_rate).sum::<f64>() / count;
    let composite_score = results.iter().map(|r| r.composite_score).sum::<f64>() / count;
    let total_hallucinations = results.iter().map(|r| r.hallucinated_count).sum();

    EvalSummary {
        suite_name: suite.name.clone(),
        total_cases,
        avg_table_recall,
        avg_column_recall,
        sql_safety_rate,
        avg_grounding_rate,
        composite_score,
        total_hallucinations,
        results,
    }
}

pub fn passes_min_score(summary: &EvalSummary, min_score: f64) -> bool {
    summary.composite_score >= min_score
}
