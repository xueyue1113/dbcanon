use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use dbcanon_driver::Driver;
use dbcanon_types::connection::{
    ConnectionProfile, ConnectionTestResult, ConnectionTypeDescriptor, FieldKind, FormField,
    FormKind, RuntimeMode, SupportLevel,
};
use dbcanon_types::{ConnectionConfig, DbCanonError, DriverKind};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::secrets::SecretCodec;

pub const DB_FILE: &str = "dbcanon.db";
pub const LEGACY_DB_FILE: &str = "gov.db";
pub const PASSWORD_KEY: &str = "password";
pub const DATA_DIR_ENV: &str = "DBCANON_DATA_DIR";
pub const LEGACY_DATA_DIR_ENV: &str = "GOV_DATA_DIR";
pub const LEGACY_PASSWORD_ENV: &str = "DBCANON_DORIS_PASSWORD";
pub const DRAFT_CONNECTION_ID: &str = "draft";
pub const META_FILE: &str = "connection-meta.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ConnectionMeta {
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub schemas: Vec<String>,
    #[serde(default)]
    pub excluded_tables: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConnectionMetaEntry {
    pub connection_id: String,
    pub color: String,
    pub group: String,
    pub schemas: Vec<String>,
    pub excluded_tables: Vec<String>,
}

fn meta_path(data_dir: &Path) -> PathBuf {
    data_dir.join(META_FILE)
}

fn read_meta_map(data_dir: &Path) -> std::collections::BTreeMap<String, ConnectionMeta> {
    std::fs::read_to_string(meta_path(data_dir))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write_meta_map(
    data_dir: &Path,
    map: &std::collections::BTreeMap<String, ConnectionMeta>,
) -> Result<(), DbCanonError> {
    std::fs::create_dir_all(data_dir).map_err(|error| DbCanonError::Io(error.to_string()))?;
    let text = serde_json::to_string_pretty(map)
        .map_err(|error| DbCanonError::Parse(format!("connection meta failed: {error}")))?;
    let path = meta_path(data_dir);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or(0);
    let temp = path.with_extension(format!("json.tmp.{}.{}", std::process::id(), nanos));
    std::fs::write(&temp, &text).map_err(|error| DbCanonError::Io(error.to_string()))?;
    if let Err(first_err) = std::fs::rename(&temp, &path) {
        if path.exists() {
            let _ = std::fs::remove_file(&path);
            if let Err(second_err) = std::fs::rename(&temp, &path) {
                let _ = std::fs::remove_file(&temp);
                return Err(DbCanonError::Io(second_err.to_string()));
            }
        } else {
            let _ = std::fs::remove_file(&temp);
            return Err(DbCanonError::Io(first_err.to_string()));
        }
    }
    Ok(())
}

pub fn meta_for(data_dir: &Path, connection_id: &str) -> ConnectionMeta {
    read_meta_map(data_dir)
        .remove(connection_id)
        .unwrap_or_default()
}

pub fn matches_glob(pattern: &str, value: &str) -> bool {
    let pattern: Vec<char> = pattern.trim().chars().collect();
    let value: Vec<char> = value.chars().collect();
    let (mut p, mut v) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut mark = 0usize;
    while v < value.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p].eq_ignore_ascii_case(&value[v])) {
            p += 1;
            v += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            mark = v;
            p += 1;
        } else if let Some(star_index) = star {
            p = star_index + 1;
            mark += 1;
            v = mark;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == '*' {
        p += 1;
    }
    p == pattern.len()
}

pub fn scope_allows(meta: &ConnectionMeta, table_name: &str) -> bool {
    let (schema, bare) = match table_name.rsplit_once('.') {
        Some((schema, bare)) => (schema, bare),
        None => ("", table_name),
    };
    if !meta.schemas.is_empty()
        && !meta
            .schemas
            .iter()
            .any(|item| item.eq_ignore_ascii_case(schema) || item.eq_ignore_ascii_case(table_name))
    {
        return false;
    }
    !meta
        .excluded_tables
        .iter()
        .any(|pattern| matches_glob(pattern, bare) || matches_glob(pattern, table_name))
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConnectionMetaInput {
    pub connection_id: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub schemas: Vec<String>,
    #[serde(default)]
    pub excluded_tables: Vec<String>,
}

#[tauri::command]
pub fn connection_meta_list() -> Result<Vec<ConnectionMetaEntry>, String> {
    crate::command_result(|| {
        let map = read_meta_map(&app_data_dir());
        Ok(map
            .into_iter()
            .map(|(connection_id, meta)| ConnectionMetaEntry {
                connection_id,
                color: meta.color,
                group: meta.group,
                schemas: meta.schemas,
                excluded_tables: meta.excluded_tables,
            })
            .collect())
    })
}

#[tauri::command]
pub fn connection_meta_save(input: ConnectionMetaInput) -> Result<ConnectionMetaEntry, String> {
    crate::command_result(|| {
        let id = input.connection_id.trim().to_string();
        if id.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "connection id is required".to_string(),
            ));
        }
        let meta = ConnectionMeta {
            color: input.color.trim().to_string(),
            group: input.group.trim().to_string(),
            schemas: input
                .schemas
                .iter()
                .map(|item| item.trim().to_string())
                .filter(|item| !item.is_empty())
                .collect(),
            excluded_tables: input
                .excluded_tables
                .iter()
                .map(|item| item.trim().to_string())
                .filter(|item| !item.is_empty())
                .collect(),
        };
        let mut map = read_meta_map(&app_data_dir());
        map.insert(id.clone(), meta.clone());
        write_meta_map(&app_data_dir(), &map)?;
        Ok(ConnectionMetaEntry {
            connection_id: id,
            color: meta.color,
            group: meta.group,
            schemas: meta.schemas,
            excluded_tables: meta.excluded_tables,
        })
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConnectionSaveInput {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: String,
    pub driver: String,
    #[serde(default)]
    pub project_root: String,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub database: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub sqlite_path: Option<String>,
    #[serde(default)]
    pub sql_directory: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConnectionSaveResult {
    pub connection: ConnectionProfile,
}

fn draft_profile(input: &ConnectionSaveInput) -> Result<ConnectionProfile, DbCanonError> {
    let type_key = input.driver.trim().to_lowercase();
    if type_key.is_empty() {
        return Err(DbCanonError::InvalidInput("driver is required".to_string()));
    }
    Ok(ConnectionProfile {
        id: DRAFT_CONNECTION_ID.to_string(),
        name: input.name.trim().to_string(),
        type_key,
        project_root: input.project_root.trim().to_string(),
        host: clean_text(input.host.clone()),
        port: input.port,
        database: clean_text(input.database.clone()),
        username: clean_text(input.username.clone()),
        sqlite_path: clean_text(input.sqlite_path.clone()),
        sql_directory: clean_text(input.sql_directory.clone()),
        ssl: false,
        read_only: true,
        save_password: false,
        has_password: false,
        created_at: String::new(),
        updated_at: String::new(),
    })
}

#[tauri::command]
pub fn connection_test_draft(input: ConnectionSaveInput) -> Result<ConnectionTestResult, String> {
    crate::command_result(|| {
        let profile = draft_profile(&input)?;
        Ok(run_test(&profile, input.password.as_deref()))
    })
}

pub fn app_data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os(DATA_DIR_ENV).filter(|value| !value.is_empty()) {
        return PathBuf::from(dir);
    }
    if let Some(dir) = std::env::var_os(LEGACY_DATA_DIR_ENV).filter(|value| !value.is_empty()) {
        return PathBuf::from(dir);
    }
    if let Some(dir) = std::env::var_os("APPDATA") {
        return PathBuf::from(dir).join("dbcanon");
    }
    if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(dir).join("dbcanon");
    }
    PathBuf::from(".dbcanon")
}

fn sanitize_workspace_slug(raw: Option<&str>) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    if let Some(text) = raw {
        for ch in text.trim().chars() {
            if slug.len() >= 48 {
                break;
            }
            if ch.is_ascii_alphanumeric() {
                slug.push(ch.to_ascii_lowercase());
                last_dash = false;
            } else if matches!(ch, '-' | '_' | ' ' | '.') && !slug.is_empty() && !last_dash {
                slug.push('-');
                last_dash = true;
            }
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "workspace".to_string()
    } else {
        slug
    }
}

fn create_default_project_dir(data_dir: &Path, name: Option<&str>) -> Result<PathBuf, String> {
    let slug = sanitize_workspace_slug(name);
    let dir = data_dir.join("workspaces").join(slug);
    std::fs::create_dir_all(&dir).map_err(|e| format!("failed to create project dir: {e}"))?;
    Ok(dir)
}

#[tauri::command]
pub fn default_project_dir(name: Option<String>) -> Result<String, String> {
    let dir = create_default_project_dir(&app_data_dir(), name.as_deref())?;
    Ok(dir.to_string_lossy().to_string())
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0)
}

fn field(
    key: &str,
    label: &str,
    kind: FieldKind,
    required: bool,
    default: Option<&str>,
    secret: bool,
) -> FormField {
    FormField {
        key: key.to_string(),
        label: label.to_string(),
        kind,
        required,
        default: default.map(str::to_string),
        secret,
        placeholder: None,
    }
}

fn network_fields(default_port: Option<u16>) -> Vec<FormField> {
    let port_default = default_port.map(|port| port.to_string());
    vec![
        field("host", "主机", FieldKind::Text, true, None, false),
        field(
            "port",
            "端口",
            FieldKind::Number,
            true,
            port_default.as_deref(),
            false,
        ),
        field("database", "数据库", FieldKind::Text, false, None, false),
        field("username", "用户名", FieldKind::Text, true, None, false),
        field("password", "密码", FieldKind::Password, true, None, true),
    ]
}

fn descriptor(
    key: &str,
    label: &str,
    default_port: Option<u16>,
    form_kind: FormKind,
    fields: Vec<FormField>,
    enabled: bool,
) -> ConnectionTypeDescriptor {
    let required_fields = fields
        .iter()
        .filter(|item| item.required)
        .map(|item| item.key.clone())
        .collect::<Vec<_>>();
    ConnectionTypeDescriptor {
        key: key.to_string(),
        label: label.to_string(),
        default_port,
        form_kind,
        runtime_mode: if form_kind == FormKind::File {
            RuntimeMode::File
        } else {
            RuntimeMode::Native
        },
        support_level: SupportLevel::Operate,
        local_file: form_kind == FormKind::File,
        required_fields,
        fields,
        capabilities: vec![
            "queryExecution".to_string(),
            "metadataBrowse".to_string(),
            "objectBrowser".to_string(),
        ],
        enabled,
        note: if enabled {
            None
        } else {
            Some("驱动尚未启用，可保存配置但暂不能读取或测试".to_string())
        },
    }
}

pub fn connection_catalog() -> Vec<ConnectionTypeDescriptor> {
    vec![
        descriptor(
            "sqlite",
            "SQLite",
            None,
            FormKind::File,
            vec![
                field(
                    "sqlite_path",
                    "SQLite 文件",
                    FieldKind::Path,
                    false,
                    None,
                    false,
                ),
                field(
                    "sql_directory",
                    "SQL 来源目录（可选）",
                    FieldKind::Text,
                    false,
                    None,
                    false,
                ),
            ],
            cfg!(feature = "sqlite"),
        ),
        descriptor(
            "mysql",
            "MySQL",
            Some(3306),
            FormKind::Standard,
            network_fields(Some(3306)),
            cfg!(feature = "mysql"),
        ),
        descriptor(
            "postgres",
            "PostgreSQL",
            Some(5432),
            FormKind::Standard,
            network_fields(Some(5432)),
            cfg!(feature = "postgres"),
        ),
        descriptor(
            "doris",
            "Apache Doris",
            Some(9030),
            FormKind::Standard,
            network_fields(Some(9030)),
            cfg!(feature = "doris"),
        ),
        descriptor(
            "starrocks",
            "StarRocks",
            Some(9030),
            FormKind::Standard,
            network_fields(Some(9030)),
            cfg!(feature = "starrocks"),
        ),
        descriptor(
            "clickhouse",
            "ClickHouse",
            Some(8123),
            FormKind::Standard,
            network_fields(Some(8123)),
            cfg!(feature = "clickhouse"),
        ),
        descriptor(
            "mssql",
            "SQL Server",
            Some(1433),
            FormKind::Standard,
            mssql_fields(),
            cfg!(feature = "mssql"),
        ),
    ]
}

fn mssql_fields() -> Vec<FormField> {
    let mut fields = network_fields(Some(1433));
    fields.push(field(
        "schema",
        "默认 Schema（可选）",
        FieldKind::Text,
        false,
        Some("dbo"),
        false,
    ));
    fields.push(field(
        "ssl_mode",
        "SSL 模式（可选）",
        FieldKind::Text,
        false,
        Some("prefer"),
        false,
    ));
    fields
}

pub struct ConnectionStore {
    conn: Connection,
}

impl ConnectionStore {
    pub fn open(data_dir: &Path) -> Result<Self, DbCanonError> {
        std::fs::create_dir_all(data_dir).map_err(|error| DbCanonError::Io(error.to_string()))?;
        let path = data_dir.join(DB_FILE);
        let conn = Connection::open(&path).map_err(sql_error)?;
        Self::ensure_schema(&conn)?;
        Ok(Self { conn })
    }

    pub fn open_for_read(data_dir: &Path) -> Result<Self, DbCanonError> {
        let primary = data_dir.join(DB_FILE);
        if primary.is_file() {
            return Self::open(data_dir);
        }
        if let Some(legacy) = legacy_db_path(data_dir) {
            if legacy.is_file() {
                let conn = Connection::open_with_flags(
                    &legacy,
                    rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
                )
                .map_err(sql_error)?;
                return Ok(Self { conn });
            }
        }
        Self::open(data_dir)
    }

    fn ensure_schema(conn: &Connection) -> Result<(), DbCanonError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS connections (
                 id TEXT PRIMARY KEY,
                 type_key TEXT NOT NULL,
                 config_json TEXT NOT NULL,
                 created_at TEXT NOT NULL,
                 updated_at TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS connection_secrets (
                 connection_id TEXT NOT NULL,
                 key TEXT NOT NULL,
                 secret_enc TEXT NOT NULL,
                 PRIMARY KEY (connection_id, key)
             );
             CREATE TABLE IF NOT EXISTS connect_history (
                 connection_id TEXT PRIMARY KEY,
                 last_used_at TEXT NOT NULL
             );",
        )
        .map_err(sql_error)
    }

    pub fn list(&self) -> Result<Vec<ConnectionProfile>, DbCanonError> {
        let mut statement = self
            .conn
            .prepare("SELECT config_json FROM connections ORDER BY updated_at DESC")
            .map_err(sql_error)?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(sql_error)?;
        let mut profiles = Vec::new();
        for row in rows {
            let json = row.map_err(sql_error)?;
            let mut profile: ConnectionProfile = serde_json::from_str(&json).map_err(|error| {
                DbCanonError::Parse(format!("connection config is corrupt: {error}"))
            })?;
            profile.has_password = self.has_secret(&profile.id, PASSWORD_KEY)?;
            profiles.push(profile);
        }
        Ok(profiles)
    }

    pub fn get(&self, id: &str) -> Result<Option<ConnectionProfile>, DbCanonError> {
        let json = match self
            .conn
            .query_row(
                "SELECT config_json FROM connections WHERE id = ?1",
                params![id],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(sql_error)?
        {
            Some(json) => json,
            None => return Ok(None),
        };
        let mut profile: ConnectionProfile = serde_json::from_str(&json).map_err(|error| {
            DbCanonError::Parse(format!("connection config is corrupt: {error}"))
        })?;
        profile.has_password = self.has_secret(&profile.id, PASSWORD_KEY)?;
        Ok(Some(profile))
    }

    pub fn save(&self, mut profile: ConnectionProfile) -> Result<ConnectionProfile, DbCanonError> {
        let existing_created = self
            .conn
            .query_row(
                "SELECT created_at FROM connections WHERE id = ?1",
                params![profile.id],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(sql_error)?;
        let now = now_millis().to_string();
        if let Some(created) = existing_created {
            if profile.created_at.is_empty() {
                profile.created_at = created;
            }
        } else if profile.created_at.is_empty() {
            profile.created_at = now.clone();
        }
        profile.updated_at = now;
        let stored = ConnectionProfile {
            has_password: false,
            ..profile.clone()
        };
        let config_json = serde_json::to_string(&stored)
            .map_err(|error| DbCanonError::Parse(error.to_string()))?;
        self.conn
            .execute(
                "INSERT INTO connections (id, type_key, config_json, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET
                     type_key = excluded.type_key,
                     config_json = excluded.config_json,
                     updated_at = excluded.updated_at",
                params![
                    profile.id,
                    profile.type_key,
                    config_json,
                    profile.created_at,
                    profile.updated_at
                ],
            )
            .map_err(sql_error)?;
        profile.has_password = self.has_secret(&profile.id, PASSWORD_KEY)?;
        Ok(profile)
    }

    pub fn delete(&self, id: &str) -> Result<(), DbCanonError> {
        self.conn
            .execute("DELETE FROM connections WHERE id = ?1", params![id])
            .map_err(sql_error)?;
        self.conn
            .execute(
                "DELETE FROM connection_secrets WHERE connection_id = ?1",
                params![id],
            )
            .map_err(sql_error)?;
        Ok(())
    }

    pub fn set_secret(
        &self,
        id: &str,
        key: &str,
        codec: &SecretCodec,
        value: &str,
    ) -> Result<(), DbCanonError> {
        if value.trim().is_empty() {
            return self.delete_secret(id, key);
        }
        let envelope = codec.encrypt(id, key, value)?;
        self.conn
            .execute(
                "INSERT INTO connection_secrets (connection_id, key, secret_enc)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(connection_id, key) DO UPDATE SET secret_enc = excluded.secret_enc",
                params![id, key, envelope],
            )
            .map_err(sql_error)?;
        Ok(())
    }

    pub fn get_secret(
        &self,
        id: &str,
        key: &str,
        codec: &SecretCodec,
    ) -> Result<Option<String>, DbCanonError> {
        let envelope = self
            .conn
            .query_row(
                "SELECT secret_enc FROM connection_secrets WHERE connection_id = ?1 AND key = ?2",
                params![id, key],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(sql_error)?;
        match envelope {
            Some(envelope) => Ok(Some(codec.decrypt(id, key, &envelope)?)),
            None => Ok(None),
        }
    }

    pub fn delete_secret(&self, id: &str, key: &str) -> Result<(), DbCanonError> {
        self.conn
            .execute(
                "DELETE FROM connection_secrets WHERE connection_id = ?1 AND key = ?2",
                params![id, key],
            )
            .map_err(sql_error)?;
        Ok(())
    }

    fn has_secret(&self, id: &str, key: &str) -> Result<bool, DbCanonError> {
        let count: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(1) FROM connection_secrets WHERE connection_id = ?1 AND key = ?2",
                params![id, key],
                |row| row.get(0),
            )
            .map_err(sql_error)?;
        Ok(count > 0)
    }
}

fn legacy_db_path(data_dir: &Path) -> Option<PathBuf> {
    let dir_name = data_dir.file_name().and_then(|name| name.to_str())?;
    if dir_name == "dbcanon" {
        return Some(data_dir.with_file_name("gov").join(LEGACY_DB_FILE));
    }
    if dir_name == ".dbcanon" {
        return Some(data_dir.with_file_name(".gov").join(LEGACY_DB_FILE));
    }
    None
}

pub fn migrate_legacy_connections(data_dir: &Path) -> Result<usize, DbCanonError> {
    let Some(legacy) = legacy_db_path(data_dir) else {
        return Ok(0);
    };
    if !legacy.is_file() {
        return Ok(0);
    }
    if legacy == data_dir.join(DB_FILE) {
        return Ok(0);
    }
    std::fs::create_dir_all(data_dir).map_err(|error| DbCanonError::Io(error.to_string()))?;
    let primary_path = data_dir.join(DB_FILE);
    let primary = Connection::open(&primary_path).map_err(sql_error)?;
    ConnectionStore::ensure_schema(&primary)?;
    let existing: i64 = primary
        .query_row("SELECT COUNT(*) FROM connections", [], |row| row.get(0))
        .map_err(sql_error)?;
    if existing > 0 {
        return Ok(0);
    }
    let legacy_conn =
        Connection::open_with_flags(&legacy, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(sql_error)?;
    let mut imported = 0usize;
    {
        let mut statement = legacy_conn
            .prepare("SELECT id, type_key, config_json, created_at, updated_at FROM connections")
            .map_err(sql_error)?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })
            .map_err(sql_error)?;
        for row in rows {
            let (id, type_key, config_json, created_at, updated_at) = row.map_err(sql_error)?;
            primary
                .execute(
                    "INSERT OR IGNORE INTO connections (id, type_key, config_json, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![id, type_key, config_json, created_at, updated_at],
                )
                .map_err(sql_error)?;
            imported += 1;
        }
    }
    {
        let mut statement = legacy_conn
            .prepare("SELECT connection_id, key, secret_enc FROM connection_secrets")
            .map_err(sql_error)?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(sql_error)?;
        for row in rows {
            let (connection_id, key, secret_enc) = row.map_err(sql_error)?;
            primary
                .execute(
                    "INSERT OR IGNORE INTO connection_secrets (connection_id, key, secret_enc) VALUES (?1, ?2, ?3)",
                    params![connection_id, key, secret_enc],
                )
                .map_err(sql_error)?;
        }
    }
    if let Ok(mut statement) =
        legacy_conn.prepare("SELECT connection_id, last_used_at FROM connect_history")
    {
        if let Ok(rows) = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        }) {
            for row in rows.flatten() {
                let _ = primary.execute(
                    "INSERT OR IGNORE INTO connect_history (connection_id, last_used_at) VALUES (?1, ?2)",
                    params![row.0, row.1],
                );
            }
        }
    }
    Ok(imported)
}

fn sql_error(error: rusqlite::Error) -> DbCanonError {
    DbCanonError::Database(error.to_string())
}

use rusqlite::OptionalExtension;

pub fn profile_to_config(profile: &ConnectionProfile) -> Result<ConnectionConfig, DbCanonError> {
    let db_type = DriverKind::parse(&profile.type_key)?;
    Ok(ConnectionConfig {
        name: if profile.name.trim().is_empty() {
            db_type.as_str().to_string()
        } else {
            profile.name.clone()
        },
        db_type,
        database: match db_type {
            DriverKind::Sqlite => profile.sqlite_path.clone(),
            DriverKind::Doris
            | DriverKind::StarRocks
            | DriverKind::Mysql
            | DriverKind::Postgres
            | DriverKind::ClickHouse
            | DriverKind::Mssql => profile.database.clone(),
        },
        host: profile.host.clone(),
        port: profile.port,
        username: profile.username.clone(),
    })
}

pub fn build_driver(
    config: &ConnectionConfig,
    password: Option<&str>,
) -> Result<Arc<dyn Driver>, DbCanonError> {
    let _ = password;
    match config.db_type {
        #[cfg(feature = "sqlite")]
        DriverKind::Sqlite => Ok(Arc::new(dbcanon_driver_sqlite::SqliteDriver::new(
            config.clone(),
        )?)),
        #[cfg(feature = "mysql")]
        DriverKind::Mysql => {
            let resolved_password = password
                .map(str::to_string)
                .or_else(|| env_password("DBCANON_MYSQL_PASSWORD"))
                .unwrap_or_default();
            let settings = dbcanon_driver_mysql::MysqlConnectSettings::new(
                config.host.as_deref().unwrap_or_default(),
                config
                    .port
                    .unwrap_or(dbcanon_driver_mysql::MYSQL_DEFAULT_PORT),
                config.database.as_deref().unwrap_or_default(),
                config.username.as_deref().unwrap_or_default(),
                &resolved_password,
            )?;
            Ok(Arc::new(dbcanon_driver_mysql::MysqlDriver::new(settings)))
        }
        #[cfg(feature = "postgres")]
        DriverKind::Postgres => {
            let resolved_password = password
                .map(str::to_string)
                .or_else(|| env_password("DBCANON_POSTGRES_PASSWORD"))
                .unwrap_or_default();
            let settings = dbcanon_driver_postgres::PostgresConnectSettings::new(
                config.host.as_deref().unwrap_or_default(),
                config
                    .port
                    .unwrap_or(dbcanon_driver_postgres::POSTGRES_DEFAULT_PORT),
                config.database.as_deref().unwrap_or_default(),
                config.username.as_deref().unwrap_or_default(),
                &resolved_password,
            )?;
            Ok(Arc::new(dbcanon_driver_postgres::PostgresDriver::new(
                settings,
            )))
        }
        #[cfg(feature = "doris")]
        DriverKind::Doris => {
            let resolved_password = password
                .map(str::to_string)
                .or_else(|| {
                    env_password("DBCANON_DORIS_PASSWORD")
                        .or_else(|| env_password("GOV_DORIS_PASSWORD"))
                })
                .unwrap_or_default();
            let settings = dbcanon_driver_doris::DorisConnectSettings::new(
                config.host.as_deref().unwrap_or_default(),
                config.port.unwrap_or(dbcanon_driver_doris::DORIS_FE_PORT),
                config.database.as_deref().unwrap_or_default(),
                config.username.as_deref().unwrap_or_default(),
                &resolved_password,
            )?;
            Ok(Arc::new(dbcanon_driver_doris::DorisDriver::new(settings)))
        }
        #[cfg(feature = "starrocks")]
        DriverKind::StarRocks => {
            let resolved_password = password
                .map(str::to_string)
                .or_else(|| env_password(dbcanon_driver_starrocks::PASSWORD_ENV))
                .unwrap_or_default();
            let settings = dbcanon_driver_starrocks::StarRocksConnectSettings::new(
                config.host.as_deref().unwrap_or_default(),
                config
                    .port
                    .unwrap_or(dbcanon_driver_starrocks::STARROCKS_FE_PORT),
                config.database.as_deref().unwrap_or_default(),
                config.username.as_deref().unwrap_or_default(),
                &resolved_password,
            )?;
            Ok(Arc::new(dbcanon_driver_starrocks::StarRocksDriver::new(
                settings,
            )))
        }
        #[cfg(feature = "clickhouse")]
        DriverKind::ClickHouse => {
            let resolved_password = password
                .map(str::to_string)
                .or_else(|| env_password("DBCANON_CLICKHOUSE_PASSWORD"))
                .unwrap_or_default();
            let settings = dbcanon_driver_clickhouse::ClickHouseConnectSettings::new(
                config.host.as_deref().unwrap_or_default(),
                config
                    .port
                    .unwrap_or(dbcanon_driver_clickhouse::CLICKHOUSE_HTTP_PORT),
                config.database.as_deref().unwrap_or("default"),
                config.username.as_deref().unwrap_or("default"),
                &resolved_password,
            )?;
            Ok(Arc::new(dbcanon_driver_clickhouse::ClickHouseDriver::new(
                settings,
            )))
        }
        #[cfg(feature = "mssql")]
        DriverKind::Mssql => {
            let resolved_password = password
                .map(str::to_string)
                .or_else(|| env_password(dbcanon_driver_mssql::PASSWORD_ENV))
                .unwrap_or_default();
            let settings = dbcanon_driver_mssql::MssqlConnectSettings::new(
                config.host.as_deref().unwrap_or_default(),
                config
                    .port
                    .unwrap_or(dbcanon_driver_mssql::MSSQL_DEFAULT_PORT),
                config.database.as_deref().unwrap_or_default(),
                config.username.as_deref().unwrap_or_default(),
                &resolved_password,
            )?;
            Ok(Arc::new(dbcanon_driver_mssql::MssqlDriver::new(settings)))
        }
        #[allow(unreachable_patterns)]
        other => Err(DbCanonError::Unsupported(format!(
            "驱动尚未启用: {}",
            other.as_str()
        ))),
    }
}

#[cfg(any(
    feature = "mysql",
    feature = "postgres",
    feature = "doris",
    feature = "starrocks",
    feature = "clickhouse",
    feature = "mssql"
))]
fn env_password(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

fn is_driver_enabled(kind: DriverKind) -> bool {
    match kind {
        DriverKind::Sqlite => cfg!(feature = "sqlite"),
        DriverKind::Mysql => cfg!(feature = "mysql"),
        DriverKind::Postgres => cfg!(feature = "postgres"),
        DriverKind::Doris => cfg!(feature = "doris"),
        DriverKind::StarRocks => cfg!(feature = "starrocks"),
        DriverKind::ClickHouse => cfg!(feature = "clickhouse"),
        DriverKind::Mssql => cfg!(feature = "mssql"),
    }
}

pub fn run_test(profile: &ConnectionProfile, password: Option<&str>) -> ConnectionTestResult {
    let Ok(db_type) = DriverKind::parse(&profile.type_key) else {
        return ConnectionTestResult::failure(format!("驱动尚未启用: {}", profile.type_key));
    };
    if !is_driver_enabled(db_type) {
        return ConnectionTestResult::failure(format!("驱动尚未启用: {}", profile.type_key));
    }
    let config = match profile_to_config(profile) {
        Ok(config) => config,
        Err(error) => return ConnectionTestResult::failure(error.to_string()),
    };
    if config.db_type == DriverKind::Doris {
        let provided = password.map(str::trim).unwrap_or_default();
        if provided.is_empty() {
            return ConnectionTestResult::failure(
                "该连接尚未保存密码，请在连接设置中填写密码后重试",
            );
        }
    }
    let driver = match build_driver(&config, password) {
        Ok(driver) => driver,
        Err(error) => return ConnectionTestResult::failure(error.to_string()),
    };
    match tauri::async_runtime::block_on(driver.test()) {
        Ok(status) => ConnectionTestResult {
            ok: status.ok,
            status: if status.ok {
                "ok".to_string()
            } else {
                "failed".to_string()
            },
            message: status.message,
            info: None,
        },
        Err(error) => ConnectionTestResult::failure(error.to_string()),
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct LegacyConnectionForm {
    #[serde(default)]
    pub project_root: String,
    #[serde(default)]
    pub driver: String,
    #[serde(default)]
    pub sqlite_path: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub database: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub sql_directory: String,
    #[serde(default)]
    pub credential_env: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LegacyConnectionProfile {
    pub name: String,
    #[serde(default)]
    pub id: Option<String>,
    pub form: LegacyConnectionForm,
}

fn optional_text(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn legacy_password(credential_env: &str) -> Option<String> {
    let name = if credential_env.trim().is_empty() {
        LEGACY_PASSWORD_ENV
    } else {
        credential_env.trim()
    };
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub fn import_legacy(
    data_dir: &Path,
    profiles: &[LegacyConnectionProfile],
) -> Result<usize, DbCanonError> {
    let store = ConnectionStore::open(data_dir)?;
    let needs_secret = profiles.iter().any(|profile| {
        profile.form.driver.eq_ignore_ascii_case("doris")
            && legacy_password(&profile.form.credential_env).is_some()
    });
    let codec = if needs_secret {
        Some(SecretCodec::from_provider(
            &crate::secrets::KeyringKeyProvider::default_store(),
        )?)
    } else {
        None
    };
    let mut imported = 0usize;
    for (index, profile) in profiles.iter().enumerate() {
        let id = profile
            .id
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| format!("imported-{}", index + 1));
        if store.get(&id)?.is_some() {
            continue;
        }
        let type_key = profile.form.driver.trim().to_lowercase();
        let saved = ConnectionProfile {
            id: id.clone(),
            name: if profile.name.trim().is_empty() {
                type_key.clone()
            } else {
                profile.name.clone()
            },
            type_key: type_key.clone(),
            project_root: profile.form.project_root.clone(),
            host: optional_text(&profile.form.host),
            port: profile.form.port,
            database: optional_text(&profile.form.database),
            username: optional_text(&profile.form.username),
            sqlite_path: optional_text(&profile.form.sqlite_path),
            sql_directory: optional_text(&profile.form.sql_directory),
            ssl: false,
            read_only: true,
            save_password: true,
            has_password: false,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let saved = store.save(saved)?;
        if type_key == "doris" {
            if let (Some(codec), Some(password)) =
                (&codec, legacy_password(&profile.form.credential_env))
            {
                store.set_secret(&saved.id, PASSWORD_KEY, codec, &password)?;
            }
        }
        imported += 1;
    }
    Ok(imported)
}

#[derive(Debug, Clone)]
pub struct SaveConnectionRequest {
    pub id: Option<String>,
    pub name: String,
    pub type_key: String,
    pub project_root: String,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub database: Option<String>,
    pub username: Option<String>,
    pub sqlite_path: Option<String>,
    pub sql_directory: Option<String>,
    pub password: Option<String>,
}

fn new_connection_id() -> String {
    format!("conn-{}-{}", now_millis(), std::process::id())
}

fn clean_text(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub fn list_connections(data_dir: &Path) -> Result<Vec<ConnectionProfile>, DbCanonError> {
    ConnectionStore::open_for_read(data_dir)?.list()
}

pub fn save_connection(
    data_dir: &Path,
    request: SaveConnectionRequest,
) -> Result<ConnectionProfile, DbCanonError> {
    let store = ConnectionStore::open(data_dir)?;
    let id = request
        .id
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(new_connection_id);
    let type_key = request.type_key.trim().to_lowercase();
    if type_key.is_empty() {
        return Err(DbCanonError::InvalidInput("driver is required".to_string()));
    }
    let name = {
        let trimmed = request.name.trim();
        if trimmed.is_empty() {
            type_key.clone()
        } else {
            trimmed.to_string()
        }
    };
    let created_at = store
        .get(&id)?
        .map(|item| item.created_at)
        .unwrap_or_default();
    let profile = ConnectionProfile {
        id: id.clone(),
        name,
        type_key,
        project_root: request.project_root.trim().to_string(),
        host: clean_text(request.host),
        port: request.port,
        database: clean_text(request.database),
        username: clean_text(request.username),
        sqlite_path: clean_text(request.sqlite_path),
        sql_directory: clean_text(request.sql_directory),
        ssl: false,
        read_only: true,
        save_password: true,
        has_password: false,
        created_at,
        updated_at: String::new(),
    };
    let saved = store.save(profile)?;
    if let Some(password) = request
        .password
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let codec =
            SecretCodec::from_provider(&crate::secrets::KeyringKeyProvider::default_store())?;
        store.set_secret(&saved.id, PASSWORD_KEY, &codec, password)?;
    }
    store
        .get(&id)?
        .ok_or_else(|| DbCanonError::Io("connection did not persist".to_string()))
}

pub fn delete_connection(data_dir: &Path, id: &str) -> Result<(), DbCanonError> {
    ConnectionStore::open(data_dir)?.delete(id)
}

pub fn test_saved_connection(
    data_dir: &Path,
    id: &str,
) -> Result<ConnectionTestResult, DbCanonError> {
    let store = ConnectionStore::open_for_read(data_dir)?;
    let profile = store
        .get(id)?
        .ok_or_else(|| DbCanonError::InvalidInput("连接不存在，请先保存连接".to_string()))?;
    let password = if profile.has_password {
        match SecretCodec::from_provider(&crate::secrets::KeyringKeyProvider::default_store()) {
            Ok(codec) => store.get_secret(id, PASSWORD_KEY, &codec)?,
            Err(error) => {
                return Ok(ConnectionTestResult::failure(format!(
                    "无法访问系统凭据库: {error}"
                )))
            }
        }
    } else {
        None
    };
    Ok(run_test(&profile, password.as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dbcanon-conn-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sqlite_profile(dir: &Path, db: &Path) -> ConnectionProfile {
        ConnectionProfile {
            id: "c1".to_string(),
            name: "local".to_string(),
            type_key: "sqlite".to_string(),
            project_root: dir.to_string_lossy().into_owned(),
            host: None,
            port: None,
            database: None,
            username: None,
            sqlite_path: Some(db.to_string_lossy().into_owned()),
            sql_directory: None,
            ssl: false,
            read_only: true,
            save_password: true,
            has_password: false,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn catalog_first_batch_marks_enabled_per_build() {
        let catalog = connection_catalog();
        let keys: Vec<&str> = catalog.iter().map(|item| item.key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                "sqlite",
                "mysql",
                "postgres",
                "doris",
                "starrocks",
                "clickhouse",
                "mssql"
            ]
        );
        let sqlite = catalog.iter().find(|item| item.key == "sqlite").unwrap();
        assert_eq!(sqlite.enabled, cfg!(feature = "sqlite"));
        let mysql = catalog.iter().find(|item| item.key == "mysql").unwrap();
        assert_eq!(mysql.enabled, cfg!(feature = "mysql"));
        assert_eq!(mysql.default_port, Some(3306));
        let postgres = catalog.iter().find(|item| item.key == "postgres").unwrap();
        assert_eq!(postgres.enabled, cfg!(feature = "postgres"));
        assert_eq!(postgres.default_port, Some(5432));
        let doris = catalog.iter().find(|item| item.key == "doris").unwrap();
        assert_eq!(doris.default_port, Some(9030));
        let starrocks = catalog.iter().find(|item| item.key == "starrocks").unwrap();
        assert_eq!(starrocks.enabled, cfg!(feature = "starrocks"));
        assert_eq!(starrocks.default_port, Some(9030));
        let mssql = catalog.iter().find(|item| item.key == "mssql").unwrap();
        assert_eq!(mssql.enabled, cfg!(feature = "mssql"));
        assert_eq!(mssql.default_port, Some(1433));
        assert!(doris
            .fields
            .iter()
            .any(|field| field.key == "password" && field.secret));
    }

    #[test]
    fn store_round_trips_without_password_material() {
        let dir = temp_dir("round");
        let store = ConnectionStore::open(&dir).unwrap();
        let profile = sqlite_profile(&dir, &dir.join("a.db"));
        let saved = store.save(profile.clone()).unwrap();
        assert!(!saved.has_password);
        assert_eq!(store.list().unwrap().len(), 1);
        assert_eq!(store.get("c1").unwrap().unwrap().type_key, "sqlite");
        let raw = std::fs::read_to_string(dir.join(DB_FILE)).unwrap_or_default();
        assert!(!raw.contains("\"password\""));
        store.delete("c1").unwrap();
        assert_eq!(store.get("c1").unwrap(), None);
        drop(store);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn secret_is_encrypted_and_bound_to_connection() {
        let dir = temp_dir("secret");
        let store = ConnectionStore::open(&dir).unwrap();
        store.save(sqlite_profile(&dir, &dir.join("a.db"))).unwrap();
        let codec = SecretCodec::from_key([5u8; crate::secrets::KEY_LEN]);
        store
            .set_secret("c1", PASSWORD_KEY, &codec, "t0psecret")
            .unwrap();
        let raw_envelope: String = store
            .conn
            .query_row(
                "SELECT secret_enc FROM connection_secrets WHERE connection_id = 'c1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(raw_envelope.starts_with("dbcanonenv1."));
        assert!(!raw_envelope.contains("t0psecret"));
        assert_eq!(
            store
                .get_secret("c1", PASSWORD_KEY, &codec)
                .unwrap()
                .as_deref(),
            Some("t0psecret")
        );
        let other = SecretCodec::from_key([6u8; crate::secrets::KEY_LEN]);
        assert!(store.get_secret("c1", PASSWORD_KEY, &other).is_err());
        drop(store);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(feature = "doris")]
    #[test]
    fn doris_connection_without_password_reports_readable_error() {
        let profile = ConnectionProfile {
            id: "c1".to_string(),
            name: "doris".to_string(),
            type_key: "doris".to_string(),
            project_root: String::new(),
            host: Some("fe.internal".to_string()),
            port: Some(9030),
            database: Some("sales".to_string()),
            username: Some("reader".to_string()),
            sqlite_path: None,
            sql_directory: None,
            ssl: false,
            read_only: true,
            save_password: true,
            has_password: false,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let result = run_test(&profile, None);
        assert!(!result.ok);
        assert!(result.message.contains("密码"), "{}", result.message);
    }

    #[cfg(not(feature = "doris"))]
    #[test]
    fn doris_connection_without_feature_reports_not_enabled() {
        let profile = ConnectionProfile {
            id: "c1".to_string(),
            name: "doris".to_string(),
            type_key: "doris".to_string(),
            project_root: String::new(),
            host: Some("fe.internal".to_string()),
            port: Some(9030),
            database: Some("sales".to_string()),
            username: Some("reader".to_string()),
            sqlite_path: None,
            sql_directory: None,
            ssl: false,
            read_only: true,
            save_password: true,
            has_password: false,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let result = run_test(&profile, None);
        assert!(!result.ok);
        assert!(
            result.message.contains("驱动尚未启用: doris"),
            "{}",
            result.message
        );
    }

    #[test]
    fn unsupported_driver_reports_not_enabled() {
        let profile = ConnectionProfile {
            id: "c1".to_string(),
            name: "oracle".to_string(),
            type_key: "oracle".to_string(),
            project_root: String::new(),
            host: Some("db".to_string()),
            port: Some(1521),
            database: Some("app".to_string()),
            username: Some("reader".to_string()),
            sqlite_path: None,
            sql_directory: None,
            ssl: false,
            read_only: true,
            save_password: true,
            has_password: false,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let result = run_test(&profile, Some("x"));
        assert!(!result.ok);
        assert!(
            result.message.contains("驱动尚未启用"),
            "{}",
            result.message
        );
    }

    #[test]
    fn list_connections_falls_back_to_legacy_gov_db_when_dbcanon_db_is_absent() {
        let root = temp_dir("legacyfallback");
        let legacy_dir = root.join("gov");
        let dbcanon_dir = root.join("dbcanon");
        std::fs::create_dir_all(&legacy_dir).unwrap();
        let legacy_conn = Connection::open(legacy_dir.join(LEGACY_DB_FILE)).unwrap();
        ConnectionStore::ensure_schema(&legacy_conn).unwrap();
        let profile = sqlite_profile(&legacy_dir, &legacy_dir.join("legacy.db"));
        let config_json = serde_json::to_string(&profile).unwrap();
        legacy_conn
            .execute(
                "INSERT INTO connections (id, type_key, config_json, created_at, updated_at) VALUES (?1, ?2, ?3, '1', '1')",
                params![profile.id, profile.type_key, config_json],
            )
            .unwrap();
        drop(legacy_conn);

        let listed = list_connections(&dbcanon_dir).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "c1");
        assert!(!dbcanon_dir.join(DB_FILE).exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(feature = "sqlite")]
    #[test]
    fn sqlite_connection_test_succeeds_against_a_real_file() {
        let dir = temp_dir("sqliteok");
        let db = dir.join("demo.db");
        std::fs::File::create(&db).unwrap();
        let result = run_test(&sqlite_profile(&dir, &db), None);
        assert!(result.ok, "{}", result.message);
        assert_eq!(result.status, "ok");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn glob_matching_handles_star_and_question_mark() {
        assert!(matches_glob("tmp_*", "tmp_orders"));
        assert!(matches_glob("*_bak", "orders_bak"));
        assert!(matches_glob("ord?rs", "orders"));
        assert!(!matches_glob("tmp_*", "orders"));
        assert!(matches_glob("*", "anything"));
        assert!(!matches_glob("", "anything"));
    }

    #[test]
    fn scope_filters_schema_and_excluded_tables() {
        let scope = ConnectionMeta {
            color: String::new(),
            group: String::new(),
            schemas: vec!["public".to_string()],
            excluded_tables: vec!["tmp_*".to_string()],
        };
        assert!(scope_allows(&scope, "public.orders"));
        assert!(!scope_allows(&scope, "sales.orders"));
        assert!(!scope_allows(&scope, "public.tmp_dump"));
        let all = ConnectionMeta::default();
        assert!(scope_allows(&all, "anything"));
    }

    #[test]
    fn meta_round_trips_per_connection() {
        let dir = temp_dir("meta");
        let mut map = read_meta_map(&dir);
        map.insert(
            "conn-meta-1".to_string(),
            ConnectionMeta {
                color: "amber".to_string(),
                group: "生产".to_string(),
                schemas: vec!["public".to_string()],
                excluded_tables: vec!["tmp_*".to_string()],
            },
        );
        write_meta_map(&dir, &map).unwrap();
        let loaded = meta_for(&dir, "conn-meta-1");
        assert_eq!(loaded.color, "amber");
        assert_eq!(loaded.schemas, vec!["public".to_string()]);
        assert!(scope_allows(&loaded, "public.orders"));
        let other = meta_for(&dir, "conn-unknown");
        assert!(other.color.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn draft_probe_succeeds_and_writes_no_connection() {
        let dir = temp_dir("draft");
        let db = dir.join("draft.db");
        std::fs::File::create(&db).unwrap();
        let input = ConnectionSaveInput {
            id: None,
            name: "draft".to_string(),
            driver: "SQLite".to_string(),
            project_root: dir.to_string_lossy().into_owned(),
            host: None,
            port: None,
            database: None,
            username: None,
            sqlite_path: Some(db.to_string_lossy().into_owned()),
            sql_directory: None,
            password: None,
        };
        let result = connection_test_draft(input).unwrap();
        assert!(result.ok, "{}", result.message);
        assert!(!dir.join(DB_FILE).exists());
        assert!(list_connections(&dir).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn draft_probe_reports_missing_driver_without_touching_the_store() {
        let dir = temp_dir("draftdriver");
        let input = ConnectionSaveInput {
            id: None,
            name: "draft".to_string(),
            driver: "  ".to_string(),
            project_root: dir.to_string_lossy().into_owned(),
            host: None,
            port: None,
            database: None,
            username: None,
            sqlite_path: None,
            sql_directory: None,
            password: None,
        };
        assert!(connection_test_draft(input).unwrap_err().contains("driver"));
        assert!(!dir.join(DB_FILE).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(feature = "sqlite")]
    #[test]
    fn sqlite_connection_test_fails_for_missing_file() {
        let dir = temp_dir("sqlitemissing");
        let result = run_test(&sqlite_profile(&dir, &dir.join("nope.db")), None);
        assert!(!result.ok);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn legacy_import_maps_profiles() {
        let dir = temp_dir("legacy");
        let profiles = vec![LegacyConnectionProfile {
            name: "old".to_string(),
            id: Some("legacy-1".to_string()),
            form: LegacyConnectionForm {
                project_root: "E:/work".to_string(),
                driver: "doris".to_string(),
                sqlite_path: String::new(),
                host: "fe".to_string(),
                port: Some(9030),
                database: "sales".to_string(),
                username: "reader".to_string(),
                sql_directory: String::new(),
                credential_env: "GOV_LEGACY_TEST_UNSET".to_string(),
            },
        }];
        let imported = import_legacy(&dir, &profiles).unwrap();
        assert_eq!(imported, 1);
        let store = ConnectionStore::open(&dir).unwrap();
        let saved = store.get("legacy-1").unwrap().unwrap();
        assert_eq!(saved.type_key, "doris");
        assert!(!saved.has_password);
        drop(store);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn migrates_legacy_gov_db_into_dbcanon_store() {
        let root = temp_dir("migrate");
        let data_dir = root.join("dbcanon");
        let legacy_dir = root.join("gov");
        std::fs::create_dir_all(&legacy_dir).unwrap();
        let legacy_path = legacy_dir.join("gov.db");
        {
            let conn = Connection::open(&legacy_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE connections (id TEXT PRIMARY KEY, type_key TEXT NOT NULL, config_json TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
                 CREATE TABLE connection_secrets (connection_id TEXT NOT NULL, key TEXT NOT NULL, secret_enc TEXT NOT NULL, PRIMARY KEY (connection_id, key));
                 CREATE TABLE connect_history (connection_id TEXT PRIMARY KEY, last_used_at TEXT NOT NULL);",
            )
            .unwrap();
            let profile = ConnectionProfile {
                id: "conn-demo".to_string(),
                name: "示例查询账户".to_string(),
                type_key: "doris".to_string(),
                project_root: String::new(),
                host: Some("192.0.2.10".to_string()),
                port: Some(6030),
                database: Some("demo_dw".to_string()),
                username: Some("demo_user".to_string()),
                sqlite_path: None,
                sql_directory: None,
                ssl: false,
                read_only: true,
                save_password: true,
                has_password: true,
                created_at: "t".to_string(),
                updated_at: "t".to_string(),
            };
            let config_json = serde_json::to_string(&profile).unwrap();
            conn.execute(
                "INSERT INTO connections (id, type_key, config_json, created_at, updated_at) VALUES ('conn-demo', 'doris', ?1, 't', 't')",
                params![config_json],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO connection_secrets (connection_id, key, secret_enc) VALUES ('conn-demo', 'password', 'govenv1.aaa.bbb')",
                [],
            )
            .unwrap();
        }
        let imported = migrate_legacy_connections(&data_dir).unwrap();
        assert_eq!(imported, 1);
        let profiles = list_connections(&data_dir).unwrap();
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].host.as_deref(), Some("192.0.2.10"));
        assert!(profiles[0].has_password);
        let again = migrate_legacy_connections(&data_dir).unwrap();
        assert_eq!(again, 0);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn sanitize_workspace_slug_handles_empty_and_symbols() {
        assert_eq!(sanitize_workspace_slug(None), "workspace");
        assert_eq!(sanitize_workspace_slug(Some("   ")), "workspace");
        assert_eq!(
            sanitize_workspace_slug(Some("My_Project v1.2!")),
            "my-project-v1-2"
        );
        assert_eq!(sanitize_workspace_slug(Some("中文项目")), "workspace");
        assert!(sanitize_workspace_slug(Some(&"a".repeat(80))).len() <= 48);
    }

    #[test]
    fn create_default_project_dir_creates_workspace_folder() {
        let root = std::env::temp_dir().join(format!(
            "dbcanon-default-proj-{}-{}",
            std::process::id(),
            now_millis()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let dir = create_default_project_dir(&root, Some("Analytics Demo")).unwrap();
        assert!(dir.is_dir());
        assert!(dir.ends_with(Path::new("workspaces").join("analytics-demo")));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
