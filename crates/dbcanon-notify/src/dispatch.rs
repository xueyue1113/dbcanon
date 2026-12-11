use dbcanon_types::ExportLang;

use crate::config::NotifyConfig;
use crate::error::NotifyError;
use crate::http::RustlsHttpClient;
use crate::message::render_test_message;
use crate::smtp::{OutgoingMail, SmtpChannel};
use crate::webhook::WebhookChannel;

#[derive(Debug)]
pub struct ChannelResult {
    pub channel: String,
    pub outcome: Result<(), NotifyError>,
}

impl ChannelResult {
    pub fn is_ok(&self) -> bool {
        self.outcome.is_ok()
    }

    pub fn describe(&self) -> String {
        match &self.outcome {
            Ok(()) => format!("{}: sent", self.channel),
            Err(error) => format!("{}: failed ({error})", self.channel),
        }
    }
}

#[derive(Debug, Default)]
pub struct DispatchReport {
    pub results: Vec<ChannelResult>,
}

impl DispatchReport {
    pub fn from_results(results: Vec<ChannelResult>) -> Self {
        Self { results }
    }

    pub fn all_ok(&self) -> bool {
        self.results.iter().all(ChannelResult::is_ok)
    }

    pub fn describe(&self) -> String {
        if self.results.is_empty() {
            return "no notification channel was configured".to_string();
        }
        self.results
            .iter()
            .map(ChannelResult::describe)
            .collect::<Vec<String>>()
            .join("; ")
    }

    pub fn failures(&self) -> Vec<String> {
        self.results
            .iter()
            .filter(|result| !result.is_ok())
            .map(ChannelResult::describe)
            .collect()
    }
}

pub struct Dispatcher {
    smtp: Option<SmtpChannel>,
    webhooks: Vec<WebhookChannel>,
}

impl Dispatcher {
    pub fn new(smtp: Option<SmtpChannel>, webhooks: Vec<WebhookChannel>) -> Self {
        Self { smtp, webhooks }
    }

    pub fn from_config(config: &NotifyConfig) -> Result<Self, NotifyError> {
        config.validate()?;
        let smtp = match &config.smtp {
            Some(smtp) => Some(SmtpChannel::keyring(smtp.clone(), config.retry)?),
            None => None,
        };
        let mut webhooks = Vec::new();
        for target in &config.webhooks {
            webhooks.push(WebhookChannel::new(
                target.clone(),
                Box::new(RustlsHttpClient::default()),
                config.retry,
            )?);
        }
        Ok(Self { smtp, webhooks })
    }

    pub fn is_empty(&self) -> bool {
        self.smtp.is_none() && self.webhooks.is_empty()
    }

    pub fn send(&self, title: &str, text: &str) -> DispatchReport {
        let mut results = Vec::new();
        if let Some(smtp) = &self.smtp {
            let mail = OutgoingMail {
                from: String::new(),
                to: Vec::new(),
                subject: title.to_string(),
                text: text.to_string(),
            };
            results.push(ChannelResult {
                channel: format!("smtp {}", smtp.endpoint()),
                outcome: smtp.send(&mail),
            });
        }
        for webhook in &self.webhooks {
            results.push(ChannelResult {
                channel: format!("webhook {}", webhook.label()),
                outcome: webhook.send(title, text),
            });
        }
        DispatchReport::from_results(results)
    }
}

pub fn send_test(config: &NotifyConfig, lang: ExportLang) -> Result<DispatchReport, NotifyError> {
    let dispatcher = Dispatcher::from_config(config)?;
    let (title, text) = render_test_message(lang);
    Ok(dispatcher.send(&title, &text))
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::http::HttpTransport;
    use crate::retry::RetryPolicy;
    use crate::secret::MemorySecretStore;
    use crate::smtp::{MailTransport, SmtpConfig, SmtpSecurity};
    use crate::webhook::{WebhookKind, WebhookTarget};

    struct OkMail;

    impl MailTransport for OkMail {
        fn send(&self, _mail: &OutgoingMail, _password: Option<&str>) -> Result<(), NotifyError> {
            Ok(())
        }
    }

    struct FailingMail;

    impl MailTransport for FailingMail {
        fn send(&self, _mail: &OutgoingMail, _password: Option<&str>) -> Result<(), NotifyError> {
            Err(NotifyError::permanent("mailbox unavailable"))
        }
    }

    struct OkHttp;

    impl HttpTransport for OkHttp {
        fn post_json(
            &self,
            _url: &str,
            _body: &str,
        ) -> Result<crate::http::HttpResponse, NotifyError> {
            Ok(crate::http::HttpResponse {
                status: 200,
                body: String::new(),
            })
        }
    }

    fn smtp_config() -> SmtpConfig {
        SmtpConfig {
            host: "smtp.example.com".to_string(),
            port: None,
            security: SmtpSecurity::Starttls,
            username: Some("robot".to_string()),
            from: "robot@example.com".to_string(),
            to: vec!["ops@example.com".to_string()],
            password_ref: None,
            timeout_secs: 5,
        }
    }

    fn target() -> WebhookTarget {
        WebhookTarget {
            kind: WebhookKind::Generic,
            url: "https://example.com/hook".to_string(),
            name: None,
        }
    }

    #[test]
    fn every_channel_reports_its_own_outcome() {
        let store = MemorySecretStore::default().with(
            &crate::secret::SecretRef::new("dbcanon-notify", "robot"),
            "hunter2",
        );
        let smtp = SmtpChannel::new(
            smtp_config(),
            Box::new(store),
            Box::new(FailingMail),
            RetryPolicy::default(),
        )
        .unwrap();
        let webhook =
            WebhookChannel::new(target(), Box::new(OkHttp), RetryPolicy::default()).unwrap();
        let dispatcher = Dispatcher::new(Some(smtp), vec![webhook]);
        let report = dispatcher.send("title", "body");
        assert_eq!(report.results.len(), 2);
        assert!(!report.all_ok());
        assert_eq!(report.failures().len(), 1);
        assert!(report.describe().contains("mailbox unavailable"));
        assert!(report.describe().contains("webhook generic: sent"));
    }

    #[test]
    fn an_empty_dispatcher_explains_that_nothing_is_configured() {
        let report = Dispatcher::new(None, Vec::new()).send("t", "b");
        assert_eq!(report.describe(), "no notification channel was configured");
        assert!(report.all_ok());
    }

    #[test]
    fn the_test_channel_uses_the_configured_webhook() {
        let config = NotifyConfig::parse(
            r#"{"webhooks":[{"kind":"slack","url":"http://127.0.0.1:9/hook"}]}"#,
        )
        .unwrap();
        let (title, _) = render_test_message(ExportLang::Zh);
        assert_eq!(title, "dbcanon 通知测试");
        let dispatcher = Dispatcher::from_config(&config).unwrap();
        assert!(!dispatcher.is_empty());
    }

    #[test]
    fn ok_mail_transport_is_reported_as_sent() {
        let store = MemorySecretStore::default().with(
            &crate::secret::SecretRef::new("dbcanon-notify", "robot"),
            "hunter2",
        );
        let smtp = SmtpChannel::new(
            smtp_config(),
            Box::new(store),
            Box::new(OkMail),
            RetryPolicy::default(),
        )
        .unwrap();
        let report = Dispatcher::new(Some(smtp), Vec::new()).send("t", "b");
        assert!(report.all_ok());
    }
}
