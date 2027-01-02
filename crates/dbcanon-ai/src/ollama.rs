use async_trait::async_trait;
use reqwest::Client;
use serde::Deserialize;

use crate::chat::{ChatMessage, ChatRequest, ChatResponse, Model, ModelError};
use crate::retry::{send_with_retry, Utf8LineBuffer};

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
struct OllamaOptions {
    num_predict: u32,
}

#[derive(Debug, serde::Serialize)]
struct WireRequest<'a> {
    model: &'a str,
    messages: &'a [ChatMessage],
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    options: Option<OllamaOptions>,
}

#[derive(Debug, Deserialize)]
struct WireResponse {
    #[serde(default)]
    message: Option<WireMessage>,
    #[serde(default)]
    response: Option<String>,
    #[serde(default)]
    done: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct WireMessage {
    #[serde(default)]
    content: Option<String>,
}

pub fn build_ollama_request_body(model: &str, request: &ChatRequest) -> serde_json::Value {
    build_ollama_request_body_with_stream(model, request, false)
}

pub fn build_ollama_request_body_with_stream(
    model: &str,
    request: &ChatRequest,
    stream: bool,
) -> serde_json::Value {
    serde_json::to_value(WireRequest {
        model,
        messages: &request.messages,
        stream,
        options: request
            .max_tokens
            .map(|num_predict| OllamaOptions { num_predict }),
    })
    .unwrap_or(serde_json::Value::Null)
}

fn parse_ollama_stream_line(line: &str) -> Option<(Option<String>, bool)> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let wire: WireResponse = serde_json::from_str(trimmed).ok()?;
    let delta = wire
        .message
        .and_then(|message| message.content)
        .or(wire.response)
        .filter(|text| !text.is_empty());
    let done = wire.done.unwrap_or(false);
    Some((delta, done))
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
        let endpoint = self.endpoint();
        let response = send_with_retry("ollama 请求失败", || {
            let mut builder = self.client.post(&endpoint).json(&body);
            if let Some(key) = self.api_key.as_deref().filter(|key| !key.trim().is_empty()) {
                builder = builder.bearer_auth(key);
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
                crate::openai_compatible::redact_text(&text)
            )));
        }
        Ok(ChatResponse {
            content: parse_ollama_body(&text)?,
        })
    }

    async fn complete_stream(
        &self,
        request: &ChatRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> Result<ChatResponse, ModelError> {
        let body = build_ollama_request_body_with_stream(&self.model, request, true);
        let endpoint = self.endpoint();
        let mut response = send_with_retry("ollama 请求失败", || {
            let mut builder = self.client.post(&endpoint).json(&body);
            if let Some(key) = self.api_key.as_deref().filter(|key| !key.trim().is_empty()) {
                builder = builder.bearer_auth(key);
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
                crate::openai_compatible::redact_text(&text)
            )));
        }
        let mut line_buf = Utf8LineBuffer::new();
        let mut full_content = String::new();
        let mut raw_fallback = String::new();
        let mut saw_ndjson = false;
        let mut done = false;
        while !done {
            let Some(chunk) = response
                .chunk()
                .await
                .map_err(|error| ModelError::Response(error.to_string()))?
            else {
                break;
            };
            for line in line_buf.push(&chunk) {
                if let Some((delta, line_done)) = parse_ollama_stream_line(&line) {
                    saw_ndjson = true;
                    if let Some(text) = delta {
                        on_delta(&text);
                        full_content.push_str(&text);
                    }
                    if line_done {
                        done = true;
                        break;
                    }
                } else if !saw_ndjson && !line.trim().is_empty() {
                    raw_fallback.push_str(&line);
                    raw_fallback.push('\n');
                }
            }
        }
        if !done {
            if let Some(tail) = line_buf.finish() {
                if let Some((delta, _)) = parse_ollama_stream_line(&tail) {
                    saw_ndjson = true;
                    if let Some(text) = delta {
                        on_delta(&text);
                        full_content.push_str(&text);
                    }
                } else if !saw_ndjson && !tail.trim().is_empty() {
                    raw_fallback.push_str(&tail);
                }
            }
        }
        if !saw_ndjson && !raw_fallback.trim().is_empty() {
            let content = parse_ollama_body(&raw_fallback)?;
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

    #[test]
    fn request_body_sets_num_predict_from_max_tokens() {
        let body = build_ollama_request_body(
            "qwen",
            &ChatRequest::exchange("s", "u").with_max_tokens(512),
        );
        assert_eq!(body["options"]["num_predict"], 512);
    }

    #[tokio::test]
    async fn streams_ndjson_lines_until_done() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let ndjson = concat!(
            "{\"message\":{\"role\":\"assistant\",\"content\":\"本地\"},\"done\":false}\n",
            "{\"message\":{\"role\":\"assistant\",\"content\":\"流式\"},\"done\":false}\n",
            "{\"message\":{\"role\":\"assistant\",\"content\":\"完成\"},\"done\":true}\n",
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let _ = socket.read(&mut buf).await;
            let header = "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nConnection: close\r\n\r\n";
            socket.write_all(header.as_bytes()).await.unwrap();
            for chunk in ndjson.as_bytes().chunks(6) {
                socket.write_all(chunk).await.unwrap();
                socket.flush().await.unwrap();
            }
            let _ = socket.shutdown().await;
        });
        let model = OllamaModel::new(format!("http://{addr}"), "qwen", Client::new());
        let mut deltas = Vec::new();
        let res = model
            .complete_stream(&ChatRequest::exchange("s", "u"), &mut |d| {
                deltas.push(d.to_string());
            })
            .await
            .unwrap();
        assert_eq!(deltas, vec!["本地", "流式", "完成"]);
        assert_eq!(res.content, "本地流式完成");
    }
}
