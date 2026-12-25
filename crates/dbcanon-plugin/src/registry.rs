use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::manifest::{
    compute_sha256_hex, validate_manifest, verify_plugin_sha256, PluginError, PluginLockEntry,
    PluginManifest, PluginsConfig, DEFAULT_PLUGINS_SCHEMA_VERSION,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BundleFormat {
    Json,
    Yaml,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginBundle {
    pub manifest: PluginManifest,
    #[serde(default)]
    pub payload_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledPlugin {
    pub manifest: PluginManifest,
    pub lock: PluginLockEntry,
    #[serde(default)]
    pub payload_json: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginRegistry {
    plugins: BTreeMap<String, InstalledPlugin>,
}

impl PluginRegistry {
    pub fn new() -> Self {
        Self {
            plugins: BTreeMap::new(),
        }
    }

    pub fn install_bundle_bytes(
        &mut self,
        bytes: &[u8],
        format: BundleFormat,
        expected_sha256: &str,
    ) -> Result<PluginLockEntry, PluginError> {
        let bundle: PluginBundle = match format {
            BundleFormat::Json => serde_json::from_slice(bytes)?,
            BundleFormat::Yaml => serde_yaml::from_slice(bytes)?,
        };
        validate_manifest(&bundle.manifest)?;
        verify_plugin_sha256(&bundle.manifest.id, bytes, expected_sha256)?;

        let lock = PluginLockEntry {
            id: bundle.manifest.id.clone(),
            version: bundle.manifest.version.clone(),
            sha256: compute_sha256_hex(bytes),
        };
        let installed = InstalledPlugin {
            manifest: bundle.manifest,
            lock: lock.clone(),
            payload_json: bundle.payload_json,
        };
        self.plugins.insert(lock.id.clone(), installed);
        Ok(lock)
    }

    pub fn install_from_path(
        &mut self,
        path: impl AsRef<Path>,
        expected_sha256: &str,
    ) -> Result<PluginLockEntry, PluginError> {
        let path_ref = path.as_ref();
        let bytes = fs::read(path_ref)?;
        let format = match path_ref
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .as_deref()
        {
            Some("yaml") | Some("yml") => BundleFormat::Yaml,
            _ => BundleFormat::Json,
        };
        self.install_bundle_bytes(&bytes, format, expected_sha256)
    }

    pub fn list(&self) -> Vec<&InstalledPlugin> {
        self.plugins.values().collect()
    }

    pub fn inspect(&self, id: &str) -> Option<&InstalledPlugin> {
        self.plugins.get(id)
    }

    pub fn enable(&mut self, id: &str) -> Result<(), PluginError> {
        let entry = self
            .plugins
            .get_mut(id)
            .ok_or_else(|| PluginError::NotFound(id.to_string()))?;
        entry.manifest.enabled = true;
        Ok(())
    }

    pub fn disable(&mut self, id: &str) -> Result<(), PluginError> {
        let entry = self
            .plugins
            .get_mut(id)
            .ok_or_else(|| PluginError::NotFound(id.to_string()))?;
        entry.manifest.enabled = false;
        Ok(())
    }

    pub fn remove(&mut self, id: &str) -> Result<InstalledPlugin, PluginError> {
        self.plugins
            .remove(id)
            .ok_or_else(|| PluginError::NotFound(id.to_string()))
    }

    pub fn to_plugins_config(&self) -> PluginsConfig {
        let plugins = self
            .plugins
            .values()
            .map(|entry| entry.manifest.clone())
            .collect();
        let lock = self
            .plugins
            .values()
            .map(|entry| entry.lock.clone())
            .collect();
        PluginsConfig {
            schema_version: DEFAULT_PLUGINS_SCHEMA_VERSION.to_string(),
            plugins,
            lock,
        }
    }
}
