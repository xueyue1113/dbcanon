use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::NotifyError;
use crate::policy::TriggerPolicy;
use crate::retry::RetryPolicy;
use crate::smtp::SmtpConfig;
use crate::webhook::{WebhookKind, WebhookTarget};

pub const CONFIG_FILE_NAME: &str = "notify.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NotifyConfig {
    #[serde(default)]
    pub smtp: Option<SmtpConfig>,
    #[serde(default)]
    pub webhooks: Vec<WebhookTarget>,
    #[serde(default)]
    pub policy: TriggerPolicy,
    #[serde(default)]
    pub retry: RetryPolicy,
}

fn reject_embedded_passwords(value: &Value) -> Result<(), NotifyError> {
    let Some(smtp) = value.get("smtp") else {
        return Ok(());
    };
    let Some(fields) = smtp.as_object() else {
        return Ok(());
    };
    for key in fields.keys() {
        let lowered = key.to_ascii_lowercase();
        if matches!(lowered.as_str(), "password" | "passwd" | "pwd" | "secret") {
            return Err(NotifyError::config(format!(
                "smtp.{key} must not be stored in the config file; keep the password in the system keyring and run `dbcanon patrol secret-set`"
            )));
        }
    }
    Ok(())
}

fn validate_webhook_kinds(value: &Value) -> Result<(), NotifyError> {
    let Some(list) = value.get("webhooks").and_then(Value::as_array) else {
        return Ok(());
    };
    for item in list {
        if let Some(kind) = item.get("kind").and_then(Value::as_str) {
            WebhookKind::parse(kind)?;
        }
    }
    Ok(())
}

impl NotifyConfig {
    pub fn parse(text: &str) -> Result<Self, NotifyError> {
        let value: Value = serde_json::from_str(text).map_err(|error| {
            NotifyError::config(format!("notify config is not valid JSON: {error}"))
        })?;
        reject_embedded_passwords(&value)?;
        validate_webhook_kinds(&value)?;
        let config: NotifyConfig = serde_json::from_value(value).map_err(|error| {
            NotifyError::config(format!("notify config has invalid fields: {error}"))
        })?;
        config.validate()?;
        Ok(config)
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, NotifyError> {
        let path = path.as_ref();
        let text = fs::read_to_string(path).map_err(|error| NotifyError::Io {
            path: path.display().to_string(),
            message: error.to_string(),
        })?;
        Self::parse(&text)
    }

    pub fn validate(&self) -> Result<(), NotifyError> {
        if let Some(smtp) = &self.smtp {
            smtp.validate()?;
        }
        for target in &self.webhooks {
            target.validate()?;
        }
        if self.smtp.is_none() && self.webhooks.is_empty() {
            return Err(NotifyError::config(
                "the config defines neither smtp nor webhooks, so nothing would be sent",
            ));
        }
        Ok(())
    }

    pub fn has_smtp(&self) -> bool {
        self.smtp.is_some()
    }

    pub fn webhook_count(&self) -> usize {
        self.webhooks.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r#"{
        "webhooks": [{"kind": "feishu", "url": "https://open.feishu.cn/hook/x"}]
    }"#;

    #[test]
    fn a_minimal_config_parses_and_keeps_defaults() {
        let config = NotifyConfig::parse(MINIMAL).unwrap();
        assert!(config.smtp.is_none());
        assert_eq!(config.webhook_count(), 1);
        assert!(config.policy.send_on_new_issues);
        assert!(!config.policy.send_on_first_run);
        assert_eq!(config.retry.attempts, 3);
    }

    #[test]
    fn passwords_inside_the_config_are_rejected_with_a_hint() {
        let text = r#"{
            "smtp": {
                "host": "smtp.example.com",
                "from": "a@example.com",
                "to": ["b@example.com"],
                "username": "a@example.com",
                "password": "hunter2"
            }
        }"#;
        let error = NotifyConfig::parse(text).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("secret-set"), "{message}");
    }

    #[test]
    fn a_config_without_any_channel_is_rejected() {
        let error = NotifyConfig::parse("{}").unwrap_err();
        assert!(
            error.to_string().contains("neither smtp nor webhooks"),
            "{error}"
        );
    }

    #[test]
    fn webhook_urls_must_be_http_or_https() {
        let error =
            NotifyConfig::parse(r#"{"webhooks":[{"kind":"slack","url":"hooks.slack.com/x"}]}"#)
                .unwrap_err();
        assert!(error.to_string().contains("http://"), "{error}");
    }

    #[test]
    fn unknown_webhook_kinds_are_reported() {
        let error = NotifyConfig::parse(
            r#"{"webhooks":[{"kind":"pigeon","url":"https://example.com/x"}]}"#,
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("unknown webhook kind"),
            "{error}"
        );
    }
}
