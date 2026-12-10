use std::env;
use std::fmt;

use dbcanon_types::{ConnectionConfig, ConnectionTarget, DbCanonError};
use sqlx::mysql::{MySqlConnectOptions, MySqlSslMode};

pub const DORIS_FE_PORT: u16 = 9030;
pub const MYSQL_DEFAULT_PORT: u16 = 3306;
pub const MYSQL_X_PROTOCOL_PORT: u16 = 33060;
pub const PASSWORD_ENV: &str = "DBCANON_DORIS_PASSWORD";
pub const LEGACY_PASSWORD_ENV: &str = "GOV_DORIS_PASSWORD";
pub const SSL_MODE_ENV: &str = "DBCANON_DORIS_SSL_MODE";
pub const LEGACY_SSL_MODE_ENV: &str = "GOV_DORIS_SSL_MODE";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DorisSslMode {
    Disabled,
    #[default]
    Preferred,
    Required,
    VerifyCa,
    VerifyIdentity,
}

impl DorisSslMode {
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
pub struct DorisConnectSettings {
    host: String,
    port: u16,
    database: String,
    username: String,
    password: String,
    ssl_mode: DorisSslMode,
}

impl DorisConnectSettings {
    pub fn new(
        host: &str,
        port: u16,
        database: &str,
        username: &str,
        password: &str,
    ) -> Result<Self, DbCanonError> {
        Ok(Self {
            host: required_text(Some(host), "doris host")?,
            port: validate_port(port)?,
            database: required_text(Some(database), "doris database")?,
            username: required_text(Some(username), "doris username")?,
            password: password.to_string(),
            ssl_mode: DorisSslMode::default(),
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
        let host = required_text(config.host.as_deref(), "doris host")?;
        let database = required_text(config.database.as_deref(), "doris database")?;
        let username = required_text(config.username.as_deref(), "doris username")?;
        let port = resolve_port(config)?;
        let password = match password {
            Some(value) => value.to_string(),
            None => password_from_env()?,
        };
        let ssl_mode = match env_value_with_fallback(SSL_MODE_ENV, LEGACY_SSL_MODE_ENV) {
            Some(value) => DorisSslMode::parse(&value)?,
            None => DorisSslMode::default(),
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

    pub fn with_ssl_mode(mut self, ssl_mode: DorisSslMode) -> Self {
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

    pub fn ssl_mode(&self) -> DorisSslMode {
        self.ssl_mode
    }

    pub fn endpoint(&self) -> String {
        format!("{}:{}/{}", self.host, self.port, self.database)
    }

    pub fn describe(&self) -> String {
        format!(
            "doris endpoint {} as user {} with ssl_mode {}",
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

impl fmt::Debug for DorisConnectSettings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DorisConnectSettings")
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
    let value = env_value_with_fallback(PASSWORD_ENV, LEGACY_PASSWORD_ENV)
        .filter(|password| !password.trim().is_empty());
    password_or_error(value)
}

pub fn password_or_error(value: Option<String>) -> Result<String, DbCanonError> {
    match value {
        Some(password) => Ok(password),
        None => Err(DbCanonError::InvalidInput(format!(
            "{PASSWORD_ENV} is not set; the Doris driver reads the password only from this environment variable and never from source code, project files or connection strings"
        ))),
    }
}

pub fn resolve_port(config: &ConnectionConfig) -> Result<u16, DbCanonError> {
    match config.port {
        Some(port) => validate_port(port),
        None => Ok(DORIS_FE_PORT),
    }
}

pub fn validate_port(port: u16) -> Result<u16, DbCanonError> {
    if port == 0 {
        return Err(DbCanonError::InvalidInput(
            "doris port must be between 1 and 65535; port 0 is not a reachable endpoint"
                .to_string(),
        ));
    }
    Ok(port)
}

fn env_value_with_fallback(primary: &str, legacy: &str) -> Option<String> {
    env::var(primary)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            env::var(legacy)
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
}

fn required_text(value: Option<&str>, field: &str) -> Result<String, DbCanonError> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => Ok(value.to_string()),
        None => Err(DbCanonError::InvalidInput(format!(
            "{field} is required for the Doris driver"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::DriverKind;

    fn target(
        name: &str,
        host: Option<&str>,
        port: Option<u16>,
        database: Option<&str>,
    ) -> ConnectionTarget {
        ConnectionTarget {
            config: ConnectionConfig {
                name: name.to_string(),
                db_type: DriverKind::Doris,
                database: database.map(str::to_string),
                host: host.map(str::to_string),
                port,
                username: Some("reader".to_string()),
            },
        }
    }

    #[test]
    fn resolve_port_defaults_only_when_the_configuration_has_no_port() {
        let mut config = target("warehouse", Some("fe"), None, Some("sales")).config;
        assert_eq!(resolve_port(&config).unwrap(), DORIS_FE_PORT);
        config.name = "doris-warehouse".to_string();
        assert_eq!(resolve_port(&config).unwrap(), DORIS_FE_PORT);
        config.port = Some(9031);
        assert_eq!(resolve_port(&config).unwrap(), 9031);
        config.port = Some(MYSQL_DEFAULT_PORT);
        assert_eq!(resolve_port(&config).unwrap(), MYSQL_DEFAULT_PORT);
        config.port = Some(MYSQL_X_PROTOCOL_PORT);
        assert_eq!(resolve_port(&config).unwrap(), MYSQL_X_PROTOCOL_PORT);
        config.port = Some(0);
        assert!(resolve_port(&config).is_err());
    }

    #[test]
    fn the_port_is_never_used_to_decide_the_database_type() {
        for name in ["warehouse", "mysql-warehouse", "mariadb-warehouse"] {
            for port in [DORIS_FE_PORT, MYSQL_DEFAULT_PORT, MYSQL_X_PROTOCOL_PORT] {
                let config = target(name, Some("fe.internal"), Some(port), Some("sales")).config;
                assert_eq!(resolve_port(&config).unwrap(), port);
            }
        }
    }

    #[test]
    fn requires_password_from_environment() {
        let error = password_or_error(None).unwrap_err();
        let message = error.to_string();
        assert!(message.contains(PASSWORD_ENV));
        assert!(message.contains("never from source code"));
        assert_eq!(
            password_or_error(Some("s3cr3t".to_string())).unwrap(),
            "s3cr3t"
        );
        assert_eq!(password_or_error(Some(String::new())).unwrap(), "");
    }

    #[test]
    fn empty_password_environment_counts_as_unset() {
        static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = ENV_LOCK.lock().unwrap();
        let saved = std::env::var(PASSWORD_ENV).ok();
        std::env::set_var(PASSWORD_ENV, "");
        let empty = password_from_env().unwrap_err().to_string();
        std::env::set_var(PASSWORD_ENV, "   ");
        let blank = password_from_env().unwrap_err().to_string();
        match saved {
            Some(value) => std::env::set_var(PASSWORD_ENV, value),
            None => std::env::remove_var(PASSWORD_ENV),
        }
        assert!(empty.contains(PASSWORD_ENV), "{empty}");
        assert!(blank.contains(PASSWORD_ENV), "{blank}");
    }

    #[test]
    fn parses_ssl_mode_names() {
        assert_eq!(
            DorisSslMode::parse("disabled").unwrap(),
            DorisSslMode::Disabled
        );
        assert_eq!(
            DorisSslMode::parse(" PREFERRED ").unwrap(),
            DorisSslMode::Preferred
        );
        assert_eq!(
            DorisSslMode::parse("verify-ca").unwrap(),
            DorisSslMode::VerifyCa
        );
        assert_eq!(
            DorisSslMode::parse("verify_identity").unwrap(),
            DorisSslMode::VerifyIdentity
        );
        assert!(DorisSslMode::parse("plaintext").is_err());
        assert_eq!(
            DorisSslMode::parse("required").unwrap().as_str(),
            "required"
        );
    }

    #[test]
    fn keeps_password_out_of_debug_and_description() {
        let settings =
            DorisConnectSettings::new("fe.internal", DORIS_FE_PORT, "sales", "reader", "t0psecret")
                .unwrap()
                .with_ssl_mode(DorisSslMode::Disabled);
        let debug = format!("{settings:?}");
        let description = settings.describe();
        assert!(!debug.contains("t0psecret"));
        assert!(!description.contains("t0psecret"));
        assert!(debug.contains("***"));
        assert!(description.contains("fe.internal:9030/sales"));
        assert!(description.contains("ssl_mode disabled"));
        assert_eq!(settings.database(), "sales");
        assert_eq!(settings.port(), 9030);
        assert_eq!(settings.host(), "fe.internal");
        assert_eq!(settings.username(), "reader");
    }

    #[test]
    fn redacts_password_inside_error_text() {
        let settings =
            DorisConnectSettings::new("fe.internal", DORIS_FE_PORT, "sales", "reader", "t0psecret")
                .unwrap();
        let redacted = settings.redact("login failed for reader with t0psecret");
        assert_eq!(redacted, "login failed for reader with ***");
    }

    #[test]
    fn rejects_blank_fields_and_port_zero() {
        assert!(DorisConnectSettings::new("  ", DORIS_FE_PORT, "sales", "reader", "x").is_err());
        assert!(DorisConnectSettings::new("fe", DORIS_FE_PORT, " ", "reader", "x").is_err());
        assert!(DorisConnectSettings::new("fe", DORIS_FE_PORT, "sales", "", "x").is_err());
        assert!(DorisConnectSettings::new("fe", 0, "sales", "reader", "x").is_err());
        assert!(
            DorisConnectSettings::new("fe", MYSQL_DEFAULT_PORT, "sales", "reader", "x").is_ok()
        );
    }
}
