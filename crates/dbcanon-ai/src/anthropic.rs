use async_trait::async_trait;
use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::chat::{ChatRequest, ChatResponse, Model, ModelError};
use crate::retry::{is_json_content_type, is_sse_content_type, send_with_retry, Utf8LineBuffer};

pub const ANTHROPIC_VERSION: &str = "2023-06-01";
pub const ANTHROPIC_MAX_TOKENS: u32 = 4096;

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
    #[serde(skip_serializing_if = "Option::is_none")]
    stream: Option<bool>,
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
    build_anthropic_request_body_with_stream(model, request, false)
}

pub fn build_anthropic_request_body_with_stream(
    model: &str,
    request: &ChatRequest,
    stream: bool,
) -> serde_json::Value {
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
        max_tokens: request.max_tokens.unwrap_or(ANTHROPIC_MAX_TOKENS),
        system,
        messages,
        stream: if stream { Some(true) } else { None },
    })
    .unwrap_or(serde_json::Value::Null)
}

#[derive(Debug, Deserialize)]
struct StreamEvent {
    #[serde(rename = "type", default)]
    event_type: Option<String>,
    #[serde(default)]
    delta: Option<StreamDelta>,
}

#[derive(Debug, Deserialize)]
struct StreamDelta {
    #[serde(default)]
    text: Option<String>,
}

pub fn parse_anthropic_sse_line(line: &str) -> Option<String> {
    let data = line.trim_start().strip_prefix("data:")?.trim();
    if data.is_empty() || data == "[DONE]" {
        return None;
    }
    let event: StreamEvent = serde_json::from_str(data).ok()?;
    if event.event_type.as_deref() != Some("content_block_delta") {
        return None;
    }
    event
        .delta
        .and_then(|delta| delta.text)
        .filter(|text| !text.is_empty())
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
        let endpoint = self.endpoint();
        let response = send_with_retry("anthropic 请求失败", || {
            self.client
                .post(&endpoint)
                .header("x-api-key", &self.api_key)
                .header("anthropic-version", ANTHROPIC_VERSION)
                .json(&body)
                .send()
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
                crate::openai_compatible::redact_text(&text)
            )));
        }
        Ok(ChatResponse {
            content: parse_anthropic_body(&text)?,
        })
    }

    async fn complete_stream(
        &self,
        request: &ChatRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> Result<ChatResponse, ModelError> {
        let body = build_anthropic_request_body_with_stream(&self.model, request, true);
        let endpoint = self.endpoint();
        let mut response = send_with_retry("anthropic 请求失败", || {
            self.client
                .post(&endpoint)
                .header("x-api-key", &self.api_key)
                .header("anthropic-version", ANTHROPIC_VERSION)
                .json(&body)
                .send()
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
                crate::openai_compatible::redact_text(&text)
            )));
        }
        if is_json_content_type(response.headers()) && !is_sse_content_type(response.headers()) {
            let text = response
                .text()
                .await
                .map_err(|error| ModelError::Response(error.to_string()))?;
            let content = parse_anthropic_body(&text)?;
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
                    if let Some(delta) = parse_anthropic_sse_line(&line) {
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
                if let Some(delta) = parse_anthropic_sse_line(&tail) {
                    on_delta(&delta);
                    full_content.push_str(&delta);
                }
            } else if !saw_sse && !tail.trim().is_empty() {
                raw_fallback.push_str(&tail);
            }
        }
        if !saw_sse && !raw_fallback.trim().is_empty() {
            let content = parse_anthropic_body(&raw_fallback)?;
            on_delta(&content);
            return Ok(ChatResponse { content });
        }
        let content = full_content.trim().to_string();
        if content.is_empty() {
            return Err(ModelError::Response(
                "anthropic returned no text block".to_string(),
            ));
        }
        Ok(ChatResponse { content })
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

    #[test]
    fn custom_max_tokens_and_default_4096() {
        assert_eq!(ANTHROPIC_MAX_TOKENS, 4096);
        let default_body =
            build_anthropic_request_body("claude", &ChatRequest::exchange("规则", "问题"));
        assert_eq!(default_body["max_tokens"], 4096);
        let custom_body = build_anthropic_request_body(
            "claude",
            &ChatRequest::exchange("规则", "问题").with_max_tokens(8192),
        );
        assert_eq!(custom_body["max_tokens"], 8192);
    }

    #[tokio::test]
    async fn streams_content_block_delta_and_falls_back_to_json() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let sse_body = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\"}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"你好\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"世界\"}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n",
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
            for chunk in sse_body.as_bytes().chunks(7) {
                socket.write_all(chunk).await.unwrap();
                socket.flush().await.unwrap();
            }
            let _ = socket.shutdown().await;
        });
        let model =
            AnthropicModel::new(format!("http://{addr}"), "claude", "sk-test", Client::new());
        let mut deltas = Vec::new();
        let res = model
            .complete_stream(&ChatRequest::exchange("s", "u"), &mut |d| {
                deltas.push(d.to_string());
            })
            .await
            .unwrap();
        assert_eq!(deltas, vec!["你好", "世界"]);
        assert_eq!(res.content, "你好世界");

        let json_body = r#"{"content":[{"type":"text","text":"回退文本"}]}"#;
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
        let model2 = AnthropicModel::new(
            format!("http://{addr2}"),
            "claude",
            "sk-test",
            Client::new(),
        );
        let mut deltas2 = Vec::new();
        let res2 = model2
            .complete_stream(&ChatRequest::exchange("s", "u"), &mut |d| {
                deltas2.push(d.to_string());
            })
            .await
            .unwrap();
        assert_eq!(deltas2, vec!["回退文本"]);
        assert_eq!(res2.content, "回退文本");
    }
}
