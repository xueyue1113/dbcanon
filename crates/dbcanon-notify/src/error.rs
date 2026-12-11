use thiserror::Error;

#[derive(Debug, Error)]
pub enum NotifyError {
    #[error("{message}")]
    Permanent { message: String },
    #[error("{message}")]
    Transient { message: String },
    #[error("notification configuration is not usable: {message}")]
    Config { message: String },
    #[error("cannot access {path}: {message}")]
    Io { path: String, message: String },
    #[error("cannot read the secret {service}/{account} from the system keyring: {message}")]
    Secret {
        service: String,
        account: String,
        message: String,
    },
}

impl NotifyError {
    pub fn permanent(message: impl Into<String>) -> Self {
        Self::Permanent {
            message: message.into(),
        }
    }

    pub fn transient(message: impl Into<String>) -> Self {
        Self::Transient {
            message: message.into(),
        }
    }

    pub fn config(message: impl Into<String>) -> Self {
        Self::Config {
            message: message.into(),
        }
    }

    pub fn is_transient(&self) -> bool {
        matches!(self, Self::Transient { .. })
    }
}
