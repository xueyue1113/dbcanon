use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const ACTIVE_GOV_SCHEMA_VERSION: u32 = 1;

fn default_schema_version() -> u32 {
    ACTIVE_GOV_SCHEMA_VERSION
}

fn default_true() -> bool {
    true
}

fn default_severity() -> String {
    "warning".to_string()
}

fn default_tier() -> String {
    "tier2".to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaskAlgorithm {
    PartialMask,
    SaltedHash,
    RangeBucket,
    NumericJitter,
    DateTruncate,
    Nullify,
    Pseudonym,
}

impl MaskAlgorithm {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PartialMask => "partial_mask",
            Self::SaltedHash => "salted_hash",
            Self::RangeBucket => "range_bucket",
            Self::NumericJitter => "numeric_jitter",
            Self::DateTruncate => "date_truncate",
            Self::Nullify => "nullify",
            Self::Pseudonym => "pseudonym",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "partial_mask" | "partial" | "mask" => Some(Self::PartialMask),
            "salted_hash" | "hash" | "sha256" => Some(Self::SaltedHash),
            "range_bucket" | "bucket" => Some(Self::RangeBucket),
            "numeric_jitter" | "jitter" => Some(Self::NumericJitter),
            "date_truncate" | "date_trunc" => Some(Self::DateTruncate),
            "nullify" | "null" | "redact" => Some(Self::Nullify),
            "pseudonym" | "token" | "tokenize" => Some(Self::Pseudonym),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaskRule {
    pub algorithm: MaskAlgorithm,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnMaskBinding {
    pub table: String,
    pub column: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    pub algorithm: MaskAlgorithm,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaskWhitelistEntry {
    pub table: String,
    pub column: String,
    pub owner: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaskingSpec {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rules: BTreeMap<String, MaskRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bindings: Vec<ColumnMaskBinding>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub whitelist: Vec<MaskWhitelistEntry>,
}

impl Default for MaskingSpec {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            rules: BTreeMap::new(),
            bindings: Vec::new(),
            whitelist: Vec::new(),
        }
    }
}

impl MaskingSpec {
    pub fn normalize_sorted(&mut self) {
        if self.schema_version == 0 {
            self.schema_version = default_schema_version();
        }
        self.bindings.sort_by(|a, b| {
            (a.table.to_ascii_lowercase(), a.column.to_ascii_lowercase())
                .cmp(&(b.table.to_ascii_lowercase(), b.column.to_ascii_lowercase()))
        });
        self.whitelist.sort_by(|a, b| {
            (a.table.to_ascii_lowercase(), a.column.to_ascii_lowercase())
                .cmp(&(b.table.to_ascii_lowercase(), b.column.to_ascii_lowercase()))
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityRuleKind {
    NotNull,
    Unique,
    Range,
    CodesetMatch,
    ForeignKeyIntegrity,
    RowCountBand,
}

impl QualityRuleKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotNull => "not_null",
            Self::Unique => "unique",
            Self::Range => "range",
            Self::CodesetMatch => "codeset_match",
            Self::ForeignKeyIntegrity => "foreign_key_integrity",
            Self::RowCountBand => "row_count_band",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QualityRule {
    pub id: String,
    pub kind: QualityRuleKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, String>,
    #[serde(default = "default_severity")]
    pub severity: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableQualitySpec {
    pub table: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<QualityRule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QualitySpec {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tables: BTreeMap<String, TableQualitySpec>,
}

impl Default for QualitySpec {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            tables: BTreeMap::new(),
        }
    }
}

impl QualitySpec {
    pub fn normalize_sorted(&mut self) {
        if self.schema_version == 0 {
            self.schema_version = default_schema_version();
        }
        for spec in self.tables.values_mut() {
            spec.rules.sort_by(|a, b| a.id.cmp(&b.id));
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableSla {
    pub table: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freshness_column: Option<String>,
    pub max_lag_minutes: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_ready_time: Option<String>,
    #[serde(default = "default_tier")]
    pub tier: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlaSpec {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tables: BTreeMap<String, TableSla>,
}

impl Default for SlaSpec {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            tables: BTreeMap::new(),
        }
    }
}

impl SlaSpec {
    pub fn normalize_sorted(&mut self) {
        if self.schema_version == 0 {
            self.schema_version = default_schema_version();
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayerRetention {
    pub layer: String,
    pub hot_days: u32,
    pub cold_days: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableRetention {
    pub table: String,
    pub hot_days: u32,
    pub cold_days: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partition_column: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetentionSpec {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub layers: BTreeMap<String, LayerRetention>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tables: BTreeMap<String, TableRetention>,
}

impl Default for RetentionSpec {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            layers: BTreeMap::new(),
            tables: BTreeMap::new(),
        }
    }
}

impl RetentionSpec {
    pub fn normalize_sorted(&mut self) {
        if self.schema_version == 0 {
            self.schema_version = default_schema_version();
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineageOverrideEdge {
    pub from_table: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_column: Option<String>,
    pub to_table: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_column: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineageOverridesSpec {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<LineageOverrideEdge>,
}

impl Default for LineageOverridesSpec {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            edges: Vec::new(),
        }
    }
}

impl LineageOverridesSpec {
    pub fn normalize_sorted(&mut self) {
        if self.schema_version == 0 {
            self.schema_version = default_schema_version();
        }
        self.edges.sort_by(|a, b| {
            (
                a.from_table.to_ascii_lowercase(),
                a.from_column.as_deref().unwrap_or("").to_ascii_lowercase(),
                a.to_table.to_ascii_lowercase(),
                a.to_column.as_deref().unwrap_or("").to_ascii_lowercase(),
            )
                .cmp(&(
                    b.from_table.to_ascii_lowercase(),
                    b.from_column.as_deref().unwrap_or("").to_ascii_lowercase(),
                    b.to_table.to_ascii_lowercase(),
                    b.to_column.as_deref().unwrap_or("").to_ascii_lowercase(),
                ))
        });
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GovernanceWaiver {
    pub id: String,
    pub rule_id: String,
    pub target: String,
    pub reason: String,
    pub approved_by: String,
    pub expires_at: String,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaiverSpec {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waivers: Vec<GovernanceWaiver>,
}

impl Default for WaiverSpec {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            waivers: Vec::new(),
        }
    }
}

impl WaiverSpec {
    pub fn normalize_sorted(&mut self) {
        if self.schema_version == 0 {
            self.schema_version = default_schema_version();
        }
        self.waivers.sort_by(|a, b| a.id.cmp(&b.id));
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_rulepack: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_ai_level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_tier0_coverage: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standards_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub owner_required_tiers: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub hooks: BTreeMap<String, String>,
}

impl Default for ProjectConfig {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            name: String::new(),
            default_rulepack: None,
            max_ai_level: None,
            min_tier0_coverage: None,
            standards_dir: None,
            owner_required_tiers: Vec::new(),
            hooks: BTreeMap::new(),
        }
    }
}

impl ProjectConfig {
    pub fn normalize_sorted(&mut self) {
        if self.schema_version == 0 {
            self.schema_version = default_schema_version();
        }
        self.owner_required_tiers.sort();
        self.owner_required_tiers.dedup();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_roundtrip_json() {
        let mut masking = MaskingSpec {
            rules: BTreeMap::from([(
                "phone_mask".to_string(),
                MaskRule {
                    algorithm: MaskAlgorithm::PartialMask,
                    params: BTreeMap::from([("keep_prefix".to_string(), "3".to_string())]),
                    description: Some("keep prefix".to_string()),
                },
            )]),
            bindings: vec![
                ColumnMaskBinding {
                    table: "users".to_string(),
                    column: "phone".to_string(),
                    rule: Some("phone_mask".to_string()),
                    algorithm: MaskAlgorithm::PartialMask,
                    enabled: true,
                    note: None,
                },
                ColumnMaskBinding {
                    table: "accounts".to_string(),
                    column: "id_card".to_string(),
                    rule: None,
                    algorithm: MaskAlgorithm::SaltedHash,
                    enabled: true,
                    note: None,
                },
            ],
            whitelist: vec![MaskWhitelistEntry {
                table: "users".to_string(),
                column: "email".to_string(),
                owner: "sec".to_string(),
                reason: "ops notification".to_string(),
                expires_at: Some("2027-01-01".to_string()),
            }],
            ..MaskingSpec::default()
        };
        masking.normalize_sorted();
        assert_eq!(masking.schema_version, 1);
        assert_eq!(masking.bindings[0].table, "accounts");
        let encoded = serde_json::to_string(&masking).unwrap();
        let decoded: MaskingSpec = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, masking);

        assert_eq!(
            MaskAlgorithm::parse("salted_hash"),
            Some(MaskAlgorithm::SaltedHash)
        );
        assert_eq!(MaskAlgorithm::parse("unknown"), None);
    }

    #[test]
    fn other_specs_normalize_and_roundtrip() {
        let mut quality = QualitySpec::default();
        quality.tables.insert(
            "orders".to_string(),
            TableQualitySpec {
                table: "orders".to_string(),
                rules: vec![
                    QualityRule {
                        id: "b".to_string(),
                        kind: QualityRuleKind::Range,
                        column: Some("amount".to_string()),
                        params: BTreeMap::from([("min".to_string(), "0".to_string())]),
                        severity: "error".to_string(),
                        enabled: true,
                        description: None,
                    },
                    QualityRule {
                        id: "a".to_string(),
                        kind: QualityRuleKind::NotNull,
                        column: Some("id".to_string()),
                        params: BTreeMap::new(),
                        severity: "error".to_string(),
                        enabled: true,
                        description: None,
                    },
                ],
            },
        );
        quality.normalize_sorted();
        assert_eq!(quality.tables["orders"].rules[0].id, "a");
        let q_json = serde_json::to_string(&quality).unwrap();
        assert_eq!(
            serde_json::from_str::<QualitySpec>(&q_json).unwrap(),
            quality
        );

        let sla = SlaSpec {
            tables: BTreeMap::from([(
                "orders".to_string(),
                TableSla {
                    table: "orders".to_string(),
                    freshness_column: Some("updated_at".to_string()),
                    max_lag_minutes: 60,
                    expected_ready_time: Some("07:00".to_string()),
                    tier: "tier0".to_string(),
                },
            )]),
            ..SlaSpec::default()
        };
        assert_eq!(
            serde_json::from_str::<SlaSpec>(&serde_json::to_string(&sla).unwrap()).unwrap(),
            sla
        );

        let retention = RetentionSpec {
            layers: BTreeMap::from([(
                "ods".to_string(),
                LayerRetention {
                    layer: "ods".to_string(),
                    hot_days: 30,
                    cold_days: 180,
                },
            )]),
            tables: BTreeMap::from([(
                "ods_events".to_string(),
                TableRetention {
                    table: "ods_events".to_string(),
                    hot_days: 14,
                    cold_days: 90,
                    partition_column: Some("dt".to_string()),
                },
            )]),
            ..RetentionSpec::default()
        };
        assert_eq!(
            serde_json::from_str::<RetentionSpec>(&serde_json::to_string(&retention).unwrap())
                .unwrap(),
            retention
        );

        let mut overrides = LineageOverridesSpec {
            edges: vec![LineageOverrideEdge {
                from_table: "raw_u".to_string(),
                from_column: Some("tel".to_string()),
                to_table: "dim_u".to_string(),
                to_column: Some("phone".to_string()),
                transform: Some("mask".to_string()),
                note: None,
                owner: Some("dw".to_string()),
            }],
            ..LineageOverridesSpec::default()
        };
        overrides.normalize_sorted();
        assert_eq!(
            serde_json::from_str::<LineageOverridesSpec>(
                &serde_json::to_string(&overrides).unwrap()
            )
            .unwrap(),
            overrides
        );

        let mut waivers = WaiverSpec {
            waivers: vec![GovernanceWaiver {
                id: "W-1".to_string(),
                rule_id: "missing_owner".to_string(),
                target: "tmp_t".to_string(),
                reason: "legacy".to_string(),
                approved_by: "lead".to_string(),
                expires_at: "2027-06-01".to_string(),
                created_at: "2026-12-01".to_string(),
            }],
            ..WaiverSpec::default()
        };
        waivers.normalize_sorted();
        assert_eq!(
            serde_json::from_str::<WaiverSpec>(&serde_json::to_string(&waivers).unwrap()).unwrap(),
            waivers
        );

        let mut cfg = ProjectConfig {
            name: "demo".to_string(),
            default_rulepack: Some("enterprise".to_string()),
            max_ai_level: Some("L2".to_string()),
            min_tier0_coverage: Some(90),
            standards_dir: Some(".dbcanon".to_string()),
            owner_required_tiers: vec!["tier1".to_string(), "tier0".to_string()],
            hooks: BTreeMap::from([("pre_commit".to_string(), "dbcanon gate".to_string())]),
            ..ProjectConfig::default()
        };
        cfg.normalize_sorted();
        assert_eq!(cfg.owner_required_tiers, vec!["tier0", "tier1"]);
        assert_eq!(
            serde_json::from_str::<ProjectConfig>(&serde_json::to_string(&cfg).unwrap()).unwrap(),
            cfg
        );
    }
}
