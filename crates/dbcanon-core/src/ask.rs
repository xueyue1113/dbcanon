use std::sync::Arc;

use dbcanon_ai::{
    ChatMessage, ChatRequest, Model, ModelConfig, ModelError, ModelNotConfigured,
    OpenAICompatibleModel,
};
use dbcanon_driver::Driver;
use dbcanon_export::registry::RegistryDocument;
use dbcanon_sql::dialect::SqlDialect;
use dbcanon_sql::safety::check_readonly_sql;
use dbcanon_types::{AssetStatus, DbCanonError, QueryLimits, QueryResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::project::ProjectMeta;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConceptUsage {
    pub id: String,
    pub name: String,
    pub evidence: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetricUsage {
    pub id: String,
    pub name: String,
    pub expression: String,
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskResult {
    pub question: String,
    pub sql: String,
    pub result: QueryResult,
    pub concepts: Vec<ConceptUsage>,
    pub metrics: Vec<MetricUsage>,
    pub sources: Vec<String>,
    pub dialect: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskError {
    pub stage: String,
    pub message: String,
}

impl AskError {
    pub fn new(stage: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            stage: stage.into(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for AskError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.stage, self.message)
    }
}

impl std::error::Error for AskError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptContext {
    pub question: String,
    pub dialect: String,
    pub concepts: Vec<ConceptUsage>,
    pub metrics: Vec<MetricUsage>,
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvaluationCase {
    pub id: String,
    pub question: String,
    pub registry: RegistryDocument,
    pub dialect: String,
    pub expected_sql: Option<String>,
    pub expected_result: Option<QueryResult>,
    pub limits: QueryLimits,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvaluationResult {
    pub id: String,
    pub question: String,
    pub passed: bool,
    pub reasons: Vec<String>,
    pub actual_sql: Option<String>,
    pub actual_result: Option<QueryResult>,
    pub expected_sql: Option<String>,
    pub expected_result: Option<QueryResult>,
}

#[derive(Debug, Clone)]
pub struct AskService<M: Model> {
    model: M,
}

impl AskService<OpenAICompatibleModel> {
    pub fn from_env() -> Result<Self, ModelNotConfigured> {
        let model = OpenAICompatibleModel::from_env()?;
        Ok(Self::new(model))
    }

    pub fn from_config(config: ModelConfig) -> Self {
        Self::new(OpenAICompatibleModel::new(config))
    }
}

impl<M: Model> AskService<M> {
    pub fn new(model: M) -> Self {
        Self { model }
    }

    pub async fn ask(
        &self,
        registry: &RegistryDocument,
        question: &str,
        meta: &ProjectMeta,
        driver: &Arc<dyn Driver>,
        limits: QueryLimits,
    ) -> Result<AskResult, DbCanonError> {
        let dialect = meta.dialect();
        let context = build_prompt_context(registry, question, dialect.as_str());
        let prompt = build_prompt(&context);
        let request = ChatRequest::new(vec![
            ChatMessage::system("You translate questions into one read-only SQL query using only the supplied confirmed registry facts. Return JSON with a single field sql."),
            ChatMessage::user(prompt),
        ]);
        let response = self
            .model
            .complete(&request)
            .await
            .map_err(model_error_to_dbcanon)?;
        let sql = extract_sql(&response.content)?;
        let safe = check_readonly_sql(&sql, dialect).map_err(|error| {
            DbCanonError::InvalidInput(format!("unsafe model SQL rejected: {}", error.message))
        })?;
        let result = driver
            .execute_readonly(&safe.sql, limits)
            .await
            .map_err(|error| DbCanonError::Database(error.to_string()))?;
        Ok(AskResult {
            question: question.to_string(),
            sql: safe.sql,
            result,
            concepts: context.concepts,
            metrics: context.metrics,
            sources: context.sources,
            dialect: dialect.as_str().to_string(),
        })
    }

    pub async fn execute_case(
        &self,
        case: &EvaluationCase,
        driver: &Arc<dyn Driver>,
    ) -> Result<EvaluationResult, DbCanonError> {
        let dialect = SqlDialect::from_name(&case.dialect)
            .map_err(|message| DbCanonError::InvalidInput(message.clone()))?;
        let context = build_prompt_context(&case.registry, &case.question, dialect.as_str());
        let request = ChatRequest::new(vec![
            ChatMessage::system("You translate questions into one read-only SQL query using only the supplied confirmed registry facts. Return JSON with a single field sql."),
            ChatMessage::user(build_prompt(&context)),
        ]);
        let response = self
            .model
            .complete(&request)
            .await
            .map_err(model_error_to_dbcanon)?;
        let sql = extract_sql(&response.content)?;
        let safe = check_readonly_sql(&sql, dialect).map_err(|error| {
            DbCanonError::InvalidInput(format!("unsafe model SQL rejected: {}", error.message))
        })?;
        let result = driver
            .execute_readonly(&safe.sql, case.limits)
            .await
            .map_err(|error| DbCanonError::Database(error.to_string()))?;
        Ok(score_case(case, Some(safe.sql), Some(result)))
    }
}

pub fn build_prompt_context(
    registry: &RegistryDocument,
    question: &str,
    dialect: &str,
) -> PromptContext {
    let concept_ids: Vec<String> = registry
        .concepts
        .iter()
        .filter(|concept| concept.status == AssetStatus::Confirmed)
        .map(|concept| concept.id.clone())
        .collect();
    let concepts = registry
        .concepts
        .iter()
        .filter(|concept| concept.status == AssetStatus::Confirmed)
        .map(|concept| ConceptUsage {
            id: concept.id.clone(),
            name: concept.name.clone(),
            evidence: Vec::new(),
        })
        .collect::<Vec<_>>();
    let metrics = registry
        .metrics
        .iter()
        .filter(|metric| metric.status == AssetStatus::Confirmed)
        .map(|metric| MetricUsage {
            id: metric.id.clone(),
            name: metric.name.clone(),
            expression: metric.expression.clone(),
            sources: metric.sources.clone(),
        })
        .collect::<Vec<_>>();
    let mut sources = Vec::new();
    for mapping in &registry.field_mappings {
        if mapping.status != AssetStatus::Confirmed {
            continue;
        }
        let Some(concept_id) = mapping.concept_id.as_deref() else {
            continue;
        };
        if !concept_ids.iter().any(|id| id == concept_id) {
            continue;
        }
        let concept_name = registry
            .concepts
            .iter()
            .find(|concept| concept.id == concept_id)
            .map(|concept| concept.name.as_str())
            .unwrap_or(concept_id);
        for evidence in &mapping.evidence {
            let detail = format!(
                "{}.{} => {} [{}] ({})",
                mapping.field.table,
                mapping.field.column,
                concept_name,
                evidence.kind,
                evidence.summary
            );
            if !sources.contains(&detail) {
                sources.push(detail);
            }
        }
    }
    for metric in &metrics {
        for source in &metric.sources {
            let detail = format!("{} => {} ({})", metric.name, source, metric.expression);
            if !sources.contains(&detail) {
                sources.push(detail);
            }
        }
    }
    for registry_source in &registry.sources {
        let detail = format!(
            "source:{} [{}] ({:?})",
            registry_source.name, registry_source.status, registry_source.kind
        );
        if !sources.contains(&detail) {
            sources.push(detail);
        }
    }
    PromptContext {
        question: question.to_string(),
        dialect: dialect.to_string(),
        concepts,
        metrics,
        sources,
    }
}

pub fn build_prompt(context: &PromptContext) -> String {
    let mut lines = vec![
        "dialect:".to_string(),
        context.dialect.clone(),
        "question:".to_string(),
        context.question.clone(),
        "confirmed concepts:".to_string(),
    ];
    if context.concepts.is_empty() {
        lines.push("(none)".to_string());
    } else {
        for concept in &context.concepts {
            lines.push(format!("- {} ({})", concept.name, concept.id));
        }
    }
    lines.push("confirmed metrics:".to_string());
    if context.metrics.is_empty() {
        lines.push("(none)".to_string());
    } else {
        for metric in &context.metrics {
            lines.push(format!("- {} ({})", metric.name, metric.expression));
        }
    }
    lines.push("evidence and sources:".to_string());
    if context.sources.is_empty() {
        lines.push("(none)".to_string());
    } else {
        for source in &context.sources {
            lines.push(format!("- {source}"));
        }
    }
    lines.push("rules:".to_string());
    lines.push("emit one read-only SELECT or WITH query only".to_string());
    lines.push("use only confirmed concepts metrics fields and sources above".to_string());
    lines.push("return JSON with a single field named sql".to_string());
    lines.join("\n")
}

pub fn extract_sql(text: &str) -> Result<String, DbCanonError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "model response did not contain SQL".to_string(),
        ));
    }
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) {
        if let Some(sql) = find_sql_field(&value) {
            return normalize_sql(sql);
        }
        return Err(DbCanonError::InvalidInput(
            "model JSON response has no sql field".to_string(),
        ));
    }
    let mut candidates = find_fenced_sql(trimmed);
    candidates.push(trimmed);
    for candidate in candidates {
        let body = candidate.trim();
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(body) {
            if let Some(sql) = find_sql_field(&value) {
                return normalize_sql(sql);
            }
            continue;
        }
        let lower = body.to_ascii_lowercase();
        if lower.starts_with("select")
            || lower.starts_with("with")
            || lower.starts_with("insert")
            || lower.starts_with("update")
            || lower.starts_with("delete")
            || lower.starts_with("drop")
            || lower.starts_with("create")
            || lower.starts_with("alter")
            || lower.starts_with("truncate")
            || lower.starts_with("pragma")
            || lower.starts_with("attach")
            || lower.starts_with("call")
            || lower.starts_with("explain")
        {
            return normalize_sql(body);
        }
    }
    Err(DbCanonError::InvalidInput(
        "model response did not contain executable SQL text".to_string(),
    ))
}

pub fn score_case(
    case: &EvaluationCase,
    actual_sql: Option<String>,
    actual_result: Option<QueryResult>,
) -> EvaluationResult {
    let mut reasons = Vec::new();
    let sql_matches = match (&case.expected_sql, &actual_sql) {
        (Some(expected), Some(actual)) => {
            let matches = normalize_for_comparison(expected) == normalize_for_comparison(actual);
            if !matches {
                reasons.push(format!("SQL mismatch: expected {expected}, got {actual}"));
            }
            matches
        }
        (None, _) => true,
        (Some(_), None) => {
            reasons.push("expected SQL but model produced no SQL".to_string());
            false
        }
    };
    let result_matches = match (&case.expected_result, &actual_result) {
        (Some(expected), Some(actual)) => {
            let matches = expected == actual;
            if !matches {
                reasons.push(format!(
                    "execution result mismatch: expected {expected:?}, got {actual:?}"
                ));
            }
            matches
        }
        (None, Some(_)) => true,
        (Some(_), None) => {
            reasons.push("expected result but query did not execute".to_string());
            false
        }
        (None, None) => {
            reasons.push("no execution result available for scoring".to_string());
            false
        }
    };
    let passed = sql_matches && result_matches && reasons.is_empty();
    if passed {
        reasons.push("execution result matched the baseline".to_string());
    }
    EvaluationResult {
        id: case.id.clone(),
        question: case.question.clone(),
        passed,
        reasons,
        actual_sql,
        actual_result,
        expected_sql: case.expected_sql.clone(),
        expected_result: case.expected_result.clone(),
    }
}

fn find_sql_field(value: &Value) -> Option<&str> {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(sql)) = map.get("sql") {
                return Some(sql.as_str());
            }
            for nested in map.values() {
                if let Some(sql) = find_sql_field(nested) {
                    return Some(sql);
                }
            }
            None
        }
        Value::Array(values) => values.iter().find_map(find_sql_field),
        _ => None,
    }
}

fn find_fenced_sql(text: &str) -> Vec<&str> {
    let mut blocks = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("```") {
        let after_fence = &rest[start + 3..];
        let Some(newline) = after_fence.find('\n') else {
            break;
        };
        let body = &after_fence[newline + 1..];
        let Some(end) = body.find("```") else {
            break;
        };
        blocks.push(body[..end].trim());
        rest = &body[end + 3..];
    }
    blocks
}

fn normalize_sql(sql: &str) -> Result<String, DbCanonError> {
    let trimmed = sql.trim().trim_end_matches(';').trim();
    if trimmed.is_empty() {
        Err(DbCanonError::InvalidInput(
            "model response did not contain SQL".to_string(),
        ))
    } else {
        Ok(trimmed.to_string())
    }
}

fn normalize_for_comparison(sql: &str) -> String {
    sql.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_end_matches(';')
        .to_ascii_lowercase()
}

fn model_error_to_dbcanon(error: ModelError) -> DbCanonError {
    if let ModelError::NotConfigured(not_configured) = error {
        return DbCanonError::Unsupported(not_configured.to_string());
    }
    DbCanonError::Unsupported(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use async_trait::async_trait;
    use dbcanon_export::registry::{CoverageInfo, RegistrySource, SCHEMA_VERSION, SOURCE_COVERED};
    use dbcanon_types::ConnectionStatus;
    use dbcanon_types::{ColumnRef, DriverInfo, DriverKind, Evidence};

    #[derive(Debug, Clone)]
    struct MockModel {
        responses: Arc<Mutex<Vec<String>>>,
    }

    impl MockModel {
        fn once(content: &str) -> Self {
            Self {
                responses: Arc::new(Mutex::new(vec![content.to_string()])),
            }
        }
    }

    #[async_trait]
    impl Model for MockModel {
        async fn complete(
            &self,
            request: &ChatRequest,
        ) -> Result<dbcanon_ai::ChatResponse, ModelError> {
            assert_eq!(request.messages.len(), 2);
            let content = self.responses.lock().unwrap().remove(0);
            Ok(dbcanon_ai::ChatResponse { content })
        }
    }

    #[derive(Debug)]
    struct MockDriver {
        calls: Arc<Mutex<Vec<String>>>,
    }

    impl MockDriver {
        fn new() -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
            }
        }
    }

    #[async_trait]
    impl Driver for MockDriver {
        fn kind(&self) -> DriverKind {
            DriverKind::Sqlite
        }

        fn try_from_config(_config: &dbcanon_types::ConnectionTarget) -> Result<Self, DbCanonError>
        where
            Self: Sized,
        {
            Ok(Self::new())
        }

        fn info(&self) -> DriverInfo {
            DriverInfo {
                kind: DriverKind::Sqlite,
                name: "mock".to_string(),
                description: "mock".to_string(),
                default_port: None,
            }
        }

        async fn test(&self) -> Result<ConnectionStatus, DbCanonError> {
            Ok(ConnectionStatus {
                ok: true,
                message: "ok".to_string(),
            })
        }

        async fn catalog(&self) -> Result<dbcanon_types::Catalog, DbCanonError> {
            Ok(dbcanon_types::Catalog::default())
        }

        async fn routines(&self) -> Result<Vec<dbcanon_types::Routine>, DbCanonError> {
            Ok(Vec::new())
        }

        async fn profile(
            &self,
            _request: dbcanon_types::ProfileRequest,
        ) -> Result<dbcanon_types::TableProfile, DbCanonError> {
            Ok(dbcanon_types::TableProfile::default())
        }

        async fn execute_readonly(
            &self,
            sql: &str,
            _limits: QueryLimits,
        ) -> Result<QueryResult, DbCanonError> {
            self.calls.lock().unwrap().push(sql.to_string());
            Ok(QueryResult {
                columns: vec!["total".to_string()],
                rows: vec![vec!["42".to_string()]],
                truncated: false,
            })
        }
    }

    fn registry() -> RegistryDocument {
        RegistryDocument {
            schema_version: SCHEMA_VERSION.to_string(),
            concepts: vec![dbcanon_types::Concept {
                id: "concept-amount".to_string(),
                name: "成交金额".to_string(),
                kind: "measure".to_string(),
                entity: None,
                definition: None,
                aliases: Vec::new(),
                status: AssetStatus::Confirmed,
                confidence: None,
            }],
            field_mappings: vec![dbcanon_types::FieldMapping {
                field: ColumnRef {
                    table: "orders".to_string(),
                    column: "amount".to_string(),
                },
                concept_id: Some("concept-amount".to_string()),
                status: AssetStatus::Confirmed,
                confidence: None,
                draft: None,
                evidence: vec![Evidence {
                    kind: "comment".to_string(),
                    summary: "客户支付的金额".to_string(),
                    source: Some("orders.amount".to_string()),
                    score: None,
                    data_verified: false,
                }],
                updated_at: None,
                updated_by: None,
            }],
            metrics: vec![dbcanon_types::Metric {
                id: "metric-sales".to_string(),
                name: "销售额".to_string(),
                definition: None,
                expression: "SUM(amount)".to_string(),
                sources: vec!["monthly_report.sql".to_string()],
                status: AssetStatus::Confirmed,
                confidence: None,
            }],
            issues: Vec::new(),
            sources: vec![RegistrySource {
                name: "monthly_report.sql".to_string(),
                kind: dbcanon_types::SourceKind::SqlFile,
                relative_path: None,
                dialect: Some("sqlite".to_string()),
                status: SOURCE_COVERED.to_string(),
                note: None,
            }],
            coverage: CoverageInfo::default(),
        }
    }

    fn meta() -> ProjectMeta {
        ProjectMeta::new(dbcanon_types::DriverKind::Sqlite)
    }

    #[test]
    fn missing_model_configuration_is_explicit_without_request() {
        let previous_base = std::env::var(BASE_URL_ENV_NAME).ok();
        let previous_key = std::env::var(API_KEY_ENV_NAME).ok();
        let previous_model = std::env::var(MODEL_NAME_ENV_NAME).ok();
        let previous_legacy_base = std::env::var(LEGACY_BASE_URL_ENV_NAME).ok();
        let previous_legacy_key = std::env::var(LEGACY_API_KEY_ENV_NAME).ok();
        let previous_legacy_model = std::env::var(LEGACY_MODEL_NAME_ENV_NAME).ok();
        std::env::remove_var(BASE_URL_ENV_NAME);
        std::env::remove_var(API_KEY_ENV_NAME);
        std::env::remove_var(MODEL_NAME_ENV_NAME);
        std::env::remove_var(LEGACY_BASE_URL_ENV_NAME);
        std::env::remove_var(LEGACY_API_KEY_ENV_NAME);
        std::env::remove_var(LEGACY_MODEL_NAME_ENV_NAME);
        let error = AskService::from_env().err().unwrap();
        assert!(error.to_string().contains(API_KEY_ENV_NAME));
        if let Some(value) = previous_base {
            std::env::set_var(BASE_URL_ENV_NAME, value);
        }
        if let Some(value) = previous_key {
            std::env::set_var(API_KEY_ENV_NAME, value);
        }
        if let Some(value) = previous_model {
            std::env::set_var(MODEL_NAME_ENV_NAME, value);
        }
        if let Some(value) = previous_legacy_base {
            std::env::set_var(LEGACY_BASE_URL_ENV_NAME, value);
        }
        if let Some(value) = previous_legacy_key {
            std::env::set_var(LEGACY_API_KEY_ENV_NAME, value);
        }
        if let Some(value) = previous_legacy_model {
            std::env::set_var(LEGACY_MODEL_NAME_ENV_NAME, value);
        }
    }

    #[test]
    fn prompt_contains_confirmed_evidence_and_no_secrets() {
        let mut document = registry();
        document.concepts[0].name = "秘密客户".to_string();
        document.field_mappings[0].evidence[0].summary = "证据摘要-客户-123".to_string();
        let context = build_prompt_context(&document, "销售额是多少", "sqlite");
        let prompt = build_prompt(&context);
        assert!(prompt.contains("秘密客户"));
        assert!(prompt.contains("SUM(amount)"));
        assert!(prompt.contains("证据摘要-客户-123"));
        assert!(!prompt.contains("DBCANON_MODEL_API_KEY"));
        assert!(!prompt.contains("Bearer"));
        assert!(!prompt.contains("secret"));
    }

    #[test]
    fn extraction_supports_plain_fenced_and_json_sql() {
        assert_eq!(extract_sql("SELECT 1").unwrap(), "SELECT 1");
        assert_eq!(extract_sql("```sql\nSELECT 2;\n```").unwrap(), "SELECT 2");
        assert_eq!(extract_sql("{\"sql\":\"SELECT 3\"}").unwrap(), "SELECT 3");
        assert_eq!(
            extract_sql("```json\n{\"sql\":\"SELECT 4\"}\n```").unwrap(),
            "SELECT 4"
        );
    }

    #[test]
    fn extraction_rejects_empty_and_non_sql_responses() {
        assert!(extract_sql("").is_err());
        assert!(extract_sql("I do not know").is_err());
        assert!(extract_sql("{}").is_err());
    }

    #[tokio::test]
    async fn dangerous_model_sql_is_rejected_before_driver_execution() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let driver: Arc<dyn Driver> = Arc::new(MockDriver {
            calls: calls.clone(),
        });
        let service = AskService::new(MockModel::once("DELETE FROM orders"));
        let error = service
            .ask(
                &registry(),
                "清空订单",
                &meta(),
                &driver,
                QueryLimits::default(),
            )
            .await
            .unwrap_err();
        assert!(error.to_string().contains("unsafe model SQL rejected"));
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn read_only_question_returns_sql_result_and_sources() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let driver: Arc<dyn Driver> = Arc::new(MockDriver {
            calls: calls.clone(),
        });
        let service = AskService::new(MockModel::once(
            "```sql\nSELECT SUM(amount) FROM orders;\n```",
        ));
        let answer = service
            .ask(
                &registry(),
                "销售额是多少",
                &meta(),
                &driver,
                QueryLimits::default(),
            )
            .await
            .unwrap();
        assert_eq!(answer.sql, "SELECT SUM(amount) FROM orders");
        assert_eq!(answer.result.rows[0][0], "42");
        assert!(answer
            .concepts
            .iter()
            .any(|item| item.id == "concept-amount"));
        assert!(answer
            .sources
            .iter()
            .any(|item| item.contains("monthly_report.sql")));
        assert_eq!(calls.lock().unwrap().len(), 1);
    }

    #[test]
    fn scoring_uses_execution_result_not_model_self_report() {
        let case = EvaluationCase {
            id: "case-1".to_string(),
            question: "销售额".to_string(),
            registry: registry(),
            dialect: "sqlite".to_string(),
            expected_sql: Some("SELECT SUM(amount) FROM orders".to_string()),
            expected_result: Some(QueryResult {
                columns: vec!["total".to_string()],
                rows: vec![vec!["42".to_string()]],
                truncated: false,
            }),
            limits: QueryLimits::default(),
        };
        let passed = score_case(
            &case,
            Some("select  sum(amount) from orders;".to_string()),
            Some(QueryResult {
                columns: vec!["total".to_string()],
                rows: vec![vec!["42".to_string()]],
                truncated: false,
            }),
        );
        assert!(passed.passed);
        let failed = score_case(
            &case,
            Some("SELECT SUM(amount) FROM orders".to_string()),
            Some(QueryResult {
                columns: vec!["total".to_string()],
                rows: vec![vec!["43".to_string()]],
                truncated: false,
            }),
        );
        assert!(!failed.passed);
        assert!(failed
            .reasons
            .iter()
            .any(|reason| reason.contains("execution result mismatch")));
    }

    #[tokio::test]
    async fn failed_execution_does_not_count_as_pass() {
        let case = EvaluationCase {
            id: "case-2".to_string(),
            question: "销售额".to_string(),
            registry: registry(),
            dialect: "sqlite".to_string(),
            expected_sql: None,
            expected_result: Some(QueryResult::default()),
            limits: QueryLimits::default(),
        };
        let result = score_case(&case, Some("SELECT 1".to_string()), None);
        assert!(!result.passed);
        assert!(result
            .reasons
            .iter()
            .any(|reason| reason.contains("did not execute")));
    }

    const BASE_URL_ENV_NAME: &str = "DBCANON_MODEL_BASE_URL";
    const API_KEY_ENV_NAME: &str = "DBCANON_MODEL_API_KEY";
    const MODEL_NAME_ENV_NAME: &str = "DBCANON_MODEL_NAME";
    const LEGACY_BASE_URL_ENV_NAME: &str = "GOV_MODEL_BASE_URL";
    const LEGACY_API_KEY_ENV_NAME: &str = "GOV_MODEL_API_KEY";
    const LEGACY_MODEL_NAME_ENV_NAME: &str = "GOV_MODEL_NAME";
}
