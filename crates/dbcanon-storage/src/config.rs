use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::backend::StorageError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StorageKind {
    Local,
    Sftp,
    S3Compat,
    WebDav,
    GitRemote,
    HttpReadonly,
}

impl StorageKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Sftp => "sftp",
            Self::S3Compat => "s3-compat",
            Self::WebDav => "webdav",
            Self::GitRemote => "git-remote",
            Self::HttpReadonly => "http-readonly",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageMount {
    pub id: String,
    pub kind: StorageKind,
    pub uri: String,
    #[serde(default)]
    pub base_path: String,
    #[serde(default)]
    pub credential_ref: Option<String>,
    #[serde(default)]
    pub readonly: bool,
    #[serde(default)]
    pub e2ee_enabled: bool,
    #[serde(default)]
    pub proxy_jump: Option<String>,
    #[serde(default)]
    pub ssh_key_path: Option<String>,
    #[serde(default)]
    pub region: Option<String>,
    #[serde(default)]
    pub bucket: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub allow_insecure_http: bool,
    #[serde(default)]
    pub extra: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageRoute {
    pub prefix: String,
    pub mount_id: String,
    #[serde(default = "default_true")]
    pub fallback_local_cache: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub mounts: Vec<StorageMount>,
    #[serde(default)]
    pub routes: Vec<StorageRoute>,
    #[serde(default)]
    pub default_mount: Option<String>,
}

fn default_version() -> u32 {
    1
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            version: 1,
            mounts: Vec::new(),
            routes: Vec::new(),
            default_mount: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SecuritySeverity {
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityFinding {
    pub mount_id: String,
    pub severity: SecuritySeverity,
    pub code: String,
    pub message: String,
}

pub fn load_storage_config(path: &Path) -> Result<StorageConfig, StorageError> {
    let raw = fs::read_to_string(path)?;
    serde_yaml::from_str(&raw).map_err(|e| StorageError::Config(e.to_string()))
}

pub fn save_storage_config(path: &Path, config: &StorageConfig) -> Result<(), StorageError> {
    let errors: Vec<SecurityFinding> = validate_config_security(config)
        .into_iter()
        .filter(|f| f.severity == SecuritySeverity::Error)
        .collect();
    if let Some(first) = errors.first() {
        return Err(StorageError::Security(format!(
            "{}: {} ({})",
            first.mount_id, first.message, first.code
        )));
    }
    let yaml =
        serde_yaml::to_string(config).map_err(|e| StorageError::Serialization(e.to_string()))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp_name = format!(
        ".{}.tmp-{}",
        path.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("storage.yaml"),
        std::process::id()
    );
    let tmp_path = path.with_file_name(tmp_name);
    fs::write(&tmp_path, yaml.as_bytes())?;
    fs::rename(&tmp_path, path)?;
    Ok(())
}

pub fn interpolate_path_vars(template: &str, vars: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(template.len());
    let chars: Vec<char> = template.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '$' && i + 1 < chars.len() && chars[i + 1] == '{' {
            if let Some(rel_end) = chars[i + 2..].iter().position(|c| *c == '}') {
                let key: String = chars[i + 2..i + 2 + rel_end].iter().collect();
                if let Some(val) = vars.get(&key) {
                    out.push_str(val);
                    i += 3 + rel_end;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn has_embedded_password(uri: &str) -> bool {
    let rest = match uri.split_once("://") {
        Some((_, r)) => r,
        None => return false,
    };
    let authority = rest.split('/').next().unwrap_or(rest);
    if let Some((userinfo, _)) = authority.rsplit_once('@') {
        if let Some((_, pass)) = userinfo.split_once(':') {
            return !pass.is_empty();
        }
    }
    false
}

fn is_loopback_http(uri: &str) -> bool {
    let lower = uri.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or(rest);
    let host = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or(authority);
    let host_no_port = host.split(':').next().unwrap_or(host);
    host_no_port == "localhost" || host_no_port == "127.0.0.1" || host_no_port == "[::1]"
}

fn is_root_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed == "/" || trimmed == "\\" {
        return true;
    }
    let bytes = trimmed.as_bytes();
    bytes.len() == 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'/' || bytes[2] == b'\\')
}

pub fn validate_mount_security(mount: &StorageMount) -> Vec<SecurityFinding> {
    let mut findings = Vec::new();
    let forbidden_keys = [
        "password",
        "passwd",
        "secret",
        "secret_key",
        "access_key",
        "token",
        "api_key",
        "private_key",
    ];
    for key in mount.extra.keys() {
        let lower = key.to_ascii_lowercase();
        if forbidden_keys.iter().any(|bad| lower.contains(bad)) && !lower.ends_with("_ref") {
            findings.push(SecurityFinding {
                mount_id: mount.id.clone(),
                severity: SecuritySeverity::Error,
                code: "plaintext-secret-extra".to_string(),
                message: format!(
                    "extra field '{key}' must use a credential_ref instead of storing secrets"
                ),
            });
        }
    }
    if has_embedded_password(&mount.uri) {
        findings.push(SecurityFinding {
            mount_id: mount.id.clone(),
            severity: SecuritySeverity::Error,
            code: "embedded-uri-password".to_string(),
            message: "mount URI must not contain an embedded plaintext password".to_string(),
        });
    }
    if let Some(cred_ref) = &mount.credential_ref {
        if cred_ref.starts_with("sk-")
            || cred_ref.starts_with("AKIA")
            || cred_ref.contains("BEGIN PRIVATE KEY")
        {
            findings.push(SecurityFinding {
                mount_id: mount.id.clone(),
                severity: SecuritySeverity::Error,
                code: "plaintext-credential-ref".to_string(),
                message: "credential_ref must be a symbolic reference name, not a secret value"
                    .to_string(),
            });
        }
    }
    if mount.uri.to_ascii_lowercase().starts_with("http://") && !is_loopback_http(&mount.uri) {
        findings.push(SecurityFinding {
            mount_id: mount.id.clone(),
            severity: SecuritySeverity::Warning,
            code: "insecure-http".to_string(),
            message: if mount.allow_insecure_http {
                "plain HTTP mount allowed explicitly; traffic is unencrypted".to_string()
            } else {
                "plain HTTP mount exposes traffic without TLS; prefer HTTPS".to_string()
            },
        });
    }
    if is_root_path(&mount.base_path) || is_root_path(&mount.uri) {
        findings.push(SecurityFinding {
            mount_id: mount.id.clone(),
            severity: SecuritySeverity::Warning,
            code: "root-mount-path".to_string(),
            message:
                "mounting filesystem root is discouraged; scope base_path to a dedicated directory"
                    .to_string(),
        });
    }
    if matches!(mount.kind, StorageKind::S3Compat | StorageKind::WebDav)
        && mount.credential_ref.is_none()
        && !mount.readonly
    {
        findings.push(SecurityFinding {
            mount_id: mount.id.clone(),
            severity: SecuritySeverity::Warning,
            code: "missing-credential-ref".to_string(),
            message: "writable remote mount has no credential_ref configured".to_string(),
        });
    }
    findings
}

pub fn validate_config_security(config: &StorageConfig) -> Vec<SecurityFinding> {
    let mut all = Vec::new();
    for mount in &config.mounts {
        all.extend(validate_mount_security(mount));
    }
    all
}
