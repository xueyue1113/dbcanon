use std::env;

use async_trait::async_trait;
use dbcanon_types::DbCanonError;
use serde::{Deserialize, Serialize};

pub const BASE_URL_ENV: &str = "DBCANON_MODEL_BASE_URL";
pub const API_KEY_ENV: &str = "DBCANON_MODEL_API_KEY";
pub const MODEL_NAME_ENV: &str = "DBCANON_MODEL_NAME";
pub const LEGACY_BASE_URL_ENV: &str = "GOV_MODEL_BASE_URL";
pub const LEGACY_API_KEY_ENV: &str = "GOV_MODEL_API_KEY";
pub const LEGACY_MODEL_NAME_ENV: &str = "GOV_MODEL_NAME";

#[derive(Clone, PartialEq, Eq)]
pub struct ModelConfig {
    pub base_url: String,
    pub model: String,
    api_key: String,
}

impl std::fmt::Debug for ModelConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModelConfig")
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &"[redacted]")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelConfigError {
    NotConfigured { missing: Vec<&'static str> },
}

impl std::fmt::Display for ModelConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotConfigured { missing } => {
                write!(f, "model not configured; missing {}", missing.join(", "))
            }
        }
    }
}

impl std::error::Error for ModelConfigError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelNotConfigured {
    pub message: String,
}

impl ModelNotConfigured {
    pub fn from_config_error(error: &ModelConfigError) -> Self {
        Self {
            message: format!(
                "{error}; set DBCANON_MODEL_BASE_URL, DBCANON_MODEL_API_KEY and DBCANON_MODEL_NAME"
            ),
        }
    }
}

impl std::fmt::Display for ModelNotConfigured {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ModelNotConfigured {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".to_string(),
            content: content.into(),
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".to_string(),
            content: content.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatRequest {
    pub messages: Vec<ChatMessage>,
}

impl ChatRequest {
    pub fn new(messages: Vec<ChatMessage>) -> Self {
        Self { messages }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatResponse {
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelError {
    NotConfigured(ModelNotConfigured),
    Request(String),
    Response(String),
    Rejected(String),
}

impl std::fmt::Display for ModelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotConfigured(error) => write!(f, "{error}"),
            Self::Request(message) => write!(f, "model request failed: {message}"),
            Self::Response(message) => write!(f, "invalid model response: {message}"),
            Self::Rejected(message) => write!(f, "model output rejected: {message}"),
        }
    }
}

impl std::error::Error for ModelError {}

#[async_trait]
pub trait Model: Send + Sync {
    async fn complete(&self, request: &ChatRequest) -> Result<ChatResponse, ModelError>;
}

#[derive(Debug, Clone)]
pub struct OpenAICompatibleModel {
    config: ModelConfig,
    client: reqwest::Client,
}

impl OpenAICompatibleModel {
    pub fn from_env() -> Result<Self, ModelNotConfigured> {
        let config = ModelConfig::from_env()
            .map_err(|error| ModelNotConfigured::from_config_error(&error))?;
        Ok(Self::new(config))
    }

    pub fn new(config: ModelConfig) -> Self {
        Self {
            config,
            client: reqwest::Client::new(),
        }
    }

    pub fn config(&self) -> &ModelConfig {
        &self.config
    }

    fn endpoint(&self) -> String {
        let base = self.config.base_url.trim_end_matches('/');
        if base.to_ascii_lowercase().ends_with("/chat/completions") {
            base.to_string()
        } else {
            format!("{base}/chat/completions")
        }
    }
}

#[async_trait]
impl Model for OpenAICompatibleModel {
    async fn complete(&self, request: &ChatRequest) -> Result<ChatResponse, ModelError> {
        let body = WireRequest {
            model: self.config.model.clone(),
            messages: request.messages.clone(),
        };
        let response = self
            .client
            .post(self.endpoint())
            .bearer_auth(&self.config.api_key)
            .json(&body)
            .send()
            .await
            .map_err(|error| ModelError::Request(error.to_string()))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|error| ModelError::Response(error.to_string()))?;
        if !status.is_success() {
            return Err(ModelError::Request(format!(
                "HTTP {}: {}",
                status.as_u16(),
                redact_text(&text)
            )));
        }
        let wire: WireResponse =
            serde_json::from_str(&text).map_err(|error| ModelError::Response(error.to_string()))?;
        let content = wire
            .choices
            .into_iter()
            .next()
            .map(|choice| choice.message.content)
            .ok_or_else(|| ModelError::Response("no choices returned".to_string()))?;
        Ok(ChatResponse { content })
    }
}

impl ModelConfig {
    pub fn from_env() -> Result<Self, ModelConfigError> {
        let base_url = env_var_with_fallback(BASE_URL_ENV, LEGACY_BASE_URL_ENV);
        let model = env_var_with_fallback(MODEL_NAME_ENV, LEGACY_MODEL_NAME_ENV);
        let api_key = env_var_with_fallback(API_KEY_ENV, LEGACY_API_KEY_ENV);
        let mut missing = Vec::new();
        if base_url.is_none() {
            missing.push(BASE_URL_ENV);
        }
        if api_key.is_none() {
            missing.push(API_KEY_ENV);
        }
        if model.is_none() {
            missing.push(MODEL_NAME_ENV);
        }
        if !missing.is_empty() {
            return Err(ModelConfigError::NotConfigured { missing });
        }
        Ok(Self {
            base_url: base_url.unwrap_or_default(),
            model: model.unwrap_or_default(),
            api_key: api_key.unwrap_or_default(),
        })
    }

    pub fn from_values(
        base_url: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
    ) -> Result<Self, ModelConfigError> {
        let base_url = base_url.into();
        let api_key = api_key.into();
        let model = model.into();
        let mut missing = Vec::new();
        if base_url.trim().is_empty() {
            missing.push(BASE_URL_ENV);
        }
        if api_key.trim().is_empty() {
            missing.push(API_KEY_ENV);
        }
        if model.trim().is_empty() {
            missing.push(MODEL_NAME_ENV);
        }
        if !missing.is_empty() {
            return Err(ModelConfigError::NotConfigured { missing });
        }
        Ok(Self {
            base_url,
            api_key,
            model,
        })
    }

    pub fn redacted(&self) -> String {
        format!("{}@{}", self.model, self.base_url)
    }
}

impl From<ModelError> for DbCanonError {
    fn from(error: ModelError) -> Self {
        DbCanonError::Unsupported(error.to_string())
    }
}

fn env_var_with_fallback(primary: &str, legacy: &str) -> Option<String> {
    env::var(primary)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            env::var(legacy)
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
}

fn redact_text(text: &str) -> String {
    let mut result = String::new();
    for value in text.lines() {
        let trimmed = value.trim();
        if trimmed.to_ascii_lowercase().contains("authorization")
            || trimmed.to_ascii_lowercase().contains("api_key")
        {
            result.push_str("[redacted]\n");
        } else {
            result.push_str(value);
            result.push('\n');
        }
    }
    result
}

#[derive(Debug, Serialize)]
struct WireRequest {
    model: String,
    messages: Vec<ChatMessage>,
}

#[derive(Debug, Deserialize)]
struct WireResponse {
    choices: Vec<WireChoice>,
}

#[derive(Debug, Deserialize)]
struct WireChoice {
    message: WireMessage,
}

#[derive(Debug, Deserialize)]
struct WireMessage {
    content: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockModel;

    #[async_trait]
    impl Model for MockModel {
        async fn complete(&self, request: &ChatRequest) -> Result<ChatResponse, ModelError> {
            assert_eq!(request.messages.len(), 1);
            Ok(ChatResponse {
                content: "SELECT 1".to_string(),
            })
        }
    }

    #[test]
    fn from_env_reports_all_missing_values() {
        let previous_base = env::var(BASE_URL_ENV).ok();
        let previous_key = env::var(API_KEY_ENV).ok();
        let previous_model = env::var(MODEL_NAME_ENV).ok();
        let previous_legacy_base = env::var(LEGACY_BASE_URL_ENV).ok();
        let previous_legacy_key = env::var(LEGACY_API_KEY_ENV).ok();
        let previous_legacy_model = env::var(LEGACY_MODEL_NAME_ENV).ok();
        env::remove_var(BASE_URL_ENV);
        env::remove_var(API_KEY_ENV);
        env::remove_var(MODEL_NAME_ENV);
        env::remove_var(LEGACY_BASE_URL_ENV);
        env::remove_var(LEGACY_API_KEY_ENV);
        env::remove_var(LEGACY_MODEL_NAME_ENV);
        let config_error = ModelConfig::from_env().unwrap_err();
        assert_eq!(
            config_error,
            ModelConfigError::NotConfigured {
                missing: vec![BASE_URL_ENV, API_KEY_ENV, MODEL_NAME_ENV]
            }
        );
        let error = OpenAICompatibleModel::from_env().err().unwrap();
        assert!(error.to_string().contains(API_KEY_ENV));
        if let Some(value) = previous_base {
            env::set_var(BASE_URL_ENV, value);
        }
        if let Some(value) = previous_key {
            env::set_var(API_KEY_ENV, value);
        }
        if let Some(value) = previous_model {
            env::set_var(MODEL_NAME_ENV, value);
        }
        if let Some(value) = previous_legacy_base {
            env::set_var(LEGACY_BASE_URL_ENV, value);
        }
        if let Some(value) = previous_legacy_key {
            env::set_var(LEGACY_API_KEY_ENV, value);
        }
        if let Some(value) = previous_legacy_model {
            env::set_var(LEGACY_MODEL_NAME_ENV, value);
        }
    }

    #[test]
    fn from_values_rejects_empty_configuration() {
        let error =
            ModelConfig::from_values("https://example.invalid/v1", "", "model").unwrap_err();
        assert_eq!(
            error,
            ModelConfigError::NotConfigured {
                missing: vec![API_KEY_ENV]
            }
        );
    }

    #[test]
    fn config_never_exposes_api_key_in_display() {
        let config =
            ModelConfig::from_values("https://example.invalid/v1", "test-secret", "m").unwrap();
        assert!(!config.redacted().contains("test-secret"));
        assert!(!format!("{config:?}").contains("test-secret"));
    }

    #[test]
    fn endpoint_appends_chat_completions_once() {
        let config = ModelConfig::from_values("https://example.invalid/v1/", "k", "m").unwrap();
        let model = OpenAICompatibleModel::new(config);
        assert_eq!(
            model.endpoint(),
            "https://example.invalid/v1/chat/completions"
        );
    }

    #[tokio::test]
    async fn mock_model_returns_structured_response() {
        let response = MockModel
            .complete(&ChatRequest::new(vec![ChatMessage::user("hello")]))
            .await
            .unwrap();
        assert_eq!(response.content, "SELECT 1");
    }
}
