use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::manifest::PluginError;

pub const DEFAULT_SCHEMA_LOCK_VERSION: &str = "1.0";
pub const DEFAULT_TARGET_RELEASE: &str = "v0.1.22";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractEntry {
    pub file_pattern: String,
    pub contract_name: String,
    pub version: String,
    pub min_compatible_version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaLock {
    pub lock_version: String,
    pub target_release: String,
    pub contracts: Vec<ContractEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContractCompatStatus {
    Compatible,
    UpgradeRecommended,
    Incompatible,
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractCompatResult {
    pub file_pattern: String,
    pub expected_version: String,
    pub actual_version: Option<String>,
    pub status: ContractCompatStatus,
    pub hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaCompatReport {
    pub all_compatible: bool,
    pub results: Vec<ContractCompatResult>,
}

fn parse_major_minor(version: &str) -> Option<(u64, u64)> {
    let trimmed = version.trim().trim_start_matches('v');
    let mut parts = trimmed.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor))
}

pub fn generate_default_schema_lock() -> SchemaLock {
    let specs = [
        (".dbcanon/governance.yaml", "governance", "1.0", "1.0"),
        (".dbcanon/glossary.yaml", "glossary", "1.0", "1.0"),
        (".dbcanon/layers.yaml", "layers", "1.0", "1.0"),
        (".dbcanon/owners.yaml", "owners", "1.0", "1.0"),
        (".dbcanon/relations.yaml", "relations", "1.0", "1.0"),
        (".dbcanon/quality.yaml", "quality", "1.0", "1.0"),
        (".dbcanon/masking.yaml", "masking", "1.0", "1.0"),
        (".dbcanon/federation.yaml", "federation", "1.0", "1.0"),
        (".dbcanon/plugins.yaml", "plugins", "1.0", "1.0"),
        (".dbcanon/evals/*.yaml", "evals", "1.0", "1.0"),
    ];
    let contracts = specs
        .into_iter()
        .map(
            |(file_pattern, contract_name, version, min_compatible_version)| ContractEntry {
                file_pattern: file_pattern.to_string(),
                contract_name: contract_name.to_string(),
                version: version.to_string(),
                min_compatible_version: min_compatible_version.to_string(),
            },
        )
        .collect();
    SchemaLock {
        lock_version: DEFAULT_SCHEMA_LOCK_VERSION.to_string(),
        target_release: DEFAULT_TARGET_RELEASE.to_string(),
        contracts,
    }
}

pub fn save_schema_lock(path: impl AsRef<Path>, lock: &SchemaLock) -> Result<(), PluginError> {
    let path_ref = path.as_ref();
    if let Some(parent) = path_ref.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let json = serde_json::to_string_pretty(lock)?;
    fs::write(path_ref, json)?;
    Ok(())
}

pub fn load_schema_lock(path: impl AsRef<Path>) -> Result<SchemaLock, PluginError> {
    let raw = fs::read_to_string(path)?;
    let lock: SchemaLock = serde_json::from_str(&raw)?;
    Ok(lock)
}

pub fn migrate_contract_version_hint(
    contract: &str,
    from_version: &str,
    to_version: &str,
) -> String {
    match (parse_major_minor(from_version), parse_major_minor(to_version)) {
        (Some((fm, _)), Some((tm, _))) if fm != tm => format!(
            "breaking major schema change for '{contract}' ({from_version} -> {to_version}); review field renames, run backup, and update schema_version to '{to_version}'"
        ),
        (Some((fm, fn_)), Some((tm, tn))) if fm == tm && fn_ < tn => format!(
            "minor upgrade available for '{contract}' ({from_version} -> {to_version}); existing fields remain compatible, bump schema_version to '{to_version}'"
        ),
        _ => format!(
            "align '{contract}' schema_version from '{from_version}' to locked version '{to_version}'"
        ),
    }
}

pub fn check_schema_compatibility(
    lock: &SchemaLock,
    actual_versions: &BTreeMap<String, String>,
) -> SchemaCompatReport {
    let mut results = Vec::with_capacity(lock.contracts.len());
    let mut all_compatible = true;

    for entry in &lock.contracts {
        let actual = actual_versions
            .get(&entry.file_pattern)
            .or_else(|| actual_versions.get(&entry.contract_name));
        let (status, hint) = match actual {
            None => (
                ContractCompatStatus::Missing,
                Some(format!(
                    "contract '{}' ({}) not present; initialize with schema_version '{}'",
                    entry.contract_name, entry.file_pattern, entry.version
                )),
            ),
            Some(ver) => match (
                parse_major_minor(ver),
                parse_major_minor(&entry.min_compatible_version),
                parse_major_minor(&entry.version),
            ) {
                (Some((am, an)), Some((min_m, min_n)), Some((exp_m, exp_n))) => {
                    if am != exp_m || (am == min_m && an < min_n) {
                        all_compatible = false;
                        (
                            ContractCompatStatus::Incompatible,
                            Some(migrate_contract_version_hint(
                                &entry.contract_name,
                                ver,
                                &entry.version,
                            )),
                        )
                    } else if an < exp_n {
                        (
                            ContractCompatStatus::UpgradeRecommended,
                            Some(migrate_contract_version_hint(
                                &entry.contract_name,
                                ver,
                                &entry.version,
                            )),
                        )
                    } else {
                        (ContractCompatStatus::Compatible, None)
                    }
                }
                _ => {
                    all_compatible = false;
                    (
                        ContractCompatStatus::Incompatible,
                        Some(migrate_contract_version_hint(
                            &entry.contract_name,
                            ver,
                            &entry.version,
                        )),
                    )
                }
            },
        };

        results.push(ContractCompatResult {
            file_pattern: entry.file_pattern.clone(),
            expected_version: entry.version.clone(),
            actual_version: actual.cloned(),
            status,
            hint,
        });
    }

    SchemaCompatReport {
        all_compatible,
        results,
    }
}
