use std::env;
use std::fmt;

use dbcanon_types::{ConnectionConfig, ConnectionTarget, DbCanonError};

pub const CLICKHOUSE_HTTP_PORT: u16 = 8123;
pub const CLICKHOUSE_HTTPS_PORT: u16 = 8443;
pub const PASSWORD_ENV: &str = "DBCANON_CLICKHOUSE_PASSWORD";
pub const SSL_MODE_ENV: &str = "DBCANON_CLICKHOUSE_SSL_MODE";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClickHouseSslMode {
    Disabled,
    #[default]
    Preferred,
    Required,
    VerifyCa,
    VerifyIdentity,
}

impl ClickHouseSslMode {
    pub fn parse(value: &str) -> Result<Self, DbCanonError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "disabled" | "disable" | "off" => Ok(Self::Disabled),
            "preferred" | "prefer" | "" => Ok(Self::Preferred),
            "required" | "require" | "on" => Ok(Self::Required),
            "verify_ca" | "verify-ca" => Ok(Self::VerifyCa),
            "verify_identity" | "verify-identity" => Ok(Self::VerifyIdentity),
            other => Err(DbCanonError::InvalidInput(format!(
                "unsupported {SSL_MODE_ENV} value: {other}; expected disabled, preferred, required, verify_ca or verify_identity"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::Preferred => "preferred",
            Self::Required => "required",
            Self::VerifyCa => "verify_ca",
            Self::VerifyIdentity => "verify_identity",
        }
    }

    pub fn uses_https(self, port: u16) -> bool {
        match self {
            Self::Disabled => false,
            Self::Preferred => port == CLICKHOUSE_HTTPS_PORT || port == 443,
            Self::Required | Self::VerifyCa | Self::VerifyIdentity => true,
        }
    }
}

#[derive(Clone)]
pub struct ClickHouseConnectSettings {
    host: String,
    port: u16,
    database: String,
    username: String,
    password: String,
    ssl_mode: ClickHouseSslMode,
}

impl ClickHouseConnectSettings {
    pub fn new(
        host: &str,
        port: u16,
        database: &str,
        username: &str,
        password: &str,
    ) -> Result<Self, DbCanonError> {
        Ok(Self {
            host: required_text(Some(host), "clickhouse host")?,
            port: validate_port(port)?,
            database: required_text(Some(database), "clickhouse database")?,
            username: required_text(Some(username), "clickhouse username")?,
            password: password.to_string(),
            ssl_mode: ClickHouseSslMode::default(),
        })
    }

    pub fn from_target(target: &ConnectionTarget) -> Result<Self, DbCanonError> {
        Self::from_target_with_password(target, None)
    }

    pub fn from_target_with_password(
        target: &ConnectionTarget,
        password: Option<&str>,
    ) -> Result<Self, DbCanonError> {
        let config = &target.config;
        let host = required_text(config.host.as_deref(), "clickhouse host")?;
        let database = config
            .database
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("default")
            .to_string();
        let username = config
            .username
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("default")
            .to_string();
        let port = resolve_port(config)?;
        let password = match password {
            Some(value) => value.to_string(),
            None => env_value(PASSWORD_ENV).unwrap_or_default(),
        };
        let ssl_mode = match env_value(SSL_MODE_ENV) {
            Some(value) => ClickHouseSslMode::parse(&value)?,
            None => ClickHouseSslMode::default(),
        };
        Ok(Self {
            host,
            port,
            database,
            username,
            password,
            ssl_mode,
        })
    }

    pub fn with_ssl_mode(mut self, ssl_mode: ClickHouseSslMode) -> Self {
        self.ssl_mode = ssl_mode;
        self
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn database(&self) -> &str {
        &self.database
    }

    pub fn username(&self) -> &str {
        &self.username
    }

    pub fn password(&self) -> &str {
        &self.password
    }

    pub fn ssl_mode(&self) -> ClickHouseSslMode {
        self.ssl_mode
    }

    pub fn scheme(&self) -> &'static str {
        if self.ssl_mode.uses_https(self.port) {
            "https"
        } else {
            "http"
        }
    }

    pub fn endpoint(&self) -> String {
        let formatted_host = if self.host.contains(':') && !self.host.starts_with('[') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        format!("{formatted_host}:{}", self.port)
    }

    pub fn base_url(&self) -> String {
        format!("{}://{}/", self.scheme(), self.endpoint())
    }

    pub fn describe(&self) -> String {
        format!(
            "{}://{}@{}/{} (ssl={})",
            self.scheme(),
            self.username,
            self.endpoint(),
            self.database,
            self.ssl_mode.as_str()
        )
    }

    pub fn redact(&self, message: &str) -> String {
        if self.password.is_empty() {
            return message.to_string();
        }
        message.replace(&self.password, "***")
    }
}

impl fmt::Debug for ClickHouseConnectSettings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ClickHouseConnectSettings")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("database", &self.database)
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .field("ssl_mode", &self.ssl_mode)
            .finish()
    }
}

fn required_text(value: Option<&str>, label: &str) -> Result<String, DbCanonError> {
    let text = value.unwrap_or_default().trim();
    if text.is_empty() {
        return Err(DbCanonError::InvalidInput(format!("{label} is required")));
    }
    if text.chars().any(|ch| ch == '\0' || ch.is_control()) {
        return Err(DbCanonError::InvalidInput(format!(
            "{label} contains control characters"
        )));
    }
    Ok(text.to_string())
}

fn validate_port(port: u16) -> Result<u16, DbCanonError> {
    if port == 0 {
        return Err(DbCanonError::InvalidInput(
            "clickhouse port must be between 1 and 65535".to_string(),
        ));
    }
    Ok(port)
}

fn resolve_port(config: &ConnectionConfig) -> Result<u16, DbCanonError> {
    match config.port {
        Some(port) => validate_port(port),
        None => Ok(CLICKHOUSE_HTTP_PORT),
    }
}

fn env_value(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use dbcanon_types::DriverKind;

    use super::*;

    fn target(host: Option<&str>, port: Option<u16>) -> ConnectionTarget {
        ConnectionTarget {
            config: ConnectionConfig {
                name: "ch-analytics".to_string(),
                db_type: DriverKind::ClickHouse,
                database: Some("analytics".to_string()),
                host: host.map(str::to_string),
                port,
                username: Some("reader".to_string()),
            },
        }
    }

    #[test]
    fn defaults_to_http_port_8123_and_auto_switches_https_on_8443() {
        let http = ClickHouseConnectSettings::from_target_with_password(
            &target(Some("ch.internal"), None),
            Some("secret"),
        )
        .unwrap();
        assert_eq!(http.port(), CLICKHOUSE_HTTP_PORT);
        assert_eq!(http.base_url(), "http://ch.internal:8123/");

        let https = ClickHouseConnectSettings::from_target_with_password(
            &target(Some("cloud.clickhouse.com"), Some(CLICKHOUSE_HTTPS_PORT)),
            Some("secret"),
        )
        .unwrap();
        assert_eq!(https.base_url(), "https://cloud.clickhouse.com:8443/");
    }

    #[test]
    fn formats_ipv6_hosts_with_brackets_and_redacts_secrets() {
        let settings =
            ClickHouseConnectSettings::new("::1", 8123, "analytics", "reader", "top-secret-42")
                .unwrap()
                .with_ssl_mode(ClickHouseSslMode::Required);
        assert_eq!(settings.base_url(), "https://[::1]:8123/");
        assert!(!format!("{settings:?}").contains("top-secret-42"));
        assert_eq!(
            settings.redact("auth failed for top-secret-42 on node"),
            "auth failed for *** on node"
        );
    }

    #[test]
    fn rejects_blank_host_or_zero_port() {
        assert!(ClickHouseConnectSettings::new("", 8123, "analytics", "reader", "").is_err());
        assert!(ClickHouseConnectSettings::new("localhost", 0, "analytics", "reader", "").is_err());
    }
}
