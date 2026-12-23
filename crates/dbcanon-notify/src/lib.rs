pub mod config;
pub mod dispatch;
pub mod error;
pub mod http;
pub mod message;
pub mod policy;
pub mod retry;
pub mod secret;
pub mod smtp;
pub mod webhook;

pub use config::NotifyConfig;
pub use dbcanon_types::changeset::DownstreamImpact;
pub use dispatch::{send_test, ChannelResult, DispatchReport, Dispatcher};
pub use error::NotifyError;
pub use http::{HttpResponse, HttpTransport, RustlsHttpClient};
pub use message::{render, render_test_message, MessageContext};
pub use policy::{NotificationDigest, TriggerDecision, TriggerPolicy};
pub use retry::RetryPolicy;
pub use secret::{
    KeyringSecretStore, MemorySecretStore, SecretRef, SecretStore, DEFAULT_SECRET_SERVICE,
};
pub use smtp::{LettreMailer, MailTransport, OutgoingMail, SmtpChannel, SmtpConfig, SmtpSecurity};
pub use webhook::{payload_for, WebhookChannel, WebhookKind, WebhookTarget};
