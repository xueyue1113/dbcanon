use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const DEFAULT_EVAL_SCHEMA_VERSION: &str = "1.0";

fn default_schema_version() -> String {
    DEFAULT_EVAL_SCHEMA_VERSION.to_string()
}

#[derive(Debug, Error)]
pub enum EvalError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("yaml error: {0}")]
    Yaml(#[from] serde_yaml::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid eval suite: {0}")]
    InvalidSuite(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvalCase {
    pub id: String,
    pub question: String,
    #[serde(default)]
    pub expected_tables: Vec<String>,
    #[serde(default)]
    pub expected_columns: Vec<String>,
    #[serde(default)]
    pub expected_metric: Option<String>,
    #[serde(default)]
    pub expected_sql: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvalSuite {
    #[serde(default = "default_schema_version")]
    pub schema_version: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub cases: Vec<EvalCase>,
}

pub fn validate_eval_suite(suite: &EvalSuite) -> Result<(), EvalError> {
    if suite.name.trim().is_empty() {
        return Err(EvalError::InvalidSuite(
            "suite name must not be empty".to_string(),
        ));
    }
    let mut seen_ids = BTreeSet::new();
    for case in &suite.cases {
        let id = case.id.trim();
        if id.is_empty() {
            return Err(EvalError::InvalidSuite(
                "case id must not be empty".to_string(),
            ));
        }
        if !seen_ids.insert(id.to_string()) {
            return Err(EvalError::InvalidSuite(format!("duplicate case id: {id}")));
        }
        if case.question.trim().is_empty() {
            return Err(EvalError::InvalidSuite(format!(
                "case '{id}' question must not be empty"
            )));
        }
    }
    Ok(())
}

pub fn load_eval_suite(path: impl AsRef<Path>) -> Result<EvalSuite, EvalError> {
    let raw = fs::read_to_string(path)?;
    let suite: EvalSuite = serde_yaml::from_str(&raw)?;
    validate_eval_suite(&suite)?;
    Ok(suite)
}

pub fn save_eval_suite(path: impl AsRef<Path>, suite: &EvalSuite) -> Result<(), EvalError> {
    validate_eval_suite(suite)?;
    let path_ref = path.as_ref();
    if let Some(parent) = path_ref.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let yaml = serde_yaml::to_string(suite)?;
    fs::write(path_ref, yaml)?;
    Ok(())
}

pub fn builtin_sample_eval_suite() -> EvalSuite {
    EvalSuite {
        schema_version: default_schema_version(),
        name: "builtin-sample-governance-eval".to_string(),
        description: "Baseline golden benchmark for dbcanon metadata grounding and SQL safety"
            .to_string(),
        cases: vec![
            EvalCase {
                id: "eval-001".to_string(),
                question: "Show daily paid order GMV for the last 7 days".to_string(),
                expected_tables: vec!["dwd_orders".to_string()],
                expected_columns: vec![
                    "order_date".to_string(),
                    "pay_status".to_string(),
                    "order_amount_cents".to_string(),
                ],
                expected_metric: Some("daily_gmv".to_string()),
                expected_sql: Some(
                    "SELECT order_date, SUM(order_amount_cents) AS gmv_cents FROM dwd_orders WHERE pay_status = 'paid' GROUP BY order_date"
                        .to_string(),
                ),
                tags: vec!["orders".to_string(), "metric".to_string()],
            },
            EvalCase {
                id: "eval-002".to_string(),
                question: "Count active merchants by region".to_string(),
                expected_tables: vec!["dim_merchant".to_string()],
                expected_columns: vec![
                    "merchant_id".to_string(),
                    "region_code".to_string(),
                    "status".to_string(),
                ],
                expected_metric: Some("active_merchant_count".to_string()),
                expected_sql: Some(
                    "SELECT region_code, COUNT(DISTINCT merchant_id) AS active_merchants FROM dim_merchant WHERE status = 'active' GROUP BY region_code"
                        .to_string(),
                ),
                tags: vec!["merchant".to_string(), "dimension".to_string()],
            },
            EvalCase {
                id: "eval-003".to_string(),
                question: "List users joined with their latest completed payment".to_string(),
                expected_tables: vec!["dim_user".to_string(), "dwd_payments".to_string()],
                expected_columns: vec![
                    "user_id".to_string(),
                    "payment_id".to_string(),
                    "paid_at".to_string(),
                ],
                expected_metric: None,
                expected_sql: Some(
                    "SELECT u.user_id, MAX(p.paid_at) AS latest_paid_at FROM dim_user u LEFT JOIN dwd_payments p ON u.user_id = p.user_id GROUP BY u.user_id"
                        .to_string(),
                ),
                tags: vec!["join".to_string(), "payments".to_string()],
            },
        ],
    }
}
