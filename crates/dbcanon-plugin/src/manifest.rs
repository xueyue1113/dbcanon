use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

pub const DEFAULT_PLUGINS_SCHEMA_VERSION: &str = "1.0";

fn default_schema_version() -> String {
    DEFAULT_PLUGINS_SCHEMA_VERSION.to_string()
}

#[derive(Debug, Error)]
pub enum PluginError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("yaml error: {0}")]
    Yaml(#[from] serde_yaml::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid plugin manifest: {0}")]
    InvalidManifest(String),
    #[error("forbidden plugin permission: {0}")]
    ForbiddenPermission(String),
    #[error("plugin '{id}' sha256 mismatch: expected {expected}, actual {actual}")]
    HashMismatch {
        id: String,
        expected: String,
        actual: String,
    },
    #[error("plugin not found: {0}")]
    NotFound(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginKind {
    RulePack,
    SensitiveDetector,
    Exporter,
    DocParser,
    StorageAdapter,
}

impl PluginKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RulePack => "rule_pack",
            Self::SensitiveDetector => "sensitive_detector",
            Self::Exporter => "exporter",
            Self::DocParser => "doc_parser",
            Self::StorageAdapter => "storage_adapter",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginPermission {
    ReadMetadata,
    EmitFindings,
    FormatOutput,
}

impl PluginPermission {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadMetadata => "read_metadata",
            Self::EmitFindings => "emit_findings",
            Self::FormatOutput => "format_output",
        }
    }
}

pub fn validate_permission_name(name: &str) -> Result<PluginPermission, PluginError> {
    match name.trim().to_ascii_lowercase().as_str() {
        "read_metadata" => Ok(PluginPermission::ReadMetadata),
        "emit_findings" => Ok(PluginPermission::EmitFindings),
        "format_output" => Ok(PluginPermission::FormatOutput),
        other => Err(PluginError::ForbiddenPermission(other.to_string())),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub kind: PluginKind,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub permissions: Vec<PluginPermission>,
    #[serde(default)]
    pub requested_raw_permissions: Vec<String>,
    #[serde(default)]
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginLockEntry {
    pub id: String,
    pub version: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginsConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: String,
    #[serde(default)]
    pub plugins: Vec<PluginManifest>,
    #[serde(default)]
    pub lock: Vec<PluginLockEntry>,
}

impl Default for PluginsConfig {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            plugins: Vec::new(),
            lock: Vec::new(),
        }
    }
}

pub fn compute_sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn verify_plugin_sha256(
    id: &str,
    bytes: &[u8],
    expected_sha256: &str,
) -> Result<(), PluginError> {
    let expected = expected_sha256.trim().to_ascii_lowercase();
    let actual = compute_sha256_hex(bytes);
    if expected.len() != 64 || !expected.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(PluginError::InvalidManifest(format!(
            "plugin '{id}' has invalid sha256 digest length or characters"
        )));
    }
    if actual != expected {
        return Err(PluginError::HashMismatch {
            id: id.to_string(),
            expected,
            actual,
        });
    }
    Ok(())
}

pub fn validate_manifest(manifest: &PluginManifest) -> Result<(), PluginError> {
    if manifest.id.trim().is_empty() {
        return Err(PluginError::InvalidManifest(
            "plugin id must not be empty".to_string(),
        ));
    }
    if manifest.name.trim().is_empty() {
        return Err(PluginError::InvalidManifest(format!(
            "plugin '{}' name must not be empty",
            manifest.id
        )));
    }
    if manifest.version.trim().is_empty() {
        return Err(PluginError::InvalidManifest(format!(
            "plugin '{}' version must not be empty",
            manifest.id
        )));
    }
    for raw in &manifest.requested_raw_permissions {
        validate_permission_name(raw)?;
    }
    Ok(())
}

pub fn validate_plugins_config(config: &PluginsConfig) -> Result<(), PluginError> {
    let mut ids = BTreeSet::new();
    for manifest in &config.plugins {
        validate_manifest(manifest)?;
        let id = manifest.id.trim().to_string();
        if !ids.insert(id.clone()) {
            return Err(PluginError::InvalidManifest(format!(
                "duplicate plugin id: {id}"
            )));
        }
    }
    for entry in &config.lock {
        if entry.id.trim().is_empty() {
            return Err(PluginError::InvalidManifest(
                "lock entry id must not be empty".to_string(),
            ));
        }
        let digest = entry.sha256.trim();
        if digest.len() != 64 || !digest.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(PluginError::InvalidManifest(format!(
                "lock entry '{}' has invalid sha256 digest",
                entry.id
            )));
        }
    }
    Ok(())
}

pub fn load_plugins_config(path: impl AsRef<Path>) -> Result<PluginsConfig, PluginError> {
    let raw = fs::read_to_string(path)?;
    let config: PluginsConfig = serde_yaml::from_str(&raw)?;
    validate_plugins_config(&config)?;
    Ok(config)
}

pub fn save_plugins_config(
    path: impl AsRef<Path>,
    config: &PluginsConfig,
) -> Result<(), PluginError> {
    validate_plugins_config(config)?;
    let path_ref = path.as_ref();
    if let Some(parent) = path_ref.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let yaml = serde_yaml::to_string(config)?;
    fs::write(path_ref, yaml)?;
    Ok(())
}
