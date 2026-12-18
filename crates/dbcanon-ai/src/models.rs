use reqwest::Client;
use serde_json::Value;

use crate::chat::{ModelError, ModelNotConfigured};
use crate::provider::{ProviderConfig, ProviderKind};
use crate::secret::SecretStore;

pub fn openai_models_endpoint(base_url: &str) -> String {
    let base = base_url.trim_end_matches('/');
    if base.to_ascii_lowercase().ends_with("/models") {
        return base.to_string();
    }
    format!("{base}/models")
}

pub fn anthropic_models_endpoint(base_url: &str) -> String {
    let base = base_url.trim_end_matches('/');
    let lowered = base.to_ascii_lowercase();
    if lowered.ends_with("/v1/models") {
        return base.to_string();
    }
    if lowered.ends_with("/v1") {
        return format!("{base}/models");
    }
    format!("{base}/v1/models")
}

pub fn ollama_tags_endpoint(base_url: &str) -> String {
    let base = base_url.trim_end_matches('/');
    if base.to_ascii_lowercase().ends_with("/api/tags") {
        return base.to_string();
    }
    format!("{base}/api/tags")
}

pub fn parse_models_body(kind: ProviderKind, text: &str) -> Result<Vec<String>, ModelError> {
    let value: Value = serde_json::from_str(text)
        .map_err(|error| ModelError::Response(format!("模型列表解析失败：{error}")))?;
    let key = if kind == ProviderKind::Ollama {
        "models"
    } else {
        "data"
    };
    let field = if kind == ProviderKind::Ollama {
        "name"
    } else {
        "id"
    };
    let items = value
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| ModelError::Response(format!("模型列表响应缺少 {key} 数组")))?;
    let mut models = Vec::new();
    for item in items {
        let Some(name) = item.get(field).and_then(Value::as_str) else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() || models.iter().any(|existing: &String| existing == name) {
            continue;
        }
        models.push(name.to_string());
    }
    if models.is_empty() {
        return Err(ModelError::Response("模型列表为空".to_string()));
    }
    Ok(models)
}

pub async fn fetch_models(
    client: &Client,
    config: &ProviderConfig,
    secrets: &dyn SecretStore,
) -> Result<Vec<String>, ModelError> {
    if config.kind == ProviderKind::Disabled {
        return Err(ModelError::NotConfigured(ModelNotConfigured::new(
            "AI 接口当前是关闭状态，请先选择服务商",
        )));
    }
    let base = config
        .effective_base_url()
        .ok_or_else(|| ModelError::NotConfigured(ModelNotConfigured::new("尚未填写 Base URL")))?;
    let api_key = match config.api_key_account.as_deref() {
        Some(account) => secrets
            .get_api_key(account)
            .ok()
            .flatten()
            .filter(|value| !value.trim().is_empty()),
        None => None,
    };
    if config.kind.requires_api_key() && api_key.is_none() {
        return Err(ModelError::NotConfigured(ModelNotConfigured::new(
            "尚未保存 API Key，请先填写并测试连接",
        )));
    }
    let endpoint = match config.kind {
        ProviderKind::Ollama => ollama_tags_endpoint(&base),
        ProviderKind::Anthropic => anthropic_models_endpoint(&base),
        _ => openai_models_endpoint(&base),
    };
    let mut builder = client.get(&endpoint);
    match config.kind {
        ProviderKind::Ollama => {}
        ProviderKind::Anthropic => {
            if let Some(key) = api_key.as_deref() {
                builder = builder.header("x-api-key", key);
            }
            builder = builder.header("anthropic-version", "2023-06-01");
        }
        _ => {
            if let Some(key) = api_key.as_deref() {
                builder = builder.bearer_auth(key);
            }
        }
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
            crate::openai_compatible::redact_text(&text)
        )));
    }
    parse_models_body(config.kind, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_append_models_once() {
        assert_eq!(
            openai_models_endpoint("https://api.openai.com/v1/"),
            "https://api.openai.com/v1/models"
        );
        assert_eq!(
            openai_models_endpoint("https://api.openai.com/v1/models"),
            "https://api.openai.com/v1/models"
        );
        assert_eq!(
            anthropic_models_endpoint("https://api.anthropic.com"),
            "https://api.anthropic.com/v1/models"
        );
        assert_eq!(
            ollama_tags_endpoint("http://127.0.0.1:11434"),
            "http://127.0.0.1:11434/api/tags"
        );
    }

    #[test]
    fn parses_provider_model_lists() {
        let openai = r#"{"data":[{"id":"gpt-4o-mini"},{"id":"gpt-4o"},{"id":"gpt-4o-mini"}]}"#;
        assert_eq!(
            parse_models_body(ProviderKind::OpenAi, openai).unwrap(),
            vec!["gpt-4o-mini", "gpt-4o"]
        );
        let anthropic = r#"{"data":[{"id":"claude-sonnet-4-5"}]}"#;
        assert_eq!(
            parse_models_body(ProviderKind::Anthropic, anthropic).unwrap(),
            vec!["claude-sonnet-4-5"]
        );
        let ollama = r#"{"models":[{"name":"qwen2.5"}]}"#;
        assert_eq!(
            parse_models_body(ProviderKind::Ollama, ollama).unwrap(),
            vec!["qwen2.5"]
        );
    }

    #[test]
    fn rejects_empty_or_broken_model_lists() {
        assert!(parse_models_body(ProviderKind::OpenAi, r#"{"data":[]}"#).is_err());
        assert!(parse_models_body(ProviderKind::OpenAi, "not json").is_err());
    }
}
