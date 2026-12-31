use std::env;
use std::fmt;

use dbcanon_types::{ConnectionConfig, ConnectionTarget, DbCanonError};
use sqlx::mysql::{MySqlConnectOptions, MySqlSslMode};

pub const STARROCKS_FE_PORT: u16 = 9030;
pub const PASSWORD_ENV: &str = "DBCANON_STARROCKS_PASSWORD";
pub const SSL_MODE_ENV: &str = "DBCANON_STARROCKS_SSL_MODE";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StarRocksSslMode {
    Disabled,
    #[default]
    Preferred,
    Required,
    VerifyCa,
    VerifyIdentity,
}

impl StarRocksSslMode {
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

    fn to_sqlx(self) -> MySqlSslMode {
        match self {
            Self::Disabled => MySqlSslMode::Disabled,
            Self::Preferred => MySqlSslMode::Preferred,
            Self::Required => MySqlSslMode::Required,
            Self::VerifyCa => MySqlSslMode::VerifyCa,
            Self::VerifyIdentity => MySqlSslMode::VerifyIdentity,
        }
    }
}

#[derive(Clone)]
pub struct StarRocksConnectSettings {
    host: String,
    port: u16,
    database: String,
    username: String,
    password: String,
    ssl_mode: StarRocksSslMode,
}

impl StarRocksConnectSettings {
    pub fn new(
        host: &str,
        port: u16,
        database: &str,
        username: &str,
        password: &str,
    ) -> Result<Self, DbCanonError> {
        Ok(Self {
            host: required_text(Some(host), "starrocks host")?,
            port: validate_port(port)?,
            database: required_text(Some(database), "starrocks database")?,
            username: required_text(Some(username), "starrocks username")?,
            password: password.to_string(),
            ssl_mode: StarRocksSslMode::default(),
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
        let host = required_text(config.host.as_deref(), "starrocks host")?;
        let database = required_text(config.database.as_deref(), "starrocks database")?;
        let username = required_text(config.username.as_deref(), "starrocks username")?;
        let port = resolve_port(config)?;
        let password = match password {
            Some(value) => value.to_string(),
            None => password_from_env()?,
        };
        let ssl_mode = match env_value(SSL_MODE_ENV) {
            Some(value) => StarRocksSslMode::parse(&value)?,
            None => StarRocksSslMode::default(),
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

    pub fn with_ssl_mode(mut self, ssl_mode: StarRocksSslMode) -> Self {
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

    pub fn ssl_mode(&self) -> StarRocksSslMode {
        self.ssl_mode
    }

    pub fn endpoint(&self) -> String {
        format!("{}:{}/{}", self.host, self.port, self.database)
    }

    pub fn describe(&self) -> String {
        format!(
            "starrocks endpoint {} as user {} with ssl_mode {}",
            self.endpoint(),
            self.username,
            self.ssl_mode.as_str()
        )
    }

    pub fn redact(&self, text: &str) -> String {
        if self.password.is_empty() {
            return text.to_string();
        }
        text.replace(self.password.as_str(), "***")
    }

    pub fn connect_options(&self) -> MySqlConnectOptions {
        MySqlConnectOptions::new()
            .host(self.host.as_str())
            .port(self.port)
            .username(self.username.as_str())
            .password(self.password.as_str())
            .database(self.database.as_str())
            .ssl_mode(self.ssl_mode.to_sqlx())
            .pipes_as_concat(false)
            .no_engine_substitution(false)
    }
}

impl fmt::Debug for StarRocksConnectSettings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StarRocksConnectSettings")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("database", &self.database)
            .field("username", &self.username)
            .field("password", &"***")
            .field("ssl_mode", &self.ssl_mode)
            .finish()
    }
}

pub fn password_from_env() -> Result<String, DbCanonError> {
    let value = env_value(PASSWORD_ENV).filter(|password| !password.trim().is_empty());
    match value {
        Some(password) => Ok(password),
        None => Err(DbCanonError::InvalidInput(format!(
            "{PASSWORD_ENV} is not set; the StarRocks driver reads the password only from this environment variable and never from source code, project files or connection strings"
        ))),
    }
}

pub fn resolve_port(config: &ConnectionConfig) -> Result<u16, DbCanonError> {
    match config.port {
        Some(port) => validate_port(port),
        None => Ok(STARROCKS_FE_PORT),
    }
}

pub fn validate_port(port: u16) -> Result<u16, DbCanonError> {
    if port == 0 {
        return Err(DbCanonError::InvalidInput(
            "starrocks port must be between 1 and 65535; port 0 is not a reachable endpoint"
                .to_string(),
        ));
    }
    Ok(port)
}

fn env_value(key: &str) -> Option<String> {
    env::var(key).ok().filter(|value| !value.trim().is_empty())
}

fn required_text(value: Option<&str>, field: &str) -> Result<String, DbCanonError> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => Ok(value.to_string()),
        None => Err(DbCanonError::InvalidInput(format!(
            "{field} is required for the StarRocks driver"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::DriverKind;

    fn target(host: Option<&str>, port: Option<u16>, database: Option<&str>) -> ConnectionTarget {
        ConnectionTarget {
            config: ConnectionConfig {
                name: "sr".to_string(),
                db_type: DriverKind::StarRocks,
                database: database.map(str::to_string),
                host: host.map(str::to_string),
                port,
                username: Some("reader".to_string()),
            },
        }
    }

    #[test]
    fn resolve_port_defaults_to_9030_and_rejects_zero() {
        let mut config = target(Some("fe.local"), None, Some("analytics")).config;
        assert_eq!(resolve_port(&config).unwrap(), STARROCKS_FE_PORT);
        config.port = Some(9031);
        assert_eq!(resolve_port(&config).unwrap(), 9031);
        config.port = Some(0);
        assert!(resolve_port(&config).is_err());
    }

    #[test]
    fn parses_ssl_modes_and_redacts_passwords() {
        assert_eq!(
            StarRocksSslMode::parse("disable").unwrap(),
            StarRocksSslMode::Disabled
        );
        assert_eq!(
            StarRocksSslMode::parse("require").unwrap(),
            StarRocksSslMode::Required
        );
        assert_eq!(
            StarRocksSslMode::parse("verify-ca").unwrap(),
            StarRocksSslMode::VerifyCa
        );
        assert_eq!(
            StarRocksSslMode::parse("verify-identity").unwrap(),
            StarRocksSslMode::VerifyIdentity
        );
        assert!(StarRocksSslMode::parse("bogus").is_err());

        let settings =
            StarRocksConnectSettings::new("fe.local", 9030, "analytics", "reader", "s3cr3t")
                .unwrap();
        assert_eq!(settings.redact("pw=s3cr3t failed"), "pw=*** failed");
        assert!(!format!("{settings:?}").contains("s3cr3t"));
    }

    #[test]
    fn rejects_missing_required_fields() {
        assert!(StarRocksConnectSettings::new("", 9030, "analytics", "reader", "").is_err());
        assert!(StarRocksConnectSettings::new("fe.local", 9030, " ", "reader", "").is_err());
        assert!(StarRocksConnectSettings::new("fe.local", 9030, "analytics", "", "").is_err());
    }
}
