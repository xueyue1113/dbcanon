use std::time::Duration;

use lettre::message::{header::ContentType, Mailbox, Message};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{SmtpTransport, Transport};
use serde::{Deserialize, Serialize};

use crate::error::NotifyError;
use crate::retry::{retry_transient, RetryPolicy};
use crate::secret::{KeyringSecretStore, SecretRef, SecretStore};

pub const DEFAULT_SMTP_TIMEOUT_SECS: u64 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SmtpSecurity {
    #[default]
    Starttls,
    Tls,
    Plain,
}

impl SmtpSecurity {
    pub fn default_port(self) -> u16 {
        match self {
            Self::Starttls => 587,
            Self::Tls => 465,
            Self::Plain => 25,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starttls => "starttls",
            Self::Tls => "tls",
            Self::Plain => "plain",
        }
    }
}

fn default_timeout() -> u64 {
    DEFAULT_SMTP_TIMEOUT_SECS
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmtpConfig {
    pub host: String,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub security: SmtpSecurity,
    #[serde(default)]
    pub username: Option<String>,
    pub from: String,
    pub to: Vec<String>,
    #[serde(default)]
    pub password_ref: Option<SecretRef>,
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
}

impl SmtpConfig {
    pub fn effective_port(&self) -> u16 {
        self.port.unwrap_or_else(|| self.security.default_port())
    }

    pub fn effective_password_ref(&self) -> Option<SecretRef> {
        if let Some(reference) = &self.password_ref {
            return Some(reference.clone());
        }
        self.username
            .as_ref()
            .map(|username| SecretRef::new(crate::secret::DEFAULT_SECRET_SERVICE, username.clone()))
    }

    pub fn validate(&self) -> Result<(), NotifyError> {
        if self.host.trim().is_empty() {
            return Err(NotifyError::config("smtp.host is empty"));
        }
        if self.from.trim().is_empty() {
            return Err(NotifyError::config("smtp.from is empty"));
        }
        if self.to.is_empty() {
            return Err(NotifyError::config(
                "smtp.to is empty; add at least one recipient address",
            ));
        }
        for address in self.to.iter().chain([&self.from]) {
            address.parse::<Mailbox>().map_err(|error| {
                NotifyError::config(format!("smtp address {address} is not valid: {error}"))
            })?;
        }
        Ok(())
    }

    pub fn endpoint(&self) -> String {
        format!("{}:{}", self.host, self.effective_port())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingMail {
    pub from: String,
    pub to: Vec<String>,
    pub subject: String,
    pub text: String,
}

pub trait MailTransport {
    fn send(&self, mail: &OutgoingMail, password: Option<&str>) -> Result<(), NotifyError>;
}

#[derive(Debug, Clone)]
pub struct LettreMailer {
    pub config: SmtpConfig,
}

impl LettreMailer {
    pub fn new(config: SmtpConfig) -> Self {
        Self { config }
    }

    fn build_message(&self, mail: &OutgoingMail) -> Result<Message, NotifyError> {
        let from: Mailbox = mail.from.parse().map_err(|error| {
            NotifyError::config(format!("sender {} is invalid: {error}", mail.from))
        })?;
        let mut builder = Message::builder()
            .from(from)
            .subject(mail.subject.clone())
            .header(ContentType::TEXT_PLAIN);
        for address in &mail.to {
            let mailbox: Mailbox = address.parse().map_err(|error| {
                NotifyError::config(format!("recipient {address} is invalid: {error}"))
            })?;
            builder = builder.to(mailbox);
        }
        builder
            .body(mail.text.clone())
            .map_err(|error| NotifyError::permanent(format!("cannot build the mail body: {error}")))
    }
}

impl MailTransport for LettreMailer {
    fn send(&self, mail: &OutgoingMail, password: Option<&str>) -> Result<(), NotifyError> {
        let message = self.build_message(mail)?;
        let host = self.config.host.as_str();
        let builder = match self.config.security {
            SmtpSecurity::Tls => SmtpTransport::relay(host),
            SmtpSecurity::Starttls => SmtpTransport::starttls_relay(host),
            SmtpSecurity::Plain => Ok(SmtpTransport::builder_dangerous(host)),
        }
        .map_err(|error| {
            NotifyError::config(format!("cannot configure the SMTP relay {host}: {error}"))
        })?;
        let mut builder = builder
            .port(self.config.effective_port())
            .timeout(Some(Duration::from_secs(self.config.timeout_secs.max(1))));
        if let (Some(username), Some(password)) = (&self.config.username, password) {
            builder = builder.credentials(Credentials::new(username.clone(), password.to_string()));
        }
        let mailer = builder.build();
        mailer.send(&message).map(|_| ()).map_err(|error| {
            let detail = error.to_string();
            if error.is_transient() {
                NotifyError::transient(format!(
                    "SMTP server {} did not accept the message ({detail}); it will be retried",
                    self.config.endpoint()
                ))
            } else {
                NotifyError::permanent(format!(
                    "SMTP server {} rejected the message ({detail}); check the login, the sender and the recipients",
                    self.config.endpoint()
                ))
            }
        })
    }
}

pub struct SmtpChannel {
    config: SmtpConfig,
    secret_store: Box<dyn SecretStore + Send + Sync>,
    transport: Box<dyn MailTransport + Send + Sync>,
    retry: RetryPolicy,
}

impl SmtpChannel {
    pub fn new(
        config: SmtpConfig,
        secret_store: Box<dyn SecretStore + Send + Sync>,
        transport: Box<dyn MailTransport + Send + Sync>,
        retry: RetryPolicy,
    ) -> Result<Self, NotifyError> {
        config.validate()?;
        Ok(Self {
            config,
            secret_store,
            transport,
            retry,
        })
    }

    pub fn keyring(config: SmtpConfig, retry: RetryPolicy) -> Result<Self, NotifyError> {
        let transport = LettreMailer::new(config.clone());
        Self::new(
            config,
            Box::new(KeyringSecretStore),
            Box::new(transport),
            retry,
        )
    }

    pub fn endpoint(&self) -> String {
        self.config.endpoint()
    }

    pub fn send(&self, mail: &OutgoingMail) -> Result<(), NotifyError> {
        let mail = OutgoingMail {
            from: if mail.from.is_empty() {
                self.config.from.clone()
            } else {
                mail.from.clone()
            },
            to: if mail.to.is_empty() {
                self.config.to.clone()
            } else {
                mail.to.clone()
            },
            subject: mail.subject.clone(),
            text: mail.text.clone(),
        };
        let password = match self.config.effective_password_ref() {
            Some(reference) => Some(self.secret_store.get(&reference)?),
            None => None,
        };
        retry_transient(&self.retry, |_| {
            self.transport.send(&mail, password.as_deref())
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::secret::MemorySecretStore;

    #[derive(Default)]
    struct RecordingState {
        calls: Mutex<Vec<(OutgoingMail, Option<String>)>>,
    }

    struct RecordingTransport {
        failures: usize,
        state: Arc<RecordingState>,
    }

    impl RecordingTransport {
        fn new(failures: usize) -> (Self, Arc<RecordingState>) {
            let state = Arc::new(RecordingState::default());
            (
                Self {
                    failures,
                    state: Arc::clone(&state),
                },
                state,
            )
        }
    }

    impl MailTransport for RecordingTransport {
        fn send(&self, mail: &OutgoingMail, password: Option<&str>) -> Result<(), NotifyError> {
            let mut calls = self.state.calls.lock().unwrap();
            calls.push((mail.clone(), password.map(str::to_string)));
            if calls.len() <= self.failures {
                return Err(NotifyError::transient("connection reset by peer"));
            }
            Ok(())
        }
    }

    fn config() -> SmtpConfig {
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

    fn mail() -> OutgoingMail {
        OutgoingMail {
            from: String::new(),
            to: Vec::new(),
            subject: "巡查报告".to_string(),
            text: "body".to_string(),
        }
    }

    #[test]
    fn ports_follow_the_security_mode_and_defaults() {
        assert_eq!(config().effective_port(), 587);
        let mut tls = config();
        tls.security = SmtpSecurity::Tls;
        assert_eq!(tls.effective_port(), 465);
        tls.port = Some(2525);
        assert_eq!(tls.effective_port(), 2525);
        assert_eq!(config().effective_password_ref().unwrap().account, "robot");
    }

    #[test]
    fn invalid_recipients_are_reported_before_any_network_call() {
        let mut broken = config();
        broken.to = vec!["not-an-address".to_string()];
        let error = broken.validate().unwrap_err();
        assert!(matches!(error, NotifyError::Config { .. }), "{error}");
        let mut empty = config();
        empty.to.clear();
        assert!(empty.validate().is_err());
    }

    #[test]
    fn passwords_come_from_the_secret_store_and_fill_defaults() {
        let reference = SecretRef::new("dbcanon-notify", "robot");
        let store = MemorySecretStore::default().with(&reference, "hunter2");
        let (transport, state) = RecordingTransport::new(0);
        let channel = SmtpChannel::new(
            config(),
            Box::new(store),
            Box::new(transport),
            RetryPolicy::default(),
        )
        .unwrap();
        channel.send(&mail()).unwrap();
        let calls = state.calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0.from, "robot@example.com");
        assert_eq!(calls[0].0.to, vec!["ops@example.com".to_string()]);
        assert_eq!(calls[0].1.as_deref(), Some("hunter2"));
    }

    #[test]
    fn transient_failures_are_retried_three_times_by_default() {
        let reference = SecretRef::new("dbcanon-notify", "robot");
        let store = MemorySecretStore::default().with(&reference, "hunter2");
        let (transport, state) = RecordingTransport::new(2);
        let channel = SmtpChannel::new(
            config(),
            Box::new(store),
            Box::new(transport),
            RetryPolicy {
                attempts: 3,
                base_delay_ms: 0,
            },
        )
        .unwrap();
        channel.send(&mail()).unwrap();
        assert_eq!(state.calls.lock().unwrap().len(), 3);
    }

    #[test]
    fn a_missing_secret_is_reported_in_plain_words() {
        let (transport, _) = RecordingTransport::new(0);
        let channel = SmtpChannel::new(
            config(),
            Box::new(MemorySecretStore::default()),
            Box::new(transport),
            RetryPolicy::default(),
        )
        .unwrap();
        let error = channel.send(&mail()).unwrap_err();
        match error {
            NotifyError::Secret {
                service,
                account,
                message,
            } => {
                assert_eq!(service, "dbcanon-notify");
                assert_eq!(account, "robot");
                assert!(!message.is_empty(), "{message}");
            }
            other => panic!("unexpected error: {other}"),
        }
    }
}
