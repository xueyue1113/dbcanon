use std::env;
use std::fmt;

use dbcanon_types::{ConnectionConfig, ConnectionTarget, DbCanonError};
use sqlx::postgres::{PgConnectOptions, PgSslMode};

pub const POSTGRES_DEFAULT_PORT: u16 = 5432;
pub const PASSWORD_ENV: &str = "DBCANON_POSTGRES_PASSWORD";
pub const SSL_MODE_ENV: &str = "DBCANON_POSTGRES_SSL_MODE";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PostgresSslMode {
    Disable,
    Allow,
    #[default]
    Prefer,
    Require,
    VerifyCa,
    VerifyFull,
}

impl PostgresSslMode {
    pub fn parse(value: &str) -> Result<Self, DbCanonError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "disable" | "disabled" | "off" => Ok(Self::Disable),
            "allow" => Ok(Self::Allow),
            "prefer" | "preferred" | "" => Ok(Self::Prefer),
            "require" | "required" | "on" => Ok(Self::Require),
            "verify-ca" | "verify_ca" => Ok(Self::VerifyCa),
            "verify-full" | "verify_full" | "verify-identity" | "verify_identity" => {
                Ok(Self::VerifyFull)
            }
            other => Err(DbCanonError::InvalidInput(format!(
                "unsupported {SSL_MODE_ENV} value: {other}; expected disable, allow, prefer, require, verify-ca or verify-full"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disable => "disable",
            Self::Allow => "allow",
            Self::Prefer => "prefer",
            Self::Require => "require",
            Self::VerifyCa => "verify-ca",
            Self::VerifyFull => "verify-full",
        }
    }

    fn to_sqlx(self) -> PgSslMode {
        match self {
            Self::Disable => PgSslMode::Disable,
            Self::Allow => PgSslMode::Allow,
            Self::Prefer => PgSslMode::Prefer,
            Self::Require => PgSslMode::Require,
            Self::VerifyCa => PgSslMode::VerifyCa,
            Self::VerifyFull => PgSslMode::VerifyFull,
        }
    }
}

#[derive(Clone)]
pub struct PostgresConnectSettings {
    host: String,
    port: u16,
    database: String,
    username: String,
    password: String,
    ssl_mode: PostgresSslMode,
}

impl PostgresConnectSettings {
    pub fn new(
        host: &str,
        port: u16,
        database: &str,
        username: &str,
        password: &str,
    ) -> Result<Self, DbCanonError> {
        Ok(Self {
            host: required_text(Some(host), "postgres host")?,
            port: validate_port(port)?,
            database: required_text(Some(database), "postgres database")?,
            username: required_text(Some(username), "postgres username")?,
            password: password.to_string(),
            ssl_mode: PostgresSslMode::default(),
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
        let host = required_text(config.host.as_deref(), "postgres host")?;
        let database = required_text(config.database.as_deref(), "postgres database")?;
        let username = required_text(config.username.as_deref(), "postgres username")?;
        let port = resolve_port(config)?;
        let password = match password {
            Some(value) => value.to_string(),
            None => password_from_env()?,
        };
        let ssl_mode = match env_value(SSL_MODE_ENV) {
            Some(value) => PostgresSslMode::parse(&value)?,
            None => PostgresSslMode::default(),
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

    pub fn with_ssl_mode(mut self, ssl_mode: PostgresSslMode) -> Self {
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

    pub fn ssl_mode(&self) -> PostgresSslMode {
        self.ssl_mode
    }

    pub fn endpoint(&self) -> String {
        format!("{}:{}/{}", self.host, self.port, self.database)
    }

    pub fn describe(&self) -> String {
        format!(
            "postgres endpoint {} as user {} with ssl_mode {}",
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

    pub fn connect_options(&self) -> PgConnectOptions {
        PgConnectOptions::new()
            .host(self.host.as_str())
            .port(self.port)
            .username(self.username.as_str())
            .password(self.password.as_str())
            .database(self.database.as_str())
            .ssl_mode(self.ssl_mode.to_sqlx())
    }
}

impl fmt::Debug for PostgresConnectSettings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PostgresConnectSettings")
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
    let value = env_value(PASSWORD_ENV);
    password_or_error(value)
}

pub fn password_or_error(value: Option<String>) -> Result<String, DbCanonError> {
    match value {
        Some(password) => Ok(password),
        None => Err(DbCanonError::InvalidInput(format!(
            "{PASSWORD_ENV} is not set; the PostgreSQL driver reads the password only from this environment variable or explicit in-memory credentials and never from source code or project files"
        ))),
    }
}

pub fn resolve_port(config: &ConnectionConfig) -> Result<u16, DbCanonError> {
    match config.port {
        Some(port) => validate_port(port),
        None => Ok(POSTGRES_DEFAULT_PORT),
    }
}

pub fn validate_port(port: u16) -> Result<u16, DbCanonError> {
    if port == 0 {
        return Err(DbCanonError::InvalidInput(
            "postgres port must be between 1 and 65535; port 0 is not a reachable endpoint"
                .to_string(),
        ));
    }
    Ok(port)
}

fn env_value(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.trim().is_empty())
}

fn required_text(value: Option<&str>, field: &str) -> Result<String, DbCanonError> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => Ok(value.to_string()),
        None => Err(DbCanonError::InvalidInput(format!(
            "{field} is required for the PostgreSQL driver"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::DriverKind;

    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn target(
        name: &str,
        host: Option<&str>,
        port: Option<u16>,
        database: Option<&str>,
    ) -> ConnectionTarget {
        ConnectionTarget {
            config: ConnectionConfig {
                name: name.to_string(),
                db_type: DriverKind::Postgres,
                database: database.map(str::to_string),
                host: host.map(str::to_string),
                port,
                username: Some("reader".to_string()),
            },
        }
    }

    #[test]
    fn resolve_port_defaults_to_5432_when_unset() {
        let mut config = target("pg", Some("db.internal"), None, Some("analytics")).config;
        assert_eq!(resolve_port(&config).unwrap(), POSTGRES_DEFAULT_PORT);
        config.port = Some(5433);
        assert_eq!(resolve_port(&config).unwrap(), 5433);
        config.port = Some(0);
        assert!(resolve_port(&config).is_err());
    }

    #[test]
    fn explicit_empty_password_is_accepted_while_none_reads_env() {
        let _guard = ENV_LOCK.lock().unwrap();
        let saved = env::var(PASSWORD_ENV).ok();
        env::remove_var(PASSWORD_ENV);
        let t = target("local", Some("127.0.0.1"), None, Some("postgres"));
        let empty = PostgresConnectSettings::from_target_with_password(&t, Some("")).unwrap();
        assert_eq!(empty.redact("plain text"), "plain text");
        let missing = PostgresConnectSettings::from_target_with_password(&t, None)
            .unwrap_err()
            .to_string();
        assert!(missing.contains(PASSWORD_ENV), "{missing}");

        env::set_var(PASSWORD_ENV, "");
        assert!(PostgresConnectSettings::from_target(&t).is_err());
        env::set_var(PASSWORD_ENV, "   ");
        assert!(PostgresConnectSettings::from_target(&t).is_err());
        env::set_var(PASSWORD_ENV, "pg-secret");
        let loaded = PostgresConnectSettings::from_target(&t).unwrap();
        assert_eq!(loaded.redact("pw=pg-secret"), "pw=***");

        match saved {
            Some(value) => env::set_var(PASSWORD_ENV, value),
            None => env::remove_var(PASSWORD_ENV),
        }
    }

    #[test]
    fn parses_ssl_mode_names() {
        assert_eq!(
            PostgresSslMode::parse("disable").unwrap(),
            PostgresSslMode::Disable
        );
        assert_eq!(
            PostgresSslMode::parse("allow").unwrap(),
            PostgresSslMode::Allow
        );
        assert_eq!(
            PostgresSslMode::parse(" PREFER ").unwrap(),
            PostgresSslMode::Prefer
        );
        assert_eq!(
            PostgresSslMode::parse("require").unwrap(),
            PostgresSslMode::Require
        );
        assert_eq!(
            PostgresSslMode::parse("verify-ca").unwrap(),
            PostgresSslMode::VerifyCa
        );
        assert_eq!(
            PostgresSslMode::parse("verify-full").unwrap(),
            PostgresSslMode::VerifyFull
        );
        assert_eq!(
            PostgresSslMode::parse("verify_full").unwrap().as_str(),
            "verify-full"
        );
        assert!(PostgresSslMode::parse("plaintext").is_err());
    }

    #[test]
    fn keeps_password_out_of_debug_and_description() {
        let settings =
            PostgresConnectSettings::new("db.internal", 5432, "analytics", "reader", "t0psecret")
                .unwrap()
                .with_ssl_mode(PostgresSslMode::Require);
        let debug = format!("{settings:?}");
        let description = settings.describe();
        assert!(!debug.contains("t0psecret"));
        assert!(!description.contains("t0psecret"));
        assert!(debug.contains("***"));
        assert!(description.contains("db.internal:5432/analytics"));
        assert!(description.contains("ssl_mode require"));
        assert_eq!(settings.redact("failed with t0psecret"), "failed with ***");
    }

    #[test]
    fn rejects_blank_fields_and_port_zero() {
        assert!(PostgresConnectSettings::new("  ", 5432, "db", "reader", "x").is_err());
        assert!(PostgresConnectSettings::new("db", 5432, " ", "reader", "x").is_err());
        assert!(PostgresConnectSettings::new("db", 5432, "db", "", "x").is_err());
        assert!(PostgresConnectSettings::new("db", 0, "db", "reader", "x").is_err());
    }
}
