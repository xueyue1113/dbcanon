use std::fs;
use std::sync::Arc;

#[cfg(any(feature = "ai", test))]
use dbcanon_core::project::ProjectConnection;
use dbcanon_types::{ConnectionConfig, ConnectionTarget, DriverKind};
use serde::{Deserialize, Serialize};

pub const DEFAULT_CONNECTION_NAME: &str = "cli-scan";
#[cfg(any(feature = "ai", test))]
pub const DEFAULT_ASK_CONNECTION_NAME: &str = "cli-ask";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionProfile {
    #[serde(alias = "db_type", alias = "db-type")]
    pub driver: Option<String>,
    pub database: Option<String>,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub username: Option<String>,
    #[serde(alias = "display_name", alias = "display-name")]
    pub name: Option<String>,
}

impl ConnectionProfile {
    pub fn into_config(self) -> Result<ConnectionConfig, String> {
        let driver = match self.driver.as_deref() {
            Some(value) => DriverKind::parse(value).map_err(|error| error.to_string())?,
            None => return Err("connection profile is missing driver/db_type".to_string()),
        };
        let database = match self.database {
            Some(value) if !value.trim().is_empty() => value,
            _ => return Err("connection profile is missing database".to_string()),
        };
        let name = self
            .name
            .unwrap_or_else(|| DEFAULT_CONNECTION_NAME.to_string());
        Ok(ConnectionConfig {
            name,
            db_type: driver,
            database: Some(database),
            host: self.host,
            port: self.port,
            username: self.username,
        })
    }
}

pub fn load_connection_profile(path: &str) -> Result<ConnectionProfile, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("connection profile not found: {path}: {error}"))?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| format!("connection profile is not valid JSON: {path}: {error}"))?;
    if let serde_json::Value::Object(fields) = &value {
        for field in fields.keys() {
            let lowered = field.to_ascii_lowercase();
            if matches!(lowered.as_str(), "password" | "passwd" | "pwd" | "secret") {
                return Err(format!(
                    "connection profile must not contain a {field} field: {path}; supply the password through the driver environment variable instead"
                ));
            }
        }
    }
    serde_json::from_value(value)
        .map_err(|error| format!("connection profile has invalid fields: {path}: {error}"))
}

#[derive(Debug, Clone, Default)]
pub struct ScanConnectionArgs {
    pub url: Option<String>,
    pub driver: Option<String>,
    pub project: Option<String>,
    pub database: Option<String>,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub username: Option<String>,
    pub name: Option<String>,
}

impl ScanConnectionArgs {
    pub fn into_target_and_password(self) -> Result<(ConnectionTarget, Option<String>), String> {
        if let Some(raw_url) = self.url.as_deref() {
            let parsed = parse_connection_url(
                raw_url,
                self.name.as_deref(),
                self.driver.as_deref(),
                self.host.as_deref(),
                self.port,
                self.database.as_deref(),
                self.username.as_deref(),
            )?;
            apply_ssl_mode_env(parsed.target.config.db_type, parsed.ssl_mode.as_deref());
            return Ok((parsed.target, parsed.password));
        }
        Ok((
            ConnectionTarget {
                config: self.into_config()?,
            },
            None,
        ))
    }

    pub fn into_config(self) -> Result<ConnectionConfig, String> {
        if self.url.is_some() {
            return self
                .into_target_and_password()
                .map(|(target, _)| target.config);
        }
        let database = self.database.clone().or(self.project.clone()).ok_or_else(|| {
            "scan requires a database: pass a positional path or database name, or use --database"
                .to_string()
        })?;
        let db_type = self.resolve_db_type()?;
        Ok(ConnectionConfig {
            name: self
                .name
                .unwrap_or_else(|| DEFAULT_CONNECTION_NAME.to_string()),
            db_type,
            database: Some(database),
            host: self.host,
            port: self.port,
            username: self.username,
        })
    }

    fn resolve_db_type(&self) -> Result<DriverKind, String> {
        match self.driver.as_deref() {
            Some(value) => DriverKind::parse(value).map_err(|error| error.to_string()),
            None => {
                let legacy_local_path = self.project.is_some()
                    && self.database.is_none()
                    && self.host.is_none()
                    && self.port.is_none()
                    && self.username.is_none();
                if legacy_local_path {
                    Ok(DriverKind::Sqlite)
                } else {
                    Err(
                        "scan requires an explicit database type: pass --driver sqlite, mysql, postgres, doris, clickhouse, starrocks or mssql; only a legacy positional SQLite path implies sqlite"
                            .to_string(),
                    )
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedConnectionUrl {
    pub target: ConnectionTarget,
    pub password: Option<String>,
    pub ssl_mode: Option<String>,
}

pub fn mask_url_credentials(raw: &str) -> String {
    let Some(scheme_end) = raw.find("://") else {
        return redact_colon_userinfo(raw);
    };
    let prefix = &raw[..scheme_end + 3];
    let rest = &raw[scheme_end + 3..];
    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..auth_end];
    if let Some(at_pos) = authority.rfind('@') {
        let suffix = &rest[auth_end..];
        let userinfo = &authority[..at_pos];
        let hostpart = &authority[at_pos + 1..];
        let masked_userinfo = match userinfo.split_once(':') {
            Some((user, _)) => format!("{user}:***"),
            None => userinfo.to_string(),
        };
        return format!("{prefix}{masked_userinfo}@{hostpart}{suffix}");
    }
    if let Some(at_pos) = rest.rfind('@') {
        let before_at = &rest[..at_pos];
        let after_at = &rest[at_pos + 1..];
        if let Some((user, _)) = before_at.split_once(':') {
            let looks_like_query_email = before_at.contains('?')
                && before_at.contains('=')
                && !after_at.contains(['/', ':', '?', '#']);
            if !looks_like_query_email {
                return format!("{prefix}{user}:***@{after_at}");
            }
        }
    }
    raw.to_string()
}

fn redact_colon_userinfo(raw: &str) -> String {
    match raw.rfind('@') {
        Some(at_pos) => {
            let userinfo = &raw[..at_pos];
            let rest = &raw[at_pos + 1..];
            match userinfo.split_once(':') {
                Some((user, _)) => format!("{user}:***@{rest}"),
                None => raw.to_string(),
            }
        }
        None => raw.to_string(),
    }
}

pub fn parse_connection_url(
    raw_url: &str,
    name: Option<&str>,
    driver_override: Option<&str>,
    host_override: Option<&str>,
    port_override: Option<u16>,
    database_override: Option<&str>,
    username_override: Option<&str>,
) -> Result<ParsedConnectionUrl, String> {
    let trimmed = raw_url.trim();
    let masked = mask_url_credentials(trimmed);
    let Some((scheme_raw, after_scheme)) = trimmed.split_once("://") else {
        return Err(format!(
            "invalid connection URL '{masked}': missing scheme (expected sqlite://, postgres://, postgresql://, mysql://, doris://, clickhouse://, starrocks:// or mssql://)"
        ));
    };
    let scheme = scheme_raw.trim().to_ascii_lowercase();
    let db_type = DriverKind::parse(&scheme).map_err(|_| {
        format!(
            "unsupported URL scheme '{scheme}' in '{masked}'; expected sqlite, postgres, postgresql, mysql, doris, clickhouse, starrocks, mssql, or a wire-compatible alias"
        )
    })?;
    if let Some(driver_value) = driver_override {
        let explicit = DriverKind::parse(driver_value).map_err(|error| error.to_string())?;
        if explicit != db_type {
            return Err(format!(
                "conflicting --driver {} and --url scheme {} ({masked})",
                explicit.as_str(),
                db_type.as_str()
            ));
        }
    }

    let (without_fragment, _) = after_scheme.split_once('#').unwrap_or((after_scheme, ""));
    let (main_part, query_part) = match without_fragment.split_once('?') {
        Some((main, query)) => (main, Some(query)),
        None => (without_fragment, None),
    };

    let ssl_mode = match query_part {
        Some(query) => parse_url_query(db_type, query, &masked)?,
        None => None,
    };

    let connection_name = name
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_CONNECTION_NAME)
        .to_string();

    if db_type == DriverKind::Sqlite {
        let path_raw = main_part;
        let decoded = percent_decode(path_raw).map_err(|reason| {
            format!("invalid percent-encoding in sqlite URL '{masked}': {reason}")
        })?;
        let path = normalize_sqlite_url_path(&decoded);
        let final_path = match database_override.map(str::trim).filter(|v| !v.is_empty()) {
            Some(override_db) => override_db.to_string(),
            None => path,
        };
        if final_path.is_empty() {
            return Err(format!(
                "sqlite URL '{masked}' is missing a database file path"
            ));
        }
        if final_path
            .trim_start_matches('/')
            .eq_ignore_ascii_case(":memory:")
        {
            return Err(
                ":memory: is not supported in --url; provide a local SQLite file path".to_string(),
            );
        }
        return Ok(ParsedConnectionUrl {
            target: ConnectionTarget {
                config: ConnectionConfig {
                    name: connection_name,
                    db_type,
                    database: Some(final_path),
                    host: None,
                    port: None,
                    username: None,
                },
            },
            password: None,
            ssl_mode,
        });
    }

    let (authority, path_part) = match main_part.split_once('/') {
        Some((auth, path)) => (auth, path),
        None => (main_part, ""),
    };
    let (username_url, password, host_port) = match authority.rfind('@') {
        Some(at_pos) => {
            let userinfo = &authority[..at_pos];
            let host_port = &authority[at_pos + 1..];
            match userinfo.split_once(':') {
                Some((user_raw, pass_raw)) => {
                    let user = percent_decode(user_raw).map_err(|reason| {
                        format!("invalid percent-encoding in URL username '{masked}': {reason}")
                    })?;
                    if user.trim().is_empty() {
                        return Err(format!("URL '{masked}' has an empty username"));
                    }
                    let pass = percent_decode(pass_raw).map_err(|_| {
                        format!("invalid percent-encoding in URL password for '{masked}'")
                    })?;
                    (Some(user), Some(pass), host_port)
                }
                None => {
                    let user = percent_decode(userinfo).map_err(|reason| {
                        format!("invalid percent-encoding in URL username '{masked}': {reason}")
                    })?;
                    if user.trim().is_empty() {
                        return Err(format!("URL '{masked}' has an empty username"));
                    }
                    (Some(user), None, host_port)
                }
            }
        }
        None => (None, None, authority),
    };

    let (host_raw, port_raw) = parse_host_and_port(host_port, &masked)?;
    let host_decoded = percent_decode(host_raw)
        .map_err(|reason| format!("invalid percent-encoding in URL host '{masked}': {reason}"))?;
    let host = if !host_decoded.trim().is_empty() {
        host_decoded.trim().to_string()
    } else if let Some(h) = host_override.map(str::trim).filter(|v| !v.is_empty()) {
        h.to_string()
    } else {
        return Err(format!("URL '{masked}' is missing a host"));
    };

    let port = match port_raw {
        Some(port_str) => {
            if port_str.is_empty() {
                return Err(format!("URL '{masked}' has an empty port"));
            }
            let parsed_port = port_str
                .parse::<u16>()
                .map_err(|_| format!("invalid port in URL '{masked}'"))?;
            if parsed_port == 0 {
                return Err(format!("port 0 is invalid in URL '{masked}'"));
            }
            Some(parsed_port)
        }
        None => match port_override {
            Some(0) => return Err("port 0 is invalid".to_string()),
            other => other,
        },
    };

    let db_decoded = percent_decode(path_part.trim_start_matches('/')).map_err(|reason| {
        format!("invalid percent-encoding in URL database '{masked}': {reason}")
    })?;
    let database = if !db_decoded.trim().is_empty() {
        db_decoded.trim().to_string()
    } else if let Some(db) = database_override.map(str::trim).filter(|v| !v.is_empty()) {
        db.to_string()
    } else {
        return Err(format!("URL '{masked}' is missing a database name"));
    };
    if database.eq_ignore_ascii_case(":memory:") {
        return Err(":memory: is not supported in --url".to_string());
    }

    let username = username_url.or_else(|| {
        username_override
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    });

    Ok(ParsedConnectionUrl {
        target: ConnectionTarget {
            config: ConnectionConfig {
                name: connection_name,
                db_type,
                database: Some(database),
                host: Some(host),
                port,
                username,
            },
        },
        password,
        ssl_mode,
    })
}

fn normalize_sqlite_url_path(decoded: &str) -> String {
    let trimmed = decoded.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 4
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b':'
        && (bytes[3] == b'/' || bytes[3] == b'\\')
    {
        return trimmed[1..].to_string();
    }
    trimmed.to_string()
}

fn parse_host_and_port<'a>(
    host_port: &'a str,
    masked: &str,
) -> Result<(&'a str, Option<&'a str>), String> {
    if host_port.starts_with('[') {
        let Some(end_bracket) = host_port.find(']') else {
            return Err(format!("invalid IPv6 host in URL '{masked}'"));
        };
        let host = &host_port[1..end_bracket];
        let rest = &host_port[end_bracket + 1..];
        if rest.is_empty() {
            return Ok((host, None));
        }
        if let Some(port) = rest.strip_prefix(':') {
            return Ok((host, Some(port)));
        }
        return Err(format!("invalid host/port syntax in URL '{masked}'"));
    }
    match host_port.split_once(':') {
        Some((host, port)) => Ok((host, Some(port))),
        None => Ok((host_port, None)),
    }
}

fn parse_url_query(
    db_type: DriverKind,
    query: &str,
    masked: &str,
) -> Result<Option<String>, String> {
    let mut ssl_mode: Option<String> = None;
    for pair in query.split('&') {
        if pair.trim().is_empty() {
            continue;
        }
        let (key_raw, value_raw) = pair.split_once('=').ok_or_else(|| {
            format!("invalid query parameter in URL '{masked}': expected key=value")
        })?;
        let key = percent_decode(key_raw).map_err(|reason| {
            format!("invalid percent-encoding in URL query key '{masked}': {reason}")
        })?;
        let value = percent_decode(value_raw).map_err(|reason| {
            format!("invalid percent-encoding in URL query value '{masked}': {reason}")
        })?;
        if key.eq_ignore_ascii_case("sslmode") || key.eq_ignore_ascii_case("ssl-mode") {
            let normalized = validate_ssl_mode(db_type, &value)?;
            ssl_mode = Some(normalized.to_string());
        } else {
            return Err(format!(
                "unsupported query parameter '{key}' in URL '{masked}'"
            ));
        }
    }
    Ok(ssl_mode)
}

fn validate_ssl_mode(db_type: DriverKind, raw: &str) -> Result<&'static str, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("invalid input: sslmode must not be empty".to_string());
    }
    match db_type {
        DriverKind::Sqlite => Err(
            "invalid input: sslmode query parameter is not supported for sqlite:// URLs"
                .to_string(),
        ),
        DriverKind::Postgres | DriverKind::Mssql => match trimmed.to_ascii_lowercase().as_str() {
            "disable" | "disabled" | "off" => Ok("disable"),
            "allow" => Ok("allow"),
            "prefer" | "preferred" => Ok("prefer"),
            "require" | "required" | "on" => Ok("require"),
            "verify-ca" | "verify_ca" => Ok("verify-ca"),
            "verify-full" | "verify_full" | "verify-identity" | "verify_identity" => {
                Ok("verify-full")
            }
            other => Err(format!(
                "invalid input: unsupported {} sslmode '{other}'",
                db_type.as_str()
            )),
        },
        DriverKind::Mysql | DriverKind::Doris | DriverKind::ClickHouse | DriverKind::StarRocks => {
            match trimmed.to_ascii_lowercase().as_str() {
                "disabled" | "disable" | "off" => Ok("disabled"),
                "preferred" | "prefer" => Ok("preferred"),
                "required" | "require" | "on" => Ok("required"),
                "verify_ca" | "verify-ca" => Ok("verify_ca"),
                "verify_identity" | "verify-identity" => Ok("verify_identity"),
                other => Err(format!(
                    "invalid input: unsupported {} sslmode '{other}'",
                    db_type.as_str()
                )),
            }
        }
    }
}

fn apply_ssl_mode_env(db_type: DriverKind, ssl_mode: Option<&str>) {
    let Some(mode) = ssl_mode else {
        return;
    };
    match db_type {
        DriverKind::Mysql => std::env::set_var("DBCANON_MYSQL_SSL_MODE", mode),
        DriverKind::Postgres => std::env::set_var("DBCANON_POSTGRES_SSL_MODE", mode),
        DriverKind::Doris => std::env::set_var("DBCANON_DORIS_SSL_MODE", mode),
        DriverKind::ClickHouse => std::env::set_var("DBCANON_CLICKHOUSE_SSL_MODE", mode),
        DriverKind::StarRocks => std::env::set_var("DBCANON_STARROCKS_SSL_MODE", mode),
        DriverKind::Mssql => std::env::set_var("DBCANON_MSSQL_SSL_MODE", mode),
        DriverKind::Sqlite => {}
    }
}

fn percent_decode(input: &str) -> Result<String, String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err("incomplete percent escape".to_string());
            }
            let hi = hex_nibble(bytes[index + 1])
                .ok_or_else(|| "invalid hex digit in percent escape".to_string())?;
            let lo = hex_nibble(bytes[index + 2])
                .ok_or_else(|| "invalid hex digit in percent escape".to_string())?;
            out.push((hi << 4) | lo);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| "decoded value is not valid UTF-8".to_string())
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[allow(dead_code)]
pub fn create_driver_from_args(
    args: ScanConnectionArgs,
) -> Result<(ConnectionTarget, Arc<dyn dbcanon_driver::Driver>), String> {
    let (target, password) = args.into_target_and_password()?;
    if !dbcanon_drivers::has_driver(target.config.db_type) {
        return Err(unknown_driver_message(&target));
    }
    let driver = dbcanon_drivers::create_driver_with_password(&target, password.as_deref())
        .map_err(|error| error.to_string())?;
    Ok((target, driver))
}

#[derive(Debug, Clone, Default)]
pub struct AskConnectionArgs {
    #[cfg_attr(not(any(feature = "ai", test)), allow(dead_code))]
    pub driver: Option<String>,
    pub database: Option<String>,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub username: Option<String>,
}

#[cfg(any(feature = "ai", test))]
impl AskConnectionArgs {
    pub fn resolve(
        self,
        recorded: Option<ProjectConnection>,
        project_db_type: DriverKind,
    ) -> Result<ConnectionConfig, String> {
        let driver = match self.driver.as_deref() {
            Some(value) => Some(DriverKind::parse(value).map_err(|error| error.to_string())?),
            None => None,
        };
        let mut config = match recorded {
            Some(recorded) => recorded.config,
            None => ConnectionConfig {
                name: DEFAULT_ASK_CONNECTION_NAME.to_string(),
                db_type: driver.unwrap_or(project_db_type),
                database: None,
                host: None,
                port: None,
                username: None,
            },
        };
        if let Some(driver) = driver {
            config.db_type = driver;
        }
        if let Some(database) = self.database {
            config.database = Some(database);
        }
        if let Some(host) = self.host {
            config.host = Some(host);
        }
        if self.port.is_some() {
            config.port = self.port;
        }
        if let Some(username) = self.username {
            config.username = Some(username);
        }
        if config
            .database
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .is_empty()
        {
            return Err(
                "no database connection recorded for this project: rerun dbcanon scan with --project-dir <project-dir> to record it, or pass --database to ask".to_string(),
            );
        }
        if config.name.trim().is_empty() {
            config.name = DEFAULT_ASK_CONNECTION_NAME.to_string();
        }
        Ok(config)
    }
}

pub fn print_drivers() {
    for info in dbcanon_drivers::driver_infos() {
        println!("{}: {}", info.kind.as_str(), info.description);
    }
}

pub fn registered_driver_factories() -> Vec<Arc<dyn dbcanon_driver::DriverFactory>> {
    dbcanon_drivers::factories()
}

pub fn unknown_driver_message(target: &ConnectionTarget) -> String {
    format!(
        "db_type={} has no registered driver in this binary; rebuild with --features starrocks for StarRocks, --features mssql for SQL Server, --features clickhouse for ClickHouse, --features doris for Doris, --features mysql for MySQL, --features postgres for PostgreSQL, or --features sqlite for a local file",
        target.config.db_type.as_str()
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "dbcanon-cli-{label}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn registered_drivers_match_enabled_features() {
        let kinds: Vec<DriverKind> = registered_driver_factories()
            .iter()
            .map(|factory| factory.kind())
            .collect();
        let expected: Vec<DriverKind> = vec![
            #[cfg(feature = "sqlite")]
            DriverKind::Sqlite,
            #[cfg(feature = "mysql")]
            DriverKind::Mysql,
            #[cfg(feature = "postgres")]
            DriverKind::Postgres,
            #[cfg(feature = "doris")]
            DriverKind::Doris,
            #[cfg(feature = "starrocks")]
            DriverKind::StarRocks,
            #[cfg(feature = "clickhouse")]
            DriverKind::ClickHouse,
            #[cfg(feature = "mssql")]
            DriverKind::Mssql,
        ];
        assert_eq!(kinds, expected);
        for info in registered_driver_factories()
            .iter()
            .map(|factory| factory.info())
        {
            assert_eq!(info.name, info.kind.as_str());
            assert!(
                info.description.contains("read-only"),
                "{}",
                info.description
            );
        }
    }

    #[cfg(feature = "doris")]
    #[test]
    fn doris_driver_is_registered_with_the_doris_feature() {
        assert!(registered_driver_factories()
            .iter()
            .map(|factory| factory.kind())
            .any(|kind| kind == DriverKind::Doris));
    }

    #[cfg(not(feature = "doris"))]
    #[test]
    fn doris_driver_is_absent_without_the_doris_feature() {
        assert!(registered_driver_factories()
            .iter()
            .map(|factory| factory.kind())
            .all(|kind| kind != DriverKind::Doris));
    }

    #[cfg(feature = "mysql")]
    #[test]
    fn mysql_driver_is_registered_with_the_mysql_feature() {
        assert!(dbcanon_drivers::has_driver(DriverKind::Mysql));
    }

    #[cfg(not(feature = "mysql"))]
    #[test]
    fn mysql_driver_is_absent_without_the_mysql_feature() {
        assert!(!dbcanon_drivers::has_driver(DriverKind::Mysql));
        let target = ConnectionTarget {
            config: ConnectionConfig {
                name: "mysql-mirror".to_string(),
                db_type: DriverKind::Mysql,
                database: Some("sales".to_string()),
                host: Some("db.internal".to_string()),
                port: Some(3306),
                username: Some("reader".to_string()),
            },
        };
        let error = dbcanon_drivers::create_driver(&target)
            .err()
            .expect("mysql must not be registered without the mysql feature");
        assert!(error.to_string().contains("db_type=mysql"), "{error}");
    }

    #[cfg(feature = "postgres")]
    #[test]
    fn postgres_driver_is_registered_with_the_postgres_feature() {
        assert!(dbcanon_drivers::has_driver(DriverKind::Postgres));
    }

    #[cfg(not(feature = "postgres"))]
    #[test]
    fn postgres_driver_is_absent_without_the_postgres_feature() {
        assert!(!dbcanon_drivers::has_driver(DriverKind::Postgres));
    }

    #[cfg(feature = "starrocks")]
    #[test]
    fn starrocks_driver_is_registered_with_the_starrocks_feature() {
        assert!(dbcanon_drivers::has_driver(DriverKind::StarRocks));
    }

    #[cfg(not(feature = "starrocks"))]
    #[test]
    fn starrocks_driver_is_absent_without_the_starrocks_feature() {
        assert!(!dbcanon_drivers::has_driver(DriverKind::StarRocks));
    }

    #[cfg(feature = "mssql")]
    #[test]
    fn mssql_driver_is_registered_with_the_mssql_feature() {
        assert!(dbcanon_drivers::has_driver(DriverKind::Mssql));
    }

    #[cfg(not(feature = "mssql"))]
    #[test]
    fn mssql_driver_is_absent_without_the_mssql_feature() {
        assert!(!dbcanon_drivers::has_driver(DriverKind::Mssql));
    }

    #[test]
    fn scan_forwards_starrocks_fields_to_the_connection_config() {
        let config = ScanConnectionArgs {
            driver: Some("starrocks".to_string()),
            database: Some("analytics".to_string()),
            host: Some("sr.internal".to_string()),
            port: Some(9030),
            username: Some("reader".to_string()),
            name: Some("sr-warehouse".to_string()),
            project: None,
            url: None,
        }
        .into_config()
        .unwrap();
        assert_eq!(config.db_type, DriverKind::StarRocks);
        assert_eq!(config.name, "sr-warehouse");
        assert_eq!(config.database.as_deref(), Some("analytics"));
        assert_eq!(config.host.as_deref(), Some("sr.internal"));
        assert_eq!(config.port, Some(9030));
        assert_eq!(config.username.as_deref(), Some("reader"));
    }

    #[test]
    fn scan_forwards_mssql_fields_and_sqlserver_alias() {
        let config = ScanConnectionArgs {
            driver: Some("mssql".to_string()),
            database: Some("corp".to_string()),
            host: Some("sql.internal".to_string()),
            port: Some(1433),
            username: Some("reader".to_string()),
            name: Some("sqlserver-prod".to_string()),
            project: None,
            url: None,
        }
        .into_config()
        .unwrap();
        assert_eq!(config.db_type, DriverKind::Mssql);
        assert_eq!(config.port, Some(1433));

        let parsed = parse_connection_url(
            "sqlserver://reader@sql.internal:1433/corp?sslmode=require",
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(parsed.target.config.db_type, DriverKind::Mssql);
        assert_eq!(parsed.target.config.port, Some(1433));
        assert_eq!(parsed.ssl_mode.as_deref(), Some("require"));
    }

    #[test]
    fn sqlite_positional_argument_still_builds_a_local_target() {
        let config = ScanConnectionArgs {
            project: Some("fixtures/messy-demo/messy.db".to_string()),
            ..Default::default()
        }
        .into_config()
        .unwrap();
        assert_eq!(config.name, DEFAULT_CONNECTION_NAME);
        assert_eq!(
            config.database.as_deref(),
            Some("fixtures/messy-demo/messy.db")
        );
        assert_eq!(config.host, None);
        assert_eq!(config.port, None);
        assert_eq!(config.username, None);
    }

    #[test]
    fn scan_forwards_doris_fields_to_the_connection_config() {
        let config = ScanConnectionArgs {
            driver: Some("doris".to_string()),
            database: Some("sales".to_string()),
            host: Some("fe.internal".to_string()),
            port: Some(9030),
            username: Some("reader".to_string()),
            name: Some("doris-warehouse".to_string()),
            project: None,
            url: None,
        }
        .into_config()
        .unwrap();
        assert_eq!(config.name, "doris-warehouse");
        assert_eq!(config.database.as_deref(), Some("sales"));
        assert_eq!(config.host.as_deref(), Some("fe.internal"));
        assert_eq!(config.port, Some(9030));
        assert_eq!(config.username.as_deref(), Some("reader"));
    }

    #[test]
    fn explicit_database_wins_over_the_positional_argument() {
        let config = ScanConnectionArgs {
            driver: Some("sqlite".to_string()),
            database: Some("sales".to_string()),
            project: Some("legacy.db".to_string()),
            ..Default::default()
        }
        .into_config()
        .unwrap();
        assert_eq!(config.database.as_deref(), Some("sales"));
    }

    #[test]
    fn scan_requires_a_database() {
        assert!(ScanConnectionArgs::default().into_config().is_err());
    }

    #[cfg(all(feature = "sqlite", feature = "doris"))]
    #[test]
    fn local_path_target_is_claimed_by_sqlite() {
        let target = ConnectionTarget {
            config: ScanConnectionArgs {
                project: Some("fixtures/messy-demo/messy.db".to_string()),
                ..Default::default()
            }
            .into_config()
            .unwrap(),
        };
        assert_eq!(
            dbcanon_drivers::factory_for_target(&target).unwrap().kind(),
            DriverKind::Sqlite
        );
    }

    #[cfg(feature = "doris")]
    #[test]
    fn doris_target_is_claimed_by_the_doris_factory() {
        let target = ConnectionTarget {
            config: ScanConnectionArgs {
                driver: Some("doris".to_string()),
                database: Some("sales".to_string()),
                host: Some("fe.internal".to_string()),
                port: Some(3306),
                username: Some("reader".to_string()),
                name: Some("mysql-mirror".to_string()),
                project: None,
                url: None,
            }
            .into_config()
            .unwrap(),
        };
        assert_eq!(
            dbcanon_drivers::factory_for_target(&target).unwrap().kind(),
            DriverKind::Doris
        );
    }

    #[cfg(feature = "doris")]
    #[test]
    fn doris_target_without_host_or_username_is_rejected() {
        for args in [
            ScanConnectionArgs {
                host: None,
                ..doris_scan_args()
            },
            ScanConnectionArgs {
                username: None,
                ..doris_scan_args()
            },
        ] {
            let target = ConnectionTarget {
                config: args.into_config().unwrap(),
            };
            let factory = dbcanon_drivers::factory_for(DriverKind::Doris).unwrap();
            assert!(factory.create(&target).is_err());
        }
    }

    #[cfg(feature = "doris")]
    fn doris_scan_args() -> ScanConnectionArgs {
        ScanConnectionArgs {
            driver: Some("doris".to_string()),
            database: Some("sales".to_string()),
            host: Some("fe.internal".to_string()),
            port: Some(9030),
            username: Some("reader".to_string()),
            name: Some("doris-warehouse".to_string()),
            project: None,
            url: None,
        }
    }

    #[test]
    fn ask_connection_uses_recorded_target_and_explicit_overrides() {
        let recorded = ProjectConnection {
            db_type: DriverKind::Doris,
            config: ConnectionConfig {
                name: "recorded".to_string(),
                db_type: DriverKind::Doris,
                database: Some("sales".to_string()),
                host: Some("fe.internal".to_string()),
                port: Some(9030),
                username: Some("reader".to_string()),
            },
        };
        let config = AskConnectionArgs {
            username: Some("other".to_string()),
            port: Some(9031),
            ..Default::default()
        }
        .resolve(Some(recorded), DriverKind::Sqlite)
        .unwrap();
        assert_eq!(config.name, "recorded");
        assert_eq!(config.database.as_deref(), Some("sales"));
        assert_eq!(config.host.as_deref(), Some("fe.internal"));
        assert_eq!(config.port, Some(9031));
        assert_eq!(config.username.as_deref(), Some("other"));
        let fresh = AskConnectionArgs {
            database: Some("local.db".to_string()),
            ..Default::default()
        }
        .resolve(None, DriverKind::Sqlite)
        .unwrap();
        assert_eq!(fresh.name, "cli-ask");
        assert_eq!(fresh.database.as_deref(), Some("local.db"));
    }

    #[test]
    fn ask_without_a_recorded_or_explicit_database_is_rejected() {
        let error = AskConnectionArgs::default()
            .resolve(None, DriverKind::Sqlite)
            .unwrap_err();
        assert!(error.contains("--database"), "{error}");
        assert!(error.contains("dbcanon scan"), "{error}");
        let blank = AskConnectionArgs {
            database: Some("   ".to_string()),
            ..Default::default()
        }
        .resolve(None, DriverKind::Sqlite)
        .unwrap_err();
        assert!(blank.contains("--database"), "{blank}");
    }

    #[test]
    fn connection_profile_parses_a_local_sqlite_target() {
        let profile = ConnectionProfile {
            driver: Some("sqlite".to_string()),
            database: Some("fixtures/messy-demo/messy.db".to_string()),
            host: None,
            port: None,
            username: None,
            name: Some("local-profile".to_string()),
        };
        let config = profile.into_config().unwrap();
        assert_eq!(config.db_type, DriverKind::Sqlite);
        assert_eq!(config.name, "local-profile");
        assert_eq!(
            config.database.as_deref(),
            Some("fixtures/messy-demo/messy.db")
        );
    }

    #[test]
    fn connection_profile_doris_keeps_explicit_port_and_display_name() {
        let profile = ConnectionProfile {
            driver: Some("doris".to_string()),
            database: Some("sales".to_string()),
            host: Some("fe.internal".to_string()),
            port: Some(3306),
            username: Some("reader".to_string()),
            name: Some("doris-profile".to_string()),
        };
        let config = profile.into_config().unwrap();
        assert_eq!(config.db_type, DriverKind::Doris);
        assert_eq!(config.name, "doris-profile");
        assert_eq!(config.database.as_deref(), Some("sales"));
        assert_eq!(config.host.as_deref(), Some("fe.internal"));
        assert_eq!(config.port, Some(3306));
        assert_eq!(config.username.as_deref(), Some("reader"));
        let target = ConnectionTarget { config };
        if dbcanon_drivers::has_driver(DriverKind::Doris) {
            assert_eq!(
                dbcanon_drivers::factory_for_target(&target).unwrap().kind(),
                DriverKind::Doris
            );
        }
    }

    #[test]
    fn connection_profile_rejects_missing_or_unsupported_fields() {
        let no_driver = ConnectionProfile {
            driver: None,
            database: Some("sales".to_string()),
            host: None,
            port: None,
            username: None,
            name: None,
        }
        .into_config()
        .unwrap_err();
        assert!(no_driver.contains("driver"), "{no_driver}");
        let no_database = ConnectionProfile {
            driver: Some("sqlite".to_string()),
            database: Some("   ".to_string()),
            host: None,
            port: None,
            username: None,
            name: None,
        }
        .into_config()
        .unwrap_err();
        assert!(no_database.contains("database"), "{no_database}");
        let unsupported = ConnectionProfile {
            driver: Some("oracle".to_string()),
            database: Some("sales".to_string()),
            host: None,
            port: None,
            username: None,
            name: None,
        }
        .into_config()
        .unwrap_err();
        assert!(
            unsupported.contains("unsupported database type"),
            "{unsupported}"
        );
    }

    #[test]
    fn connection_profile_file_rejects_password_and_reports_missing_file() {
        let root = temp_dir("profile-validation");
        fs::create_dir_all(&root).unwrap();
        let missing = load_connection_profile(&root.join("absent.json").to_string_lossy());
        assert!(missing.unwrap_err().contains("not found"));
        let profile = root.join("profile.json");
        fs::write(
            &profile,
            r#"{"driver":"doris","database":"sales","host":"fe","username":"reader","password":"s3cr3t"}"#,
        )
        .unwrap();
        let secret = load_connection_profile(&profile.to_string_lossy()).unwrap_err();
        assert!(secret.contains("password"), "{secret}");
        assert!(secret.contains("environment variable"), "{secret}");
        let broken = root.join("broken.json");
        fs::write(&broken, "{not json").unwrap();
        let invalid = load_connection_profile(&broken.to_string_lossy()).unwrap_err();
        assert!(invalid.contains("not valid JSON"), "{invalid}");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn doris_profile_without_password_environment_reports_the_variable() {
        static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = ENV_LOCK.lock().unwrap();
        let saved = std::env::var(dbcanon_driver_doris::PASSWORD_ENV).ok();
        let saved_legacy = std::env::var(dbcanon_driver_doris::LEGACY_PASSWORD_ENV).ok();
        std::env::remove_var(dbcanon_driver_doris::PASSWORD_ENV);
        std::env::remove_var(dbcanon_driver_doris::LEGACY_PASSWORD_ENV);
        let config = ConnectionProfile {
            driver: Some("doris".to_string()),
            database: Some("sales".to_string()),
            host: Some("fe.internal".to_string()),
            port: Some(9030),
            username: Some("reader".to_string()),
            name: Some("doris-profile".to_string()),
        }
        .into_config()
        .unwrap();
        let target = ConnectionTarget { config };
        let error = dbcanon_driver_doris::DorisConnectSettings::from_target(&target)
            .unwrap_err()
            .to_string();
        if let Some(value) = saved {
            std::env::set_var(dbcanon_driver_doris::PASSWORD_ENV, value);
        }
        if let Some(value) = saved_legacy {
            std::env::set_var(dbcanon_driver_doris::LEGACY_PASSWORD_ENV, value);
        }
        assert!(
            error.contains(dbcanon_driver_doris::PASSWORD_ENV),
            "{error}"
        );
        assert!(error.contains("never from source code"), "{error}");
    }

    #[test]
    fn url_parses_sqlite_paths_and_rejects_memory() {
        let parsed = parse_connection_url(
            "sqlite:///tmp/my%20demo.db",
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(parsed.target.config.db_type, DriverKind::Sqlite);
        assert_eq!(
            parsed.target.config.database.as_deref(),
            Some("/tmp/my demo.db")
        );
        assert_eq!(parsed.target.config.name, DEFAULT_CONNECTION_NAME);
        assert_eq!(parsed.password, None);

        let win = parse_connection_url(
            "sqlite:///C:/work/demo.db",
            Some("win-db"),
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            win.target.config.database.as_deref(),
            Some("C:/work/demo.db")
        );
        assert_eq!(win.target.config.name, "win-db");

        assert!(
            parse_connection_url("sqlite://:memory:", None, None, None, None, None, None).is_err()
        );
        assert!(
            parse_connection_url("sqlite:///:memory:", None, None, None, None, None, None).is_err()
        );
    }

    #[test]
    fn url_parses_network_schemes_passwords_and_sslmode() {
        let pg = parse_connection_url(
            "postgresql://reader:p%40ss%3A123@db.internal:5433/analytics?sslmode=require",
            None,
            Some("postgres"),
            None,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(pg.target.config.db_type, DriverKind::Postgres);
        assert_eq!(pg.target.config.host.as_deref(), Some("db.internal"));
        assert_eq!(pg.target.config.port, Some(5433));
        assert_eq!(pg.target.config.database.as_deref(), Some("analytics"));
        assert_eq!(pg.target.config.username.as_deref(), Some("reader"));
        assert_eq!(pg.target.config.name, DEFAULT_CONNECTION_NAME);
        assert_eq!(pg.password.as_deref(), Some("p@ss:123"));
        assert_eq!(pg.ssl_mode.as_deref(), Some("require"));
        let serialized = serde_json::to_string(&pg.target.config).unwrap();
        assert!(!serialized.contains("p@ss:123"));
        assert!(!serialized.contains("p%40ss"));

        let empty_pw = parse_connection_url(
            "mysql://reader:@127.0.0.1/sales",
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(empty_pw.target.config.db_type, DriverKind::Mysql);
        assert_eq!(empty_pw.password.as_deref(), Some(""));

        let no_pw = parse_connection_url(
            "doris://reader@fe.internal:9030/sales",
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(no_pw.target.config.db_type, DriverKind::Doris);
        assert_eq!(no_pw.password, None);
    }

    #[test]
    fn malformed_urls_with_passwords_never_leak_secrets() {
        let secret = "SuperSecret!987";
        let cases = [
            (format!("postgres://alice:{secret}@:99999/db"), None),
            (format!("mysql://bob:{secret}@db.internal:abc/sales"), None),
            (format!("mysql://carol:{secret}@/sales"), None),
            (format!("postgres://dave:{secret}@db.internal/"), None),
            (
                format!("mysql://eve:{secret}@db.internal/sales?sslmode=bogus"),
                None,
            ),
            (
                format!("postgres://frank:{secret}@db.internal/analytics"),
                Some("mysql"),
            ),
            (format!("oracle://grace:{secret}@db.internal/orcl"), None),
        ];
        for (url, driver_override) in cases {
            let err = parse_connection_url(&url, None, driver_override, None, None, None, None)
                .unwrap_err();
            assert!(
                !err.contains(secret),
                "secret leaked in error message for {url}: {err}"
            );
            assert!(
                err.contains("***") || err.contains("invalid") || err.contains("unsupported"),
                "{err}"
            );
        }
    }

    #[test]
    fn malformed_urls_with_slash_question_or_hash_in_password_never_leak_secrets() {
        for (url, secret) in [
            ("postgres://alice:my/PassSecret@host/db", "my/PassSecret"),
            ("postgres://alice:my?PassSecret@host/db", "my?PassSecret"),
            ("postgres://alice:my#PassSecret@host/db", "my#PassSecret"),
            (
                "postgres://alice:my?Pass=Secret@host/db?sslmode=bogus",
                "my?Pass=Secret",
            ),
            (
                "mysql://bob:my/PassSecret@badhost:abc/sales",
                "my/PassSecret",
            ),
        ] {
            let masked = mask_url_credentials(url);
            assert!(
                !masked.contains(secret) && !masked.contains("PassSecret"),
                "secret leaked in mask_url_credentials for {url}: {masked}"
            );
            let err = parse_connection_url(url, None, None, None, None, None, None).unwrap_err();
            assert!(
                !err.contains(secret) && !err.contains("PassSecret"),
                "secret leaked in parse_connection_url error for {url}: {err}"
            );
        }
        assert_eq!(
            mask_url_credentials("postgres://host:5432/db?email=a@b.com"),
            "postgres://host:5432/db?email=a@b.com"
        );
    }
}
