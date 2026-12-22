use std::env;

use async_trait::async_trait;
use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::chat::{ChatMessage, ChatRequest, ChatResponse, Model, ModelError, ModelNotConfigured};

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

#[derive(Debug, Clone)]
pub struct OpenAICompatibleModel {
    config: ModelConfig,
    client: Client,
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
            client: crate::client::default_http_client(),
        }
    }

    pub fn with_client(config: ModelConfig, client: Client) -> Self {
        Self { config, client }
    }

    pub fn config(&self) -> &ModelConfig {
        &self.config
    }

    fn endpoint(&self) -> String {
        openai_chat_endpoint(&self.config.base_url)
    }
}

pub fn openai_chat_endpoint(base_url: &str) -> String {
    let base = base_url.trim_end_matches('/');
    if base.to_ascii_lowercase().ends_with("/chat/completions") {
        return base.to_string();
    }
    let host_only = base
        .strip_prefix("https://")
        .or_else(|| base.strip_prefix("http://"))
        .is_some_and(|rest| !rest.contains('/'));
    if host_only
        && [
            "https://api.openai.com",
            "https://api.deepseek.com",
            "https://api.moonshot.cn",
            "https://api.groq.com",
            "https://api.x.ai",
        ]
        .iter()
        .any(|known| base.eq_ignore_ascii_case(known))
    {
        return format!("{base}/v1/chat/completions");
    }
    format!("{base}/chat/completions")
}

#[derive(Debug, Serialize)]
struct WireRequest<'a> {
    model: &'a str,
    messages: &'a [ChatMessage],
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
    #[serde(default)]
    content: Option<String>,
}

pub fn parse_openai_body(text: &str) -> Result<String, ModelError> {
    let wire: WireResponse =
        serde_json::from_str(text).map_err(|error| ModelError::Response(error.to_string()))?;
    let content = wire
        .choices
        .into_iter()
        .next()
        .and_then(|choice| choice.message.content)
        .ok_or_else(|| ModelError::Response("no choices returned".to_string()))?;
    if content.trim().is_empty() {
        return Err(ModelError::Response("empty content returned".to_string()));
    }
    Ok(content)
}

pub fn build_openai_request_body(model: &str, request: &ChatRequest) -> serde_json::Value {
    serde_json::to_value(WireRequest {
        model,
        messages: &request.messages,
    })
    .unwrap_or(serde_json::Value::Null)
}

#[async_trait]
impl Model for OpenAICompatibleModel {
    async fn complete(&self, request: &ChatRequest) -> Result<ChatResponse, ModelError> {
        let body = WireRequest {
            model: &self.config.model,
            messages: &request.messages,
        };
        let mut builder = self.client.post(self.endpoint()).json(&body);
        if !self.config.api_key.trim().is_empty() {
            builder = builder.bearer_auth(&self.config.api_key);
        }
        let response = builder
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
        Ok(ChatResponse {
            content: parse_openai_body(&text)?,
        })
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

    pub fn from_optional_values(
        base_url: impl Into<String>,
        api_key: Option<String>,
        model: impl Into<String>,
    ) -> Result<Self, ModelConfigError> {
        let base_url = base_url.into();
        let model = model.into();
        let mut missing = Vec::new();
        if base_url.trim().is_empty() {
            missing.push(BASE_URL_ENV);
        }
        if model.trim().is_empty() {
            missing.push(MODEL_NAME_ENV);
        }
        if !missing.is_empty() {
            return Err(ModelConfigError::NotConfigured { missing });
        }
        Ok(Self {
            base_url,
            api_key: api_key.unwrap_or_default(),
            model,
        })
    }

    pub fn api_key(&self) -> &str {
        &self.api_key
    }

    pub fn redacted(&self) -> String {
        format!("{}@{}", self.model, self.base_url)
    }
}

pub(crate) fn env_var_with_fallback(primary: &str, legacy: &str) -> Option<String> {
    env::var(primary)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            env::var(legacy)
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
}

pub(crate) fn redact_text(text: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(
            openai_chat_endpoint("https://example.invalid/v1/"),
            "https://example.invalid/v1/chat/completions"
        );
        assert_eq!(
            openai_chat_endpoint("https://example.invalid/v1/chat/completions"),
            "https://example.invalid/v1/chat/completions"
        );
        assert_eq!(
            openai_chat_endpoint("https://api.openai.com"),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            openai_chat_endpoint("https://api.openai.com/v1"),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            openai_chat_endpoint("https://api.deepseek.com"),
            "https://api.deepseek.com/v1/chat/completions"
        );
    }

    #[test]
    fn parses_openai_wire_response() {
        let body = r#"{"choices":[{"message":{"role":"assistant","content":"解释如下"}}]}"#;
        assert_eq!(parse_openai_body(body).unwrap(), "解释如下");
    }

    #[test]
    fn rejects_openai_response_without_choices() {
        let error = parse_openai_body(r#"{"choices":[]}"#).unwrap_err();
        assert!(matches!(error, ModelError::Response(_)));
    }

    #[test]
    fn request_body_carries_only_model_and_messages() {
        let body = build_openai_request_body("m", &ChatRequest::exchange("s", "u"));
        let mut keys: Vec<&String> = body.as_object().unwrap().keys().collect();
        keys.sort();
        assert_eq!(keys, vec!["messages", "model"]);
    }
}
