use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::backend::StorageError;
use crate::config::{StorageConfig, StorageKind, StorageMount, StorageRoute};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SanitizedMount {
    pub id: String,
    pub kind: StorageKind,
    pub uri: String,
    pub base_path: String,
    pub readonly: bool,
    pub e2ee_enabled: bool,
    pub region: Option<String>,
    pub bucket: Option<String>,
    pub branch: Option<String>,
    pub credential_ref_present: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SanitizedKbSource {
    pub id: String,
    pub kind: String,
    pub uri: String,
    pub classification: String,
    pub readonly: bool,
    pub include_globs: Vec<String>,
    pub exclude_globs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceManifest {
    pub schema_version: u32,
    pub workspace_name: String,
    pub exported_at_ms: u64,
    pub mounts: Vec<SanitizedMount>,
    pub routes: Vec<StorageRoute>,
    pub kb_sources: Vec<SanitizedKbSource>,
}

pub fn strip_uri_credentials(uri: &str) -> String {
    let Some((scheme, rest)) = uri.split_once("://") else {
        return uri.to_string();
    };
    let (authority, tail) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };
    let stripped_auth = match authority.rsplit_once('@') {
        Some((_, host)) => host,
        None => authority,
    };
    let clean_tail = tail.split('?').next().unwrap_or(tail);
    format!("{scheme}://{stripped_auth}{clean_tail}")
}

pub fn export_manifest(
    workspace_name: &str,
    storage: &StorageConfig,
    kb_sources: Vec<SanitizedKbSource>,
    now_ms: u64,
) -> WorkspaceManifest {
    let mounts = storage
        .mounts
        .iter()
        .map(|m| SanitizedMount {
            id: m.id.clone(),
            kind: m.kind,
            uri: strip_uri_credentials(&m.uri),
            base_path: m.base_path.clone(),
            readonly: m.readonly,
            e2ee_enabled: m.e2ee_enabled,
            region: m.region.clone(),
            bucket: m.bucket.clone(),
            branch: m.branch.clone(),
            credential_ref_present: m.credential_ref.is_some(),
        })
        .collect();
    let sanitized_kb = kb_sources
        .into_iter()
        .map(|mut s| {
            s.uri = strip_uri_credentials(&s.uri);
            s
        })
        .collect();
    WorkspaceManifest {
        schema_version: 1,
        workspace_name: workspace_name.to_string(),
        exported_at_ms: now_ms,
        mounts,
        routes: storage.routes.clone(),
        kb_sources: sanitized_kb,
    }
}

pub fn save_manifest(path: &Path, manifest: &WorkspaceManifest) -> Result<(), StorageError> {
    let json = serde_json::to_vec_pretty(manifest)
        .map_err(|e| StorageError::Serialization(e.to_string()))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_file_name(format!(
        ".{}.tmp-{}",
        path.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("manifest.json"),
        std::process::id()
    ));
    fs::write(&tmp, json)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn load_manifest(path: &Path) -> Result<WorkspaceManifest, StorageError> {
    let raw = fs::read_to_string(path)?;
    serde_json::from_str(&raw).map_err(|e| StorageError::Serialization(e.to_string()))
}

pub fn import_manifest_to_storage_config(manifest: &WorkspaceManifest) -> StorageConfig {
    let mounts = manifest
        .mounts
        .iter()
        .map(|m| StorageMount {
            id: m.id.clone(),
            kind: m.kind,
            uri: strip_uri_credentials(&m.uri),
            base_path: m.base_path.clone(),
            credential_ref: None,
            readonly: m.readonly,
            e2ee_enabled: m.e2ee_enabled,
            proxy_jump: None,
            ssh_key_path: None,
            region: m.region.clone(),
            bucket: m.bucket.clone(),
            branch: m.branch.clone(),
            allow_insecure_http: false,
            extra: BTreeMap::new(),
        })
        .collect();
    StorageConfig {
        version: manifest.schema_version,
        mounts,
        routes: manifest.routes.clone(),
        default_mount: manifest.mounts.first().map(|m| m.id.clone()),
    }
}
