use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const ENTERPRISE_GOV_SCHEMA_VERSION: u32 = 1;

fn default_schema_version() -> u32 {
    ENTERPRISE_GOV_SCHEMA_VERSION
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FederationSource {
    pub id: String,
    pub name: String,
    pub engine: String,
    pub env: String,
    pub residency: String,
    pub tier: String,
    pub snapshot_path: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossDbSyncEdge {
    pub from_source: String,
    pub from_table: String,
    pub to_source: String,
    pub to_table: String,
    pub sync_mode: String,
    pub schedule: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FederationSpec {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<FederationSource>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<CrossDbSyncEdge>,
}

impl Default for FederationSpec {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            sources: Vec::new(),
            edges: Vec::new(),
        }
    }
}

impl FederationSpec {
    pub fn normalize_sorted(&mut self) {
        if self.schema_version == 0 {
            self.schema_version = default_schema_version();
        }
        self.sources
            .sort_by_key(|item| item.id.to_ascii_lowercase());
        self.edges.sort_by(|a, b| {
            (
                a.from_source.to_ascii_lowercase(),
                a.from_table.to_ascii_lowercase(),
                a.to_source.to_ascii_lowercase(),
                a.to_table.to_ascii_lowercase(),
            )
                .cmp(&(
                    b.from_source.to_ascii_lowercase(),
                    b.from_table.to_ascii_lowercase(),
                    b.to_source.to_ascii_lowercase(),
                    b.to_table.to_ascii_lowercase(),
                ))
        });
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComplianceControl {
    pub id: String,
    pub clause: String,
    pub title: String,
    pub description: String,
    pub check_kind: String,
    pub min_level: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompliancePack {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub jurisdiction: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub controls: Vec<ComplianceControl>,
}

impl Default for CompliancePack {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            id: String::new(),
            name: String::new(),
            version: String::new(),
            jurisdiction: String::new(),
            controls: Vec::new(),
        }
    }
}

impl CompliancePack {
    pub fn normalize_sorted(&mut self) {
        if self.schema_version == 0 {
            self.schema_version = default_schema_version();
        }
        self.controls
            .sort_by_key(|item| item.id.to_ascii_lowercase());
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRule {
    pub id: String,
    pub match_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_tier: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_approvers: Vec<String>,
    #[serde(default)]
    pub min_approvals: usize,
    #[serde(default)]
    pub require_signed_commit: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalPolicySpec {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<ApprovalRule>,
}

impl Default for ApprovalPolicySpec {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            rules: Vec::new(),
        }
    }
}

impl ApprovalPolicySpec {
    pub fn normalize_sorted(&mut self) {
        if self.schema_version == 0 {
            self.schema_version = default_schema_version();
        }
        for rule in &mut self.rules {
            rule.required_approvers.sort();
            rule.required_approvers.dedup();
        }
        self.rules.sort_by_key(|item| item.id.to_ascii_lowercase());
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceProfile {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub id: String,
    pub role: String,
    pub title: String,
    pub default_surface: String,
    pub max_visible_level: String,
    #[serde(default)]
    pub compact_rail: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_surfaces: Vec<String>,
}

impl Default for WorkspaceProfile {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            id: String::new(),
            role: String::new(),
            title: String::new(),
            default_surface: String::new(),
            max_visible_level: String::new(),
            compact_rail: false,
            hidden_surfaces: Vec::new(),
        }
    }
}

impl WorkspaceProfile {
    pub fn normalize_sorted(&mut self) {
        if self.schema_version == 0 {
            self.schema_version = default_schema_version();
        }
        self.hidden_surfaces.sort();
        self.hidden_surfaces.dedup();
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomDetector {
    pub id: String,
    pub name: String,
    pub regex: String,
    pub security_level: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_digit: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomDetectorSpec {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub detectors: Vec<CustomDetector>,
}

impl Default for CustomDetectorSpec {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            detectors: Vec::new(),
        }
    }
}

impl CustomDetectorSpec {
    pub fn normalize_sorted(&mut self) {
        if self.schema_version == 0 {
            self.schema_version = default_schema_version();
        }
        self.detectors
            .sort_by_key(|item| item.id.to_ascii_lowercase());
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataConsumer {
    pub team: String,
    pub owner: String,
    pub contact: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tables: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub critical_columns: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsumerRegistrySpec {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub consumers: Vec<DataConsumer>,
}

impl Default for ConsumerRegistrySpec {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            consumers: Vec::new(),
        }
    }
}

impl ConsumerRegistrySpec {
    pub fn normalize_sorted(&mut self) {
        if self.schema_version == 0 {
            self.schema_version = default_schema_version();
        }
        for consumer in &mut self.consumers {
            consumer.tables.sort();
            consumer.tables.dedup();
            for cols in consumer.critical_columns.values_mut() {
                cols.sort();
                cols.dedup();
            }
        }
        self.consumers
            .sort_by_key(|item| item.team.to_ascii_lowercase());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn federation_spec_defaults_and_sorts() {
        let mut spec = FederationSpec {
            schema_version: 0,
            sources: vec![
                FederationSource {
                    id: "ods".into(),
                    name: "ODS".into(),
                    engine: "doris".into(),
                    env: "prod".into(),
                    residency: "cn-shanghai".into(),
                    tier: "tier1".into(),
                    snapshot_path: "ods.json".into(),
                },
                FederationSource {
                    id: "core".into(),
                    name: "Core".into(),
                    engine: "mysql".into(),
                    env: "prod".into(),
                    residency: "cn-hangzhou".into(),
                    tier: "tier0".into(),
                    snapshot_path: "core.json".into(),
                },
            ],
            edges: vec![
                CrossDbSyncEdge {
                    from_source: "ods".into(),
                    from_table: "t_b".into(),
                    to_source: "dw".into(),
                    to_table: "dwd_b".into(),
                    sync_mode: "batch".into(),
                    schedule: "0 2 * * *".into(),
                },
                CrossDbSyncEdge {
                    from_source: "core".into(),
                    from_table: "t_a".into(),
                    to_source: "ods".into(),
                    to_table: "ods_a".into(),
                    sync_mode: "cdc".into(),
                    schedule: "realtime".into(),
                },
            ],
        };
        spec.normalize_sorted();
        assert_eq!(spec.schema_version, ENTERPRISE_GOV_SCHEMA_VERSION);
        assert_eq!(spec.sources[0].id, "core");
        assert_eq!(spec.edges[0].from_source, "core");
    }

    #[test]
    fn enterprise_specs_roundtrip_json() {
        let pack = CompliancePack {
            id: "pipl".into(),
            name: "PIPL".into(),
            version: "1.0".into(),
            jurisdiction: "CN".into(),
            controls: vec![ComplianceControl {
                id: "pipl-1".into(),
                clause: "Art. 51".into(),
                title: "Classification".into(),
                description: "Classify personal info".into(),
                check_kind: "classification_coverage".into(),
                min_level: "L3".into(),
            }],
            ..CompliancePack::default()
        };
        let raw = serde_json::to_string(&pack).expect("serialize");
        let parsed: CompliancePack = serde_json::from_str(&raw).expect("deserialize");
        assert_eq!(parsed.schema_version, 1);
        assert_eq!(parsed, pack);

        let mut consumers = ConsumerRegistrySpec::default();
        let mut critical = BTreeMap::new();
        critical.insert("orders".into(), vec!["amount".into(), "user_id".into()]);
        consumers.consumers.push(DataConsumer {
            team: "bi".into(),
            owner: "alice".into(),
            contact: "alice@example.com".into(),
            tables: vec!["orders".into()],
            critical_columns: critical,
        });
        consumers.normalize_sorted();
        let raw_c = serde_json::to_string(&consumers).expect("serialize");
        let parsed_c: ConsumerRegistrySpec = serde_json::from_str(&raw_c).expect("deserialize");
        assert_eq!(parsed_c, consumers);
    }
}
