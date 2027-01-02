use std::env;

use async_trait::async_trait;
use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::chat::{ChatMessage, ChatRequest, ChatResponse, Model, ModelError, ModelNotConfigured};
use crate::retry::{is_json_content_type, is_sse_content_type, send_with_retry, Utf8LineBuffer};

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
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stream: Option<bool>,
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

#[derive(Debug, Deserialize)]
struct WireStreamResponse {
    #[serde(default)]
    choices: Vec<WireStreamChoice>,
}

#[derive(Debug, Deserialize)]
struct WireStreamChoice {
    #[serde(default)]
    delta: Option<WireDelta>,
}

#[derive(Debug, Deserialize)]
struct WireDelta {
    #[serde(default)]
    content: Option<String>,
}

pub fn parse_openai_sse_line(line: &str) -> Option<String> {
    let data = line.trim_start().strip_prefix("data:")?.trim();
    if data.is_empty() || data == "[DONE]" {
        return None;
    }
    let wire: WireStreamResponse = serde_json::from_str(data).ok()?;
    wire.choices
        .into_iter()
        .next()
        .and_then(|choice| choice.delta)
        .and_then(|delta| delta.content)
        .filter(|content| !content.is_empty())
}

pub fn build_openai_request_body(model: &str, request: &ChatRequest) -> serde_json::Value {
    build_openai_request_body_with_stream(model, request, false)
}

pub fn build_openai_request_body_with_stream(
    model: &str,
    request: &ChatRequest,
    stream: bool,
) -> serde_json::Value {
    serde_json::to_value(WireRequest {
        model,
        messages: &request.messages,
        max_tokens: request.max_tokens,
        stream: if stream { Some(true) } else { None },
    })
    .unwrap_or(serde_json::Value::Null)
}

#[async_trait]
impl Model for OpenAICompatibleModel {
    async fn complete(&self, request: &ChatRequest) -> Result<ChatResponse, ModelError> {
        let body = build_openai_request_body(&self.config.model, request);
        let endpoint = self.endpoint();
        let response = send_with_retry("", || {
            let mut builder = self.client.post(&endpoint).json(&body);
            if !self.config.api_key.trim().is_empty() {
                builder = builder.bearer_auth(&self.config.api_key);
            }
            builder.send()
        })
        .await?;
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

    async fn complete_stream(
        &self,
        request: &ChatRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> Result<ChatResponse, ModelError> {
        let body = build_openai_request_body_with_stream(&self.config.model, request, true);
        let endpoint = self.endpoint();
        let mut response = send_with_retry("", || {
            let mut builder = self.client.post(&endpoint).json(&body);
            if !self.config.api_key.trim().is_empty() {
                builder = builder.bearer_auth(&self.config.api_key);
            }
            builder.send()
        })
        .await?;
        let status = response.status();
        if !status.is_success() {
            let text = response
                .text()
                .await
                .map_err(|error| ModelError::Response(error.to_string()))?;
            return Err(ModelError::Request(format!(
                "HTTP {}: {}",
                status.as_u16(),
                redact_text(&text)
            )));
        }
        if is_json_content_type(response.headers()) && !is_sse_content_type(response.headers()) {
            let text = response
                .text()
                .await
                .map_err(|error| ModelError::Response(error.to_string()))?;
            let content = parse_openai_body(&text)?;
            on_delta(&content);
            return Ok(ChatResponse { content });
        }
        let mut line_buf = Utf8LineBuffer::new();
        let mut full_content = String::new();
        let mut raw_fallback = String::new();
        let mut saw_sse = false;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| ModelError::Response(error.to_string()))?
        {
            for line in line_buf.push(&chunk) {
                if line.trim_start().starts_with("data:") {
                    saw_sse = true;
                    if let Some(delta) = parse_openai_sse_line(&line) {
                        on_delta(&delta);
                        full_content.push_str(&delta);
                    }
                } else if !saw_sse && !line.trim().is_empty() {
                    raw_fallback.push_str(&line);
                    raw_fallback.push('\n');
                }
            }
        }
        if let Some(tail) = line_buf.finish() {
            if tail.trim_start().starts_with("data:") {
                saw_sse = true;
                if let Some(delta) = parse_openai_sse_line(&tail) {
                    on_delta(&delta);
                    full_content.push_str(&delta);
                }
            } else if !saw_sse && !tail.trim().is_empty() {
                raw_fallback.push_str(&tail);
            }
        }
        if !saw_sse && !raw_fallback.trim().is_empty() {
            let content = parse_openai_body(&raw_fallback)?;
            on_delta(&content);
            return Ok(ChatResponse { content });
        }
        if full_content.trim().is_empty() {
            return Err(ModelError::Response("empty content returned".to_string()));
        }
        Ok(ChatResponse {
            content: full_content,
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

        let body_with_max =
            build_openai_request_body("m", &ChatRequest::exchange("s", "u").with_max_tokens(2048));
        assert_eq!(body_with_max["max_tokens"], 2048);
    }

    #[tokio::test]
    async fn streams_multibyte_sse_and_falls_back_to_json() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let sse_body = concat!(
            ": heartbeat\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"数据\"}}]}\r\n\r\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"治理\"}}]}\n\n",
            "data: [DONE]\n\n",
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let _ = socket.read(&mut buf).await;
            let header =
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
            socket.write_all(header.as_bytes()).await.unwrap();
            for chunk in sse_body.as_bytes().chunks(5) {
                socket.write_all(chunk).await.unwrap();
                socket.flush().await.unwrap();
            }
            let _ = socket.shutdown().await;
        });
        let config =
            ModelConfig::from_values(format!("http://{addr}/v1"), "sk-test", "gpt-test").unwrap();
        let model = OpenAICompatibleModel::with_client(config, Client::new());
        let mut deltas = Vec::new();
        let res = model
            .complete_stream(&ChatRequest::exchange("s", "u"), &mut |d| {
                deltas.push(d.to_string());
            })
            .await
            .unwrap();
        assert_eq!(deltas, vec!["数据", "治理"]);
        assert_eq!(res.content, "数据治理");

        let json_body = r#"{"choices":[{"message":{"role":"assistant","content":"普通回退"}}]}"#;
        let listener2 = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr2 = listener2.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener2.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let _ = socket.read(&mut buf).await;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                json_body.len(),
                json_body
            );
            socket.write_all(resp.as_bytes()).await.unwrap();
            let _ = socket.shutdown().await;
        });
        let config2 =
            ModelConfig::from_values(format!("http://{addr2}/v1"), "sk-test", "gpt-test").unwrap();
        let model2 = OpenAICompatibleModel::with_client(config2, Client::new());
        let mut deltas2 = Vec::new();
        let res2 = model2
            .complete_stream(&ChatRequest::exchange("s", "u"), &mut |d| {
                deltas2.push(d.to_string());
            })
            .await
            .unwrap();
        assert_eq!(deltas2, vec!["普通回退"]);
        assert_eq!(res2.content, "普通回退");
    }
}
