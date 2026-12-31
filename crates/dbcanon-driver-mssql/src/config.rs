use std::env;
use std::fmt;

use dbcanon_types::{ConnectionConfig, ConnectionTarget, DbCanonError};
use tiberius::{AuthMethod, Config, EncryptionLevel};

pub const MSSQL_DEFAULT_PORT: u16 = 1433;
pub const PASSWORD_ENV: &str = "DBCANON_MSSQL_PASSWORD";
pub const SSL_MODE_ENV: &str = "DBCANON_MSSQL_SSL_MODE";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MssqlSslMode {
    Disabled,
    #[default]
    Preferred,
    Required,
    VerifyCa,
    VerifyFull,
}

impl MssqlSslMode {
    pub fn parse(value: &str) -> Result<Self, DbCanonError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "disabled" | "disable" | "off" => Ok(Self::Disabled),
            "preferred" | "prefer" | "" => Ok(Self::Preferred),
            "required" | "require" | "on" => Ok(Self::Required),
            "verify_ca" | "verify-ca" => Ok(Self::VerifyCa),
            "verify_full" | "verify-full" | "verify_identity" | "verify-identity" => {
                Ok(Self::VerifyFull)
            }
            other => Err(DbCanonError::InvalidInput(format!(
                "unsupported {SSL_MODE_ENV} value: {other}; expected disabled, prefer, require, verify-ca or verify-full"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disable",
            Self::Preferred => "prefer",
            Self::Required => "require",
            Self::VerifyCa => "verify-ca",
            Self::VerifyFull => "verify-full",
        }
    }

    pub fn encryption_level(self) -> EncryptionLevel {
        match self {
            Self::Disabled => EncryptionLevel::NotSupported,
            Self::Preferred | Self::Required | Self::VerifyCa | Self::VerifyFull => {
                EncryptionLevel::Required
            }
        }
    }

    pub fn trust_cert(self) -> bool {
        matches!(self, Self::Preferred | Self::Required)
    }
}

#[derive(Clone)]
pub struct MssqlConnectSettings {
    host: String,
    port: u16,
    database: String,
    username: String,
    password: String,
    ssl_mode: MssqlSslMode,
}

impl MssqlConnectSettings {
    pub fn new(
        host: &str,
        port: u16,
        database: &str,
        username: &str,
        password: &str,
    ) -> Result<Self, DbCanonError> {
        Ok(Self {
            host: required_text(Some(host), "mssql host")?,
            port: validate_port(port)?,
            database: required_text(Some(database), "mssql database")?,
            username: required_text(Some(username), "mssql username")?,
            password: password.to_string(),
            ssl_mode: MssqlSslMode::default(),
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
        let host = required_text(config.host.as_deref(), "mssql host")?;
        let database = required_text(config.database.as_deref(), "mssql database")?;
        let username = required_text(config.username.as_deref(), "mssql username")?;
        let port = resolve_port(config)?;
        let password = match password {
            Some(value) => value.to_string(),
            None => password_from_env()?,
        };
        let ssl_mode = match env_value(SSL_MODE_ENV) {
            Some(value) => MssqlSslMode::parse(&value)?,
            None => MssqlSslMode::default(),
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

    pub fn with_ssl_mode(mut self, ssl_mode: MssqlSslMode) -> Self {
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

    pub fn ssl_mode(&self) -> MssqlSslMode {
        self.ssl_mode
    }

    pub fn endpoint(&self) -> String {
        format!("{}:{}/{}", self.host, self.port, self.database)
    }

    pub fn describe(&self) -> String {
        format!(
            "mssql endpoint {} as user {} with ssl_mode {}",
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

    pub fn to_tiberius_config(&self) -> Config {
        let mut config = Config::new();
        config.host(&self.host);
        config.port(self.port);
        config.database(&self.database);
        config.authentication(AuthMethod::sql_server(&self.username, &self.password));
        config.encryption(self.ssl_mode.encryption_level());
        config.readonly(true);
        if self.ssl_mode.trust_cert() {
            config.trust_cert();
        }
        config
    }
}

impl fmt::Debug for MssqlConnectSettings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MssqlConnectSettings")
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
            "{PASSWORD_ENV} is not set; the SQL Server driver reads the password only from this environment variable and never from source code, project files or connection strings"
        ))),
    }
}

pub fn resolve_port(config: &ConnectionConfig) -> Result<u16, DbCanonError> {
    match config.port {
        Some(port) => validate_port(port),
        None => Ok(MSSQL_DEFAULT_PORT),
    }
}

pub fn validate_port(port: u16) -> Result<u16, DbCanonError> {
    if port == 0 {
        return Err(DbCanonError::InvalidInput(
            "mssql port must be between 1 and 65535; port 0 is not a reachable endpoint"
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
            "{field} is required for the SQL Server driver"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::DriverKind;

    #[test]
    fn resolves_default_port_1433_and_rejects_zero() {
        let mut config = ConnectionConfig {
            name: "sqlsrv".to_string(),
            db_type: DriverKind::Mssql,
            database: Some("app".to_string()),
            host: Some("sql.internal".to_string()),
            port: None,
            username: Some("reader".to_string()),
        };
        assert_eq!(resolve_port(&config).unwrap(), MSSQL_DEFAULT_PORT);
        config.port = Some(1434);
        assert_eq!(resolve_port(&config).unwrap(), 1434);
        config.port = Some(0);
        assert!(resolve_port(&config).is_err());
    }

    #[test]
    fn maps_ssl_modes_to_tds_encryption_and_trust_cert() {
        assert_eq!(
            MssqlSslMode::parse("disable").unwrap().encryption_level(),
            EncryptionLevel::NotSupported
        );
        assert!(MssqlSslMode::parse("prefer").unwrap().trust_cert());
        assert!(MssqlSslMode::parse("require").unwrap().trust_cert());
        assert!(!MssqlSslMode::parse("verify-ca").unwrap().trust_cert());
        assert!(!MssqlSslMode::parse("verify-full").unwrap().trust_cert());
        assert!(MssqlSslMode::parse("invalid").is_err());
    }

    #[test]
    fn redacts_password_in_debug_and_errors() {
        let settings =
            MssqlConnectSettings::new("sql.internal", 1433, "app", "reader", "Sup3rS3cret!")
                .unwrap();
        assert_eq!(settings.redact("err Sup3rS3cret! end"), "err *** end");
        assert!(!format!("{settings:?}").contains("Sup3rS3cret!"));
    }

    #[test]
    fn rejects_blank_required_fields() {
        assert!(MssqlConnectSettings::new("", 1433, "app", "reader", "pw").is_err());
        assert!(MssqlConnectSettings::new("h", 1433, " ", "reader", "pw").is_err());
        assert!(MssqlConnectSettings::new("h", 1433, "app", "", "pw").is_err());
    }
}
