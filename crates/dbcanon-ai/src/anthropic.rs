use async_trait::async_trait;
use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::chat::{ChatRequest, ChatResponse, Model, ModelError};

pub const ANTHROPIC_VERSION: &str = "2023-06-01";
pub const ANTHROPIC_MAX_TOKENS: u32 = 1024;

pub fn anthropic_messages_endpoint(base_url: &str) -> String {
    let base = base_url.trim_end_matches('/');
    let lowered = base.to_ascii_lowercase();
    if lowered.ends_with("/v1/messages") {
        return base.to_string();
    }
    if lowered.ends_with("/v1") {
        return format!("{base}/messages");
    }
    format!("{base}/v1/messages")
}

pub struct AnthropicModel {
    base_url: String,
    model: String,
    api_key: String,
    client: Client,
}

impl std::fmt::Debug for AnthropicModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AnthropicModel")
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &"[redacted]")
            .finish()
    }
}

impl AnthropicModel {
    pub fn new(
        base_url: impl Into<String>,
        model: impl Into<String>,
        api_key: impl Into<String>,
        client: Client,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            model: model.into(),
            api_key: api_key.into(),
            client,
        }
    }

    pub fn endpoint(&self) -> String {
        anthropic_messages_endpoint(&self.base_url)
    }
}

#[derive(Debug, Serialize)]
struct WireRequest<'a> {
    model: &'a str,
    max_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<String>,
    messages: Vec<WireMessage<'a>>,
}

#[derive(Debug, Serialize)]
struct WireMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Debug, Deserialize)]
struct WireResponse {
    #[serde(default)]
    content: Vec<WireBlock>,
}

#[derive(Debug, Deserialize)]
struct WireBlock {
    #[serde(default)]
    text: Option<String>,
}

pub fn build_anthropic_request_body(model: &str, request: &ChatRequest) -> serde_json::Value {
    let system_parts: Vec<&str> = request
        .messages
        .iter()
        .filter(|message| message.role == "system")
        .map(|message| message.content.as_str())
        .collect();
    let system = if system_parts.is_empty() {
        None
    } else {
        Some(system_parts.join("\n\n"))
    };
    let messages: Vec<WireMessage<'_>> = request
        .messages
        .iter()
        .filter(|message| message.role != "system")
        .map(|message| WireMessage {
            role: if message.role == "assistant" {
                "assistant"
            } else {
                "user"
            },
            content: &message.content,
        })
        .collect();
    serde_json::to_value(WireRequest {
        model,
        max_tokens: ANTHROPIC_MAX_TOKENS,
        system,
        messages,
    })
    .unwrap_or(serde_json::Value::Null)
}

pub fn parse_anthropic_body(text: &str) -> Result<String, ModelError> {
    let wire: WireResponse =
        serde_json::from_str(text).map_err(|error| ModelError::Response(error.to_string()))?;
    let content = wire
        .content
        .into_iter()
        .filter_map(|block| block.text)
        .collect::<Vec<_>>()
        .join("")
        .trim()
        .to_string();
    if content.is_empty() {
        return Err(ModelError::Response(
            "anthropic returned no text block".to_string(),
        ));
    }
    Ok(content)
}

#[async_trait]
impl Model for AnthropicModel {
    async fn complete(&self, request: &ChatRequest) -> Result<ChatResponse, ModelError> {
        let body = build_anthropic_request_body(&self.model, request);
        let response = self
            .client
            .post(self.endpoint())
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .json(&body)
            .send()
            .await
            .map_err(|error| ModelError::Request(format!("anthropic 请求失败: {error}")))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|error| ModelError::Response(error.to_string()))?;
        if !status.is_success() {
            return Err(ModelError::Request(format!(
                "HTTP {}: {}",
                status.as_u16(),
                crate::openai_compatible::redact_text(&text)
            )));
        }
        Ok(ChatResponse {
            content: parse_anthropic_body(&text)?,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_appends_messages_once() {
        assert_eq!(
            anthropic_messages_endpoint("https://api.anthropic.com"),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            anthropic_messages_endpoint("https://api.anthropic.com/v1"),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            anthropic_messages_endpoint("https://api.anthropic.com/v1/messages"),
            "https://api.anthropic.com/v1/messages"
        );
    }

    #[test]
    fn system_moves_out_of_messages_array() {
        let body = build_anthropic_request_body("claude", &ChatRequest::exchange("规则", "问题"));
        assert_eq!(body["system"], "规则");
        assert_eq!(body["messages"].as_array().unwrap().len(), 1);
        assert_eq!(body["messages"][0]["role"], "user");
        assert_eq!(body["max_tokens"], ANTHROPIC_MAX_TOKENS);
    }

    #[test]
    fn parses_text_blocks() {
        let body = r#"{"content":[{"type":"text","text":"解释"},{"type":"text","text":"与建议"}]}"#;
        assert_eq!(parse_anthropic_body(body).unwrap(), "解释与建议");
    }

    #[test]
    fn rejects_response_without_text() {
        let error = parse_anthropic_body(r#"{"content":[]}"#).unwrap_err();
        assert!(matches!(error, ModelError::Response(_)));
    }

    #[test]
    fn debug_redacts_api_key() {
        let model = AnthropicModel::new(
            "https://api.anthropic.com",
            "claude",
            "sk-ant-secret",
            Client::new(),
        );
        assert!(!format!("{model:?}").contains("sk-ant-secret"));
        assert!(format!("{model:?}").contains("[redacted]"));
    }
}
