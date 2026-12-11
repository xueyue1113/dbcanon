use async_trait::async_trait;
use reqwest::Client;
use serde::Deserialize;

use crate::chat::{ChatMessage, ChatRequest, ChatResponse, Model, ModelError};

pub fn ollama_chat_endpoint(base_url: &str) -> String {
    let base = base_url.trim_end_matches('/');
    if base.to_ascii_lowercase().ends_with("/api/chat") {
        return base.to_string();
    }
    format!("{base}/api/chat")
}

pub struct OllamaModel {
    base_url: String,
    model: String,
    api_key: Option<String>,
    client: Client,
}

impl std::fmt::Debug for OllamaModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OllamaModel")
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &self.api_key.as_ref().map(|_| "[redacted]"))
            .finish()
    }
}

impl OllamaModel {
    pub fn new(base_url: impl Into<String>, model: impl Into<String>, client: Client) -> Self {
        Self {
            base_url: base_url.into(),
            model: model.into(),
            api_key: None,
            client,
        }
    }

    pub fn with_api_key(mut self, api_key: Option<String>) -> Self {
        self.api_key = api_key;
        self
    }

    pub fn endpoint(&self) -> String {
        ollama_chat_endpoint(&self.base_url)
    }
}

#[derive(Debug, serde::Serialize)]
struct WireRequest<'a> {
    model: &'a str,
    messages: &'a [ChatMessage],
    stream: bool,
}

#[derive(Debug, Deserialize)]
struct WireResponse {
    #[serde(default)]
    message: Option<WireMessage>,
    #[serde(default)]
    response: Option<String>,
}

#[derive(Debug, Deserialize)]
struct WireMessage {
    #[serde(default)]
    content: Option<String>,
}

pub fn build_ollama_request_body(model: &str, request: &ChatRequest) -> serde_json::Value {
    serde_json::to_value(WireRequest {
        model,
        messages: &request.messages,
        stream: false,
    })
    .unwrap_or(serde_json::Value::Null)
}

pub fn parse_ollama_body(text: &str) -> Result<String, ModelError> {
    let wire: WireResponse =
        serde_json::from_str(text).map_err(|error| ModelError::Response(error.to_string()))?;
    let content = wire
        .message
        .and_then(|message| message.content)
        .or(wire.response)
        .ok_or_else(|| ModelError::Response("ollama returned no message content".to_string()))?;
    if content.trim().is_empty() {
        return Err(ModelError::Response("empty content returned".to_string()));
    }
    Ok(content)
}

#[async_trait]
impl Model for OllamaModel {
    async fn complete(&self, request: &ChatRequest) -> Result<ChatResponse, ModelError> {
        let body = build_ollama_request_body(&self.model, request);
        let mut builder = self.client.post(self.endpoint()).json(&body);
        if let Some(key) = self.api_key.as_deref().filter(|key| !key.trim().is_empty()) {
            builder = builder.bearer_auth(key);
        }
        let response = builder
            .send()
            .await
            .map_err(|error| ModelError::Request(format!("ollama 请求失败: {error}")))?;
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
            content: parse_ollama_body(&text)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_appends_api_chat_once() {
        assert_eq!(
            ollama_chat_endpoint("http://127.0.0.1:11434/"),
            "http://127.0.0.1:11434/api/chat"
        );
        assert_eq!(
            ollama_chat_endpoint("http://127.0.0.1:11434/api/chat"),
            "http://127.0.0.1:11434/api/chat"
        );
    }

    #[test]
    fn parses_native_chat_response() {
        let body = r#"{"message":{"role":"assistant","content":"本地模型答复"},"done":true}"#;
        assert_eq!(parse_ollama_body(body).unwrap(), "本地模型答复");
    }

    #[test]
    fn parses_legacy_generate_response() {
        let body = r#"{"response":"旧接口答复","done":true}"#;
        assert_eq!(parse_ollama_body(body).unwrap(), "旧接口答复");
    }

    #[test]
    fn rejects_empty_ollama_content() {
        let error = parse_ollama_body(r#"{"message":{"content":"   "}}"#).unwrap_err();
        assert!(matches!(error, ModelError::Response(_)));
    }

    #[test]
    fn request_body_is_non_streaming() {
        let body = build_ollama_request_body("qwen", &ChatRequest::exchange("s", "u"));
        assert_eq!(body["stream"], serde_json::Value::Bool(false));
        assert_eq!(body["model"], "qwen");
    }

    #[test]
    fn debug_redacts_api_key() {
        let model = OllamaModel::new("http://127.0.0.1:11434", "qwen", Client::new())
            .with_api_key(Some("sk-secret".to_string()));
        assert!(!format!("{model:?}").contains("sk-secret"));
        assert!(format!("{model:?}").contains("[redacted]"));
    }
}
