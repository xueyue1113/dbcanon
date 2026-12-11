use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::NotifyError;
use crate::http::{HttpResponse, HttpTransport};
use crate::retry::{retry_transient, RetryPolicy};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WebhookKind {
    Feishu,
    Dingtalk,
    Wecom,
    Slack,
    Generic,
}

impl WebhookKind {
    pub fn parse(value: &str) -> Result<Self, NotifyError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "feishu" | "lark" => Ok(Self::Feishu),
            "dingtalk" | "dingding" => Ok(Self::Dingtalk),
            "wecom" | "wechat-work" | "qywx" => Ok(Self::Wecom),
            "slack" => Ok(Self::Slack),
            "generic" | "custom" => Ok(Self::Generic),
            other => Err(NotifyError::config(format!(
                "unknown webhook kind {other}; use feishu, dingtalk, wecom, slack or generic"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Feishu => "feishu",
            Self::Dingtalk => "dingtalk",
            Self::Wecom => "wecom",
            Self::Slack => "slack",
            Self::Generic => "generic",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebhookTarget {
    pub kind: WebhookKind,
    pub url: String,
    #[serde(default)]
    pub name: Option<String>,
}

impl WebhookTarget {
    pub fn label(&self) -> String {
        match &self.name {
            Some(name) if !name.trim().is_empty() => format!("{} ({})", name, self.kind.as_str()),
            _ => self.kind.as_str().to_string(),
        }
    }

    pub fn validate(&self) -> Result<(), NotifyError> {
        if !(self.url.starts_with("https://") || self.url.starts_with("http://")) {
            return Err(NotifyError::config(format!(
                "webhook URL must start with http:// or https://: {}",
                self.url
            )));
        }
        Ok(())
    }
}

pub fn payload_for(kind: WebhookKind, title: &str, text: &str) -> Value {
    match kind {
        WebhookKind::Feishu => json!({
            "msg_type": "text",
            "content": { "text": format!("{title}\n{text}") }
        }),
        WebhookKind::Dingtalk => json!({
            "msgtype": "markdown",
            "markdown": {
                "title": title,
                "text": format!("### {title}\n\n{text}")
            }
        }),
        WebhookKind::Wecom => json!({
            "msgtype": "markdown",
            "markdown": { "content": format!("### {title}\n\n{text}") }
        }),
        WebhookKind::Slack => json!({
            "text": format!("*{title}*\n{text}")
        }),
        WebhookKind::Generic => json!({
            "source": "dbcanon",
            "title": title,
            "text": text
        }),
    }
}

fn snippet(body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return "empty response body".to_string();
    }
    let mut text: String = trimmed.chars().take(200).collect();
    if trimmed.chars().count() > 200 {
        text.push_str("...");
    }
    text
}

fn semantic_error(kind: WebhookKind, response: &HttpResponse) -> Option<NotifyError> {
    if !(200..300).contains(&response.status) {
        let message = format!(
            "webhook {} returned HTTP {}: {}",
            kind.as_str(),
            response.status,
            snippet(&response.body)
        );
        return Some(if response.status >= 500 {
            NotifyError::transient(message)
        } else {
            NotifyError::permanent(message)
        });
    }
    if matches!(
        kind,
        WebhookKind::Feishu | WebhookKind::Dingtalk | WebhookKind::Wecom
    ) {
        let parsed: Value = serde_json::from_str(&response.body).ok()?;
        let code = parsed
            .get("code")
            .or_else(|| parsed.get("errcode"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        if code != 0 {
            let detail = parsed
                .get("msg")
                .or_else(|| parsed.get("errmsg"))
                .and_then(Value::as_str)
                .unwrap_or("no reason given");
            return Some(NotifyError::permanent(format!(
                "webhook {} rejected the message with code {code}: {detail}",
                kind.as_str()
            )));
        }
    }
    None
}

pub struct WebhookChannel {
    target: WebhookTarget,
    transport: Box<dyn HttpTransport + Send + Sync>,
    retry: RetryPolicy,
}

impl WebhookChannel {
    pub fn new(
        target: WebhookTarget,
        transport: Box<dyn HttpTransport + Send + Sync>,
        retry: RetryPolicy,
    ) -> Result<Self, NotifyError> {
        target.validate()?;
        Ok(Self {
            target,
            transport,
            retry,
        })
    }

    pub fn label(&self) -> String {
        self.target.label()
    }

    pub fn send(&self, title: &str, text: &str) -> Result<(), NotifyError> {
        let payload = payload_for(self.target.kind, title, text);
        let body = serde_json::to_string(&payload).map_err(|error| {
            NotifyError::permanent(format!("cannot serialize the webhook payload: {error}"))
        })?;
        retry_transient(&self.retry, |_| {
            let response = self.transport.post_json(&self.target.url, &body)?;
            match semantic_error(self.target.kind, &response) {
                Some(error) => Err(error),
                None => Ok(()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Default)]
    struct FakeState {
        responses: Mutex<VecDeque<HttpResponse>>,
        bodies: Mutex<Vec<String>>,
    }

    #[derive(Clone, Default)]
    struct FakeTransport {
        state: Arc<FakeState>,
    }

    impl FakeTransport {
        fn with_responses(responses: Vec<HttpResponse>) -> Self {
            let transport = Self::default();
            transport.state.responses.lock().unwrap().extend(responses);
            transport
        }

        fn bodies(&self) -> Vec<String> {
            self.state.bodies.lock().unwrap().clone()
        }
    }

    impl HttpTransport for FakeTransport {
        fn post_json(&self, _url: &str, body: &str) -> Result<HttpResponse, NotifyError> {
            self.state.bodies.lock().unwrap().push(body.to_string());
            let mut responses = self.state.responses.lock().unwrap();
            if responses.is_empty() {
                return Ok(HttpResponse {
                    status: 200,
                    body: String::new(),
                });
            }
            Ok(responses.pop_front().unwrap())
        }
    }

    fn channel(kind: WebhookKind, transport: FakeTransport) -> WebhookChannel {
        WebhookChannel::new(
            WebhookTarget {
                kind,
                url: "https://example.com/hook".to_string(),
                name: Some("ops".to_string()),
            },
            Box::new(transport),
            RetryPolicy {
                attempts: 3,
                base_delay_ms: 0,
            },
        )
        .unwrap()
    }

    #[test]
    fn payloads_match_each_chat_provider() {
        let feishu = payload_for(WebhookKind::Feishu, "T", "B");
        assert_eq!(feishu["msg_type"], "text");
        assert_eq!(feishu["content"]["text"], "T\nB");

        let dingtalk = payload_for(WebhookKind::Dingtalk, "T", "B");
        assert_eq!(dingtalk["msgtype"], "markdown");
        assert_eq!(dingtalk["markdown"]["title"], "T");
        assert!(dingtalk["markdown"]["text"]
            .as_str()
            .unwrap()
            .contains("### T"));

        let wecom = payload_for(WebhookKind::Wecom, "T", "B");
        assert_eq!(wecom["msgtype"], "markdown");
        assert!(wecom["markdown"]["content"].as_str().unwrap().contains("B"));

        let slack = payload_for(WebhookKind::Slack, "T", "B");
        assert_eq!(slack["text"], "*T*\nB");

        let generic = payload_for(WebhookKind::Generic, "T", "B");
        assert_eq!(generic["source"], "dbcanon");
        assert_eq!(generic["title"], "T");
        assert_eq!(generic["text"], "B");
    }

    #[test]
    fn kinds_parse_from_names_and_reject_unknown_values() {
        assert_eq!(WebhookKind::parse("Lark").unwrap(), WebhookKind::Feishu);
        assert_eq!(
            WebhookKind::parse("wechat-work").unwrap(),
            WebhookKind::Wecom
        );
        assert_eq!(WebhookKind::parse("custom").unwrap(), WebhookKind::Generic);
        assert!(WebhookKind::parse("carrier-pigeon").is_err());
    }

    #[test]
    fn provider_level_errors_are_permanent_and_expose_the_reason() {
        let transport = FakeTransport::with_responses(vec![HttpResponse {
            status: 200,
            body: r#"{"code":19001,"msg":"param invalid"}"#.to_string(),
        }]);
        let error = channel(WebhookKind::Dingtalk, transport)
            .send("T", "B")
            .unwrap_err();
        match error {
            NotifyError::Permanent { message } => {
                assert!(message.contains("19001"), "{message}");
                assert!(message.contains("param invalid"), "{message}");
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn server_errors_are_retried_and_client_errors_are_not() {
        let transport = FakeTransport::with_responses(vec![
            HttpResponse {
                status: 503,
                body: "busy".to_string(),
            },
            HttpResponse {
                status: 200,
                body: "{}".to_string(),
            },
        ]);
        channel(WebhookKind::Feishu, transport)
            .send("T", "B")
            .unwrap();

        let transport = FakeTransport::with_responses(vec![HttpResponse {
            status: 400,
            body: "bad request".to_string(),
        }]);
        let error = channel(WebhookKind::Feishu, transport)
            .send("T", "B")
            .unwrap_err();
        assert!(matches!(error, NotifyError::Permanent { .. }), "{error}");
    }

    #[test]
    fn the_request_body_is_the_provider_payload() {
        let transport = FakeTransport::default();
        let mirror = transport.clone();
        let channel = channel(WebhookKind::Slack, transport);
        channel.send("T", "B").unwrap();
        let sent = mirror.bodies();
        assert_eq!(sent.len(), 1);
        let parsed: Value = serde_json::from_str(&sent[0]).unwrap();
        assert_eq!(parsed["text"], "*T*\nB");
    }
}
