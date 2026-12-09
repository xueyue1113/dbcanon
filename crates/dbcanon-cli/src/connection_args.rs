use std::fs;
use std::sync::Arc;

use dbcanon_types::{ConnectionConfig, ConnectionTarget, DriverKind};
#[cfg(any(feature = "ai", test))]
use dbcanon_core::project::ProjectConnection;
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
        if self.url.is_some() {
            return Err("connection --url parsing is not implemented yet".to_string());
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
            return Err("connection --url parsing is not implemented yet".to_string());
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
                        "scan requires an explicit database type: pass --driver sqlite, mysql, postgres or doris; only a legacy positional SQLite path implies sqlite"
                            .to_string(),
                    )
                }
            }
        }
    }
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
        "db_type={} has no registered driver in this binary; rebuild with --features doris for a Doris target, --features mysql for MySQL, --features postgres for PostgreSQL, or --features sqlite for a local file",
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
        std::env::temp_dir().join(format!("dbcanon-cli-{label}-{}-{nanos}", std::process::id()))
    }

    #[test]
    fn registered_drivers_match_enabled_features() {
        let kinds: Vec<DriverKind> = registered_driver_factories()
            .iter()
            .map(|factory| factory.kind())
            .collect();
        #[allow(unused_mut)]
        let mut expected = Vec::new();
        #[cfg(feature = "sqlite")]
        expected.push(DriverKind::Sqlite);
        #[cfg(feature = "doris")]
        expected.push(DriverKind::Doris);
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

    #[test]
    fn the_empty_mysql_shell_is_never_registered() {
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
            .expect("a mysql target must not reach any registered driver");
        assert!(error.to_string().contains("db_type=mysql"), "{error}");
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
        assert!(error.contains(dbcanon_driver_doris::PASSWORD_ENV), "{error}");
        assert!(error.contains("never from source code"), "{error}");
    }
}
