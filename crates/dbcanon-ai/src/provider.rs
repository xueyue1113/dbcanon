use std::sync::Arc;

use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::anthropic::AnthropicModel;
use crate::chat::{
    ChatRequest, ChatResponse, DisabledModel, Model, ModelError, ModelNotConfigured,
};
use crate::ollama::OllamaModel;
use crate::openai_compatible::{ModelConfig, OpenAICompatibleModel};
use crate::secret::SecretStore;

pub const DEFAULT_OLLAMA_BASE_URL: &str = "http://127.0.0.1:11434";
pub const DEFAULT_DEEPSEEK_BASE_URL: &str = "https://api.deepseek.com";
pub const DEFAULT_ANTHROPIC_BASE_URL: &str = "https://api.anthropic.com";
pub const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";
pub const PROVIDER_HINT_ZH: &str = "请在「设置 → AI 协作」补全配置后重试";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderKind {
    #[serde(rename = "ollama")]
    Ollama,
    #[serde(rename = "openai")]
    OpenAi,
    #[serde(rename = "openai_compatible")]
    OpenAiCompatible,
    #[serde(rename = "deepseek")]
    DeepSeek,
    #[serde(rename = "anthropic")]
    Anthropic,
    #[serde(rename = "disabled")]
    Disabled,
}

impl ProviderKind {
    pub fn code(self) -> &'static str {
        match self {
            Self::Ollama => "ollama",
            Self::OpenAi => "openai",
            Self::OpenAiCompatible => "openai_compatible",
            Self::DeepSeek => "deepseek",
            Self::Anthropic => "anthropic",
            Self::Disabled => "disabled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "ollama" => Some(Self::Ollama),
            "openai" | "chatgpt" | "gpt" => Some(Self::OpenAi),
            "openai_compatible" | "openai-compatible" | "openai_compat" | "generic" | "custom" => {
                Some(Self::OpenAiCompatible)
            }
            "deepseek" => Some(Self::DeepSeek),
            "anthropic" | "claude" => Some(Self::Anthropic),
            "disabled" | "off" | "none" => Some(Self::Disabled),
            _ => None,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Ollama => "Ollama（本地）",
            Self::OpenAi => "ChatGPT（OpenAI 接口）",
            Self::OpenAiCompatible => "通用接口（OpenAI 兼容）",
            Self::DeepSeek => "DeepSeek",
            Self::Anthropic => "Claude（Anthropic 接口）",
            Self::Disabled => "关闭",
        }
    }

    pub fn default_base_url(self) -> Option<&'static str> {
        match self {
            Self::Ollama => Some(DEFAULT_OLLAMA_BASE_URL),
            Self::OpenAi => Some(DEFAULT_OPENAI_BASE_URL),
            Self::OpenAiCompatible => None,
            Self::DeepSeek => Some(DEFAULT_DEEPSEEK_BASE_URL),
            Self::Anthropic => Some(DEFAULT_ANTHROPIC_BASE_URL),
            Self::Disabled => None,
        }
    }

    pub fn requires_base_url(self) -> bool {
        matches!(self, Self::OpenAiCompatible)
    }

    pub fn requires_api_key(self) -> bool {
        matches!(self, Self::OpenAi | Self::DeepSeek | Self::Anthropic)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub kind: ProviderKind,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub api_key_account: Option<String>,
}

impl Default for ProviderConfig {
    fn default() -> Self {
        Self::disabled()
    }
}

impl ProviderConfig {
    pub fn disabled() -> Self {
        Self {
            kind: ProviderKind::Disabled,
            base_url: None,
            model: None,
            api_key_account: None,
        }
    }

    pub fn ollama(model: impl Into<String>) -> Self {
        Self {
            kind: ProviderKind::Ollama,
            base_url: None,
            model: Some(model.into()),
            api_key_account: None,
        }
    }

    pub fn openai_compatible(base_url: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            kind: ProviderKind::OpenAiCompatible,
            base_url: Some(base_url.into()),
            model: Some(model.into()),
            api_key_account: None,
        }
    }

    pub fn deepseek(model: impl Into<String>) -> Self {
        Self {
            kind: ProviderKind::DeepSeek,
            base_url: None,
            model: Some(model.into()),
            api_key_account: None,
        }
    }

    pub fn anthropic(model: impl Into<String>) -> Self {
        Self {
            kind: ProviderKind::Anthropic,
            base_url: None,
            model: Some(model.into()),
            api_key_account: None,
        }
    }

    pub fn openai(model: impl Into<String>) -> Self {
        Self {
            kind: ProviderKind::OpenAi,
            base_url: None,
            model: Some(model.into()),
            api_key_account: None,
        }
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = Some(base_url.into());
        self
    }

    pub fn with_api_key_account(mut self, account: impl Into<String>) -> Self {
        self.api_key_account = Some(account.into());
        self
    }

    pub fn effective_base_url(&self) -> Option<String> {
        self.base_url
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .or_else(|| self.kind.default_base_url().map(str::to_string))
    }

    pub fn effective_model(&self) -> Option<String> {
        self.model
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    }

    pub fn validate(&self) -> Result<ResolvedProvider, ProviderConfigError> {
        if self.kind == ProviderKind::Disabled {
            return Err(ProviderConfigError::Disabled);
        }
        let model = self
            .effective_model()
            .ok_or(ProviderConfigError::MissingModel)?;
        let base_url = self
            .effective_base_url()
            .ok_or(ProviderConfigError::MissingBaseUrl)?;
        Ok(ResolvedProvider {
            kind: self.kind,
            base_url,
            model,
            api_key_account: self
                .api_key_account
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderConfigError {
    Disabled,
    MissingModel,
    MissingBaseUrl,
}

impl std::fmt::Display for ProviderConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Disabled => f.write_str("AI 协作当前是关闭状态"),
            Self::MissingModel => f.write_str("尚未填写模型名称"),
            Self::MissingBaseUrl => f.write_str("通用接口（OpenAI 兼容）需要填写 Base URL"),
        }
    }
}

impl std::error::Error for ProviderConfigError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedProvider {
    pub kind: ProviderKind,
    pub base_url: String,
    pub model: String,
    pub api_key_account: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderIdentity {
    pub kind: ProviderKind,
    pub model: String,
}

impl ProviderIdentity {
    pub fn new(kind: ProviderKind, model: impl Into<String>) -> Self {
        Self {
            kind,
            model: model.into(),
        }
    }

    pub fn label(&self) -> String {
        if self.kind == ProviderKind::Disabled {
            return ProviderKind::Disabled.label_zh().to_string();
        }
        format!("{} / {}", self.kind.label_zh(), self.model)
    }
}

pub struct ConfiguredModel {
    identity: ProviderIdentity,
    transport: &'static str,
    model: Arc<dyn Model>,
}

impl std::fmt::Debug for ConfiguredModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfiguredModel")
            .field("identity", &self.identity)
            .field("transport", &self.transport)
            .finish()
    }
}

impl ConfiguredModel {
    pub fn new(identity: ProviderIdentity, transport: &'static str, model: Arc<dyn Model>) -> Self {
        Self {
            identity,
            transport,
            model,
        }
    }

    pub fn identity(&self) -> &ProviderIdentity {
        &self.identity
    }

    pub fn transport(&self) -> &'static str {
        self.transport
    }

    pub fn model(&self) -> Arc<dyn Model> {
        Arc::clone(&self.model)
    }

    pub async fn complete(&self, request: &ChatRequest) -> Result<ChatResponse, ModelError> {
        self.model.complete(request).await
    }

    pub async fn complete_stream(
        &self,
        request: &ChatRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> Result<ChatResponse, ModelError> {
        self.model.complete_stream(request, on_delta).await
    }
}

fn config_error(error: ProviderConfigError) -> ModelError {
    ModelError::NotConfigured(ModelNotConfigured::new(format!(
        "{error}；{PROVIDER_HINT_ZH}。"
    )))
}

fn secret_error(message: String) -> ModelError {
    ModelError::NotConfigured(ModelNotConfigured::new(format!(
        "{message}；{PROVIDER_HINT_ZH}。"
    )))
}

pub fn build_model(
    config: &ProviderConfig,
    secrets: &dyn SecretStore,
    client: &Client,
) -> Result<ConfiguredModel, ModelError> {
    if config.kind == ProviderKind::Disabled {
        return Ok(ConfiguredModel::new(
            ProviderIdentity::new(ProviderKind::Disabled, ""),
            "disabled",
            Arc::new(DisabledModel),
        ));
    }
    let resolved = config.validate().map_err(config_error)?;
    let api_key = match resolved.api_key_account.as_deref() {
        Some(account) => secrets
            .get_api_key(account)
            .map_err(|error| secret_error(error.message))?
            .filter(|value| !value.trim().is_empty()),
        None => None,
    };
    if resolved.kind.requires_api_key() && api_key.is_none() {
        return Err(secret_error(format!(
            "{} 需要 API Key，但系统钥匙串中没有找到对应条目",
            resolved.kind.label_zh()
        )));
    }
    let identity = ProviderIdentity::new(resolved.kind, resolved.model.clone());
    match resolved.kind {
        ProviderKind::Ollama => {
            let model = OllamaModel::new(resolved.base_url, resolved.model, client.clone())
                .with_api_key(api_key);
            Ok(ConfiguredModel::new(identity, "ollama", Arc::new(model)))
        }
        ProviderKind::OpenAi | ProviderKind::OpenAiCompatible | ProviderKind::DeepSeek => {
            let config =
                ModelConfig::from_optional_values(resolved.base_url, api_key, resolved.model)
                    .map_err(|error| {
                        ModelError::NotConfigured(ModelNotConfigured::from_config_error(&error))
                    })?;
            let model = OpenAICompatibleModel::with_client(config, client.clone());
            Ok(ConfiguredModel::new(
                identity,
                "openai_compatible",
                Arc::new(model),
            ))
        }
        ProviderKind::Anthropic => {
            let key = api_key.unwrap_or_default();
            let model = AnthropicModel::new(resolved.base_url, resolved.model, key, client.clone());
            Ok(ConfiguredModel::new(identity, "anthropic", Arc::new(model)))
        }
        ProviderKind::Disabled => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret::MemorySecretStore;

    fn client() -> Client {
        Client::new()
    }

    #[test]
    fn kind_parses_and_round_trips() {
        for kind in [
            ProviderKind::Ollama,
            ProviderKind::OpenAi,
            ProviderKind::OpenAiCompatible,
            ProviderKind::DeepSeek,
            ProviderKind::Anthropic,
            ProviderKind::Disabled,
        ] {
            assert_eq!(ProviderKind::parse(kind.code()), Some(kind));
        }
        assert_eq!(ProviderKind::parse("chatgpt"), Some(ProviderKind::OpenAi));
        assert_eq!(ProviderKind::parse("claude"), Some(ProviderKind::Anthropic));
        assert_eq!(
            ProviderKind::parse("openai_compatible"),
            Some(ProviderKind::OpenAiCompatible)
        );
        assert_eq!(ProviderKind::parse("off"), Some(ProviderKind::Disabled));
        assert_eq!(ProviderKind::parse("azure"), None);
    }

    #[test]
    fn defaults_fill_base_urls_per_provider() {
        assert_eq!(
            ProviderConfig::ollama("qwen2.5")
                .effective_base_url()
                .as_deref(),
            Some(DEFAULT_OLLAMA_BASE_URL)
        );
        assert_eq!(
            ProviderConfig::deepseek("deepseek-chat")
                .effective_base_url()
                .as_deref(),
            Some(DEFAULT_DEEPSEEK_BASE_URL)
        );
        assert_eq!(
            ProviderConfig::anthropic("claude-3-5-sonnet")
                .effective_base_url()
                .as_deref(),
            Some(DEFAULT_ANTHROPIC_BASE_URL)
        );
        assert_eq!(
            ProviderConfig::openai("gpt-4o-mini")
                .effective_base_url()
                .as_deref(),
            Some(DEFAULT_OPENAI_BASE_URL)
        );
        assert!(ProviderConfig::openai_compatible("", "m")
            .validate()
            .is_err());
    }

    #[test]
    fn openai_compatible_requires_base_url_but_accepts_override() {
        let config = ProviderConfig {
            kind: ProviderKind::OpenAiCompatible,
            base_url: Some("  http://127.0.0.1:1234/v1 ".to_string()),
            model: Some("local".to_string()),
            api_key_account: None,
        };
        let resolved = config.validate().unwrap();
        assert_eq!(resolved.base_url, "http://127.0.0.1:1234/v1");
        assert_eq!(resolved.model, "local");
        let missing = ProviderConfig {
            base_url: None,
            ..config
        };
        assert_eq!(
            missing.validate().unwrap_err(),
            ProviderConfigError::MissingBaseUrl
        );
    }

    #[test]
    fn disabled_config_builds_disabled_model() {
        let built = build_model(
            &ProviderConfig::disabled(),
            &MemorySecretStore::new(),
            &client(),
        )
        .unwrap();
        assert_eq!(built.transport(), "disabled");
        assert_eq!(built.identity().kind, ProviderKind::Disabled);
    }

    #[tokio::test]
    async fn disabled_model_fails_with_human_message_on_call() {
        let built = build_model(
            &ProviderConfig::disabled(),
            &MemorySecretStore::new(),
            &client(),
        )
        .unwrap();
        let error = built
            .complete(&ChatRequest::exchange("s", "u"))
            .await
            .unwrap_err();
        assert!(matches!(error, ModelError::Disabled(_)));
        assert!(error.to_string().contains("关闭"));
    }

    #[test]
    fn routes_each_kind_to_its_transport() {
        let secrets = MemorySecretStore::new();
        secrets.set_api_key("ai/deepseek", "sk-test").unwrap();
        secrets.set_api_key("ai/anthropic", "sk-ant-test").unwrap();
        let cases = [
            (ProviderConfig::ollama("qwen"), "ollama"),
            (
                ProviderConfig::openai_compatible("http://127.0.0.1:1234/v1", "local"),
                "openai_compatible",
            ),
            (
                ProviderConfig::deepseek("deepseek-chat").with_api_key_account("ai/deepseek"),
                "openai_compatible",
            ),
            (
                ProviderConfig::anthropic("claude").with_api_key_account("ai/anthropic"),
                "anthropic",
            ),
        ];
        for (config, expected) in cases {
            let built = build_model(&config, &secrets, &client()).unwrap();
            assert_eq!(built.transport(), expected);
            assert_eq!(built.identity().kind, config.kind);
        }
    }

    #[test]
    fn openai_chatgpt_requires_key_from_store() {
        let error = build_model(
            &ProviderConfig::openai("gpt-4o-mini"),
            &MemorySecretStore::new(),
            &client(),
        )
        .err()
        .unwrap();
        assert!(matches!(error, ModelError::NotConfigured(_)));
        assert!(error.to_string().contains("API Key"));
    }

    #[test]
    fn anthropic_without_key_is_rejected_before_network() {
        let error = build_model(
            &ProviderConfig::anthropic("claude"),
            &MemorySecretStore::new(),
            &client(),
        )
        .err()
        .unwrap();
        assert!(matches!(error, ModelError::NotConfigured(_)));
        assert!(error.to_string().contains("API Key"));
    }

    #[test]
    fn anthropic_reads_key_from_store() {
        let secrets = MemorySecretStore::with_key("ai/anthropic", "sk-ant-test");
        let built = build_model(
            &ProviderConfig::anthropic("claude").with_api_key_account("ai/anthropic"),
            &secrets,
            &client(),
        )
        .unwrap();
        assert_eq!(built.transport(), "anthropic");
    }

    #[test]
    fn openai_compatible_allows_local_servers_without_key() {
        let built = build_model(
            &ProviderConfig::openai_compatible("http://127.0.0.1:1234/v1", "local"),
            &MemorySecretStore::new(),
            &client(),
        )
        .unwrap();
        assert_eq!(built.transport(), "openai_compatible");
    }

    #[test]
    fn deepseek_requires_key_from_store() {
        let error = build_model(
            &ProviderConfig::deepseek("deepseek-chat"),
            &MemorySecretStore::new(),
            &client(),
        )
        .err()
        .unwrap();
        assert!(matches!(error, ModelError::NotConfigured(_)));
        assert!(error.to_string().contains("API Key"));
    }

    #[test]
    fn ollama_works_without_api_key() {
        let built = build_model(
            &ProviderConfig::ollama("qwen"),
            &MemorySecretStore::new(),
            &client(),
        )
        .unwrap();
        assert_eq!(built.transport(), "ollama");
    }
}
