use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum KbError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("config error: {0}")]
    Config(String),
    #[error("security error: {0}")]
    Security(String),
    #[error("parse error: {0}")]
    Parse(String),
    #[error("serialization error: {0}")]
    Serialization(String),
    #[error("unsupported format: {0}")]
    Unsupported(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceKind {
    LocalDir,
    Sftp,
    S3,
    GitRepo,
    Confluence,
    Feishu,
    Yuque,
    Notion,
    Obsidian,
    ExternalRag,
}

#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum SecurityLevel {
    L1,
    #[default]
    L2,
    L3,
    L4,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeSource {
    pub id: String,
    pub name: String,
    pub kind: SourceKind,
    pub uri: String,
    #[serde(default)]
    pub classification: SecurityLevel,
    #[serde(default = "default_true")]
    pub readonly: bool,
    #[serde(default)]
    pub include_globs: Vec<String>,
    #[serde(default)]
    pub exclude_globs: Vec<String>,
    #[serde(default)]
    pub credential_ref: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeSourcesConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub sources: Vec<KnowledgeSource>,
}

fn default_version() -> u32 {
    1
}

impl Default for KnowledgeSourcesConfig {
    fn default() -> Self {
        Self {
            version: 1,
            sources: Vec::new(),
        }
    }
}

pub fn load_kb_config(path: &Path) -> Result<KnowledgeSourcesConfig, KbError> {
    let raw = fs::read_to_string(path)?;
    serde_yaml::from_str(&raw).map_err(|e| KbError::Config(e.to_string()))
}

pub fn save_kb_config(path: &Path, config: &KnowledgeSourcesConfig) -> Result<(), KbError> {
    for source in &config.sources {
        if let Some(cred_ref) = &source.credential_ref {
            if cred_ref.starts_with("sk-")
                || cred_ref.starts_with("AKIA")
                || cred_ref.contains("BEGIN PRIVATE KEY")
            {
                return Err(KbError::Security(format!(
                    "source '{}' credential_ref must not store a plaintext secret",
                    source.id
                )));
            }
        }
    }
    let yaml = serde_yaml::to_string(config).map_err(|e| KbError::Serialization(e.to_string()))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_file_name(format!(
        ".{}.tmp-{}",
        path.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("knowledge-sources.yaml"),
        std::process::id()
    ));
    fs::write(&tmp, yaml.as_bytes())?;
    fs::rename(&tmp, path)?;
    Ok(())
}
