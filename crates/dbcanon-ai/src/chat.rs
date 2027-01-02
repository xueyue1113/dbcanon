use async_trait::async_trait;
use dbcanon_types::DbCanonError;
use serde::{Deserialize, Serialize};

pub const DISABLED_MESSAGE_ZH: &str =
    "AI 协作当前是关闭状态：请在「设置 → AI 协作」选择一个服务商（本地可用 Ollama）并填写模型，或重新启用后再试。";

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

    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: "assistant".to_string(),
            content: content.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatRequest {
    pub messages: Vec<ChatMessage>,
    pub max_tokens: Option<u32>,
}

impl ChatRequest {
    pub fn new(messages: Vec<ChatMessage>) -> Self {
        Self {
            messages,
            max_tokens: None,
        }
    }

    pub fn exchange(system: impl Into<String>, user: impl Into<String>) -> Self {
        Self {
            messages: vec![ChatMessage::system(system), ChatMessage::user(user)],
            max_tokens: None,
        }
    }

    pub fn with_max_tokens(mut self, max_tokens: u32) -> Self {
        self.max_tokens = Some(max_tokens);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatResponse {
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelNotConfigured {
    pub message: String,
}

impl ModelNotConfigured {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub fn from_config_error(error: &crate::ModelConfigError) -> Self {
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelError {
    NotConfigured(ModelNotConfigured),
    Disabled(String),
    Request(String),
    Response(String),
    Rejected(String),
}

impl std::fmt::Display for ModelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotConfigured(error) => write!(f, "{error}"),
            Self::Disabled(message) => write!(f, "{message}"),
            Self::Request(message) => write!(f, "model request failed: {message}"),
            Self::Response(message) => write!(f, "invalid model response: {message}"),
            Self::Rejected(message) => write!(f, "model output rejected: {message}"),
        }
    }
}

impl std::error::Error for ModelError {}

impl From<ModelError> for DbCanonError {
    fn from(error: ModelError) -> Self {
        DbCanonError::Unsupported(error.to_string())
    }
}

#[async_trait]
pub trait Model: Send + Sync {
    async fn complete(&self, request: &ChatRequest) -> Result<ChatResponse, ModelError>;

    async fn complete_stream(
        &self,
        request: &ChatRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> Result<ChatResponse, ModelError> {
        let response = self.complete(request).await?;
        if !response.content.is_empty() {
            on_delta(&response.content);
        }
        Ok(response)
    }
}

#[derive(Debug, Clone)]
pub struct DisabledModel;

#[async_trait]
impl Model for DisabledModel {
    async fn complete(&self, _request: &ChatRequest) -> Result<ChatResponse, ModelError> {
        Err(ModelError::Disabled(DISABLED_MESSAGE_ZH.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn disabled_model_returns_human_message() {
        let error = DisabledModel
            .complete(&ChatRequest::exchange("system", "user"))
            .await
            .unwrap_err();
        assert!(matches!(error, ModelError::Disabled(_)));
        assert!(error.to_string().contains("关闭"));
        assert!(error.to_string().contains("Ollama"));
    }

    #[test]
    fn exchange_builds_system_and_user_messages() {
        let request = ChatRequest::exchange("sys", "usr");
        assert_eq!(request.messages.len(), 2);
        assert_eq!(request.messages[0].role, "system");
        assert_eq!(request.messages[1].role, "user");
    }
}
