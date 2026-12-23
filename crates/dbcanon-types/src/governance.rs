use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const GOVERNANCE_SCHEMA_VERSION: &str = "1.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum SecurityLevel {
    L1,
    L2,
    L3,
    L4,
}

impl SecurityLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::L1 => "L1",
            Self::L2 => "L2",
            Self::L3 => "L3",
            Self::L4 => "L4",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_uppercase().as_str() {
            "L1" | "PUBLIC" => Some(Self::L1),
            "L2" | "INTERNAL" => Some(Self::L2),
            "L3" | "CONFIDENTIAL" | "SENSITIVE" => Some(Self::L3),
            "L4" | "RESTRICTED" | "SECRET" => Some(Self::L4),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PiiState {
    Suspected,
    Confirmed,
    Dismissed,
}

impl PiiState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Suspected => "suspected",
            Self::Confirmed => "confirmed",
            Self::Dismissed => "dismissed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "suspected" => Some(Self::Suspected),
            "confirmed" => Some(Self::Confirmed),
            "dismissed" | "none" | "false" => Some(Self::Dismissed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PiiCategory {
    Secret,
    Phone,
    Email,
    IdCard,
    BankCard,
    Name,
    Address,
    Ip,
    Custom,
}

impl PiiCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Secret => "secret",
            Self::Phone => "phone",
            Self::Email => "email",
            Self::IdCard => "id_card",
            Self::BankCard => "bank_card",
            Self::Name => "name",
            Self::Address => "address",
            Self::Ip => "ip",
            Self::Custom => "custom",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "secret" | "credential" | "password" => Some(Self::Secret),
            "phone" | "mobile" => Some(Self::Phone),
            "email" | "mail" => Some(Self::Email),
            "id_card" | "idcard" | "ssn" => Some(Self::IdCard),
            "bank_card" | "bankcard" => Some(Self::BankCard),
            "name" | "real_name" => Some(Self::Name),
            "address" => Some(Self::Address),
            "ip" | "ip_address" => Some(Self::Ip),
            "custom" | "other" => Some(Self::Custom),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MaskPolicy {
    #[default]
    Auto,
    Partial,
    Redact,
    None,
}

impl MaskPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Partial => "partial",
            Self::Redact => "redact",
            Self::None => "none",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "partial" | "mask" => Some(Self::Partial),
            "redact" | "full" => Some(Self::Redact),
            "none" | "unmasked" => Some(Self::None),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ColumnGovernance {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_level: Option<SecurityLevel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pii_state: Option<PiiState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pii_category: Option<PiiCategory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask_policy: Option<MaskPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed_at: Option<String>,
}

impl ColumnGovernance {
    pub fn is_empty(&self) -> bool {
        self.security_level.is_none()
            && self.pii_state.is_none()
            && self.pii_category.is_none()
            && self.mask_policy.is_none()
            && self.reviewed_by.is_none()
            && self.reviewed_at.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TableGovernance {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_level: Option<SecurityLevel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub columns: BTreeMap<String, ColumnGovernance>,
}

impl TableGovernance {
    pub fn is_empty(&self) -> bool {
        self.security_level.is_none()
            && self.owner.is_none()
            && self.domain.is_none()
            && self.tags.is_empty()
            && self.columns.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GovernanceAuditEntry {
    pub action: String,
    pub affected_count: usize,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GovernanceDocument {
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tables: BTreeMap<String, TableGovernance>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pii_ignore: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audit_log: Vec<GovernanceAuditEntry>,
}

fn default_version() -> String {
    GOVERNANCE_SCHEMA_VERSION.to_string()
}

impl Default for GovernanceDocument {
    fn default() -> Self {
        Self {
            version: default_version(),
            tables: BTreeMap::new(),
            pii_ignore: Vec::new(),
            audit_log: Vec::new(),
        }
    }
}

impl GovernanceDocument {
    pub fn is_pii_ignored(&self, table: &str, column: &str) -> bool {
        if self.pii_ignore.is_empty() {
            return false;
        }
        let t_low = table.trim().to_ascii_lowercase();
        let c_low = column.trim().to_ascii_lowercase();
        let full = format!("{t_low}.{c_low}");
        let bare = t_low
            .rsplit_once('.')
            .map(|(_, right)| right)
            .unwrap_or(t_low.as_str());
        let bare_full = format!("{bare}.{c_low}");
        self.pii_ignore.iter().any(|raw| {
            let pat = raw.trim().to_ascii_lowercase();
            if pat.is_empty() {
                return false;
            }
            if pat == full || pat == bare_full {
                return true;
            }
            if let Some(col_pat) = pat.strip_prefix("*.") {
                return col_pat == c_low
                    || col_pat
                        .strip_suffix('*')
                        .is_some_and(|prefix| c_low.starts_with(prefix));
            }
            if let Some(prefix) = pat.strip_suffix('*') {
                return full.starts_with(prefix) || bare_full.starts_with(prefix);
            }
            false
        })
    }

    pub fn record_audit(
        &mut self,
        action: impl Into<String>,
        affected_count: usize,
        summary: impl Into<String>,
        actor: Option<String>,
        timestamp: Option<String>,
    ) {
        self.audit_log.push(GovernanceAuditEntry {
            action: action.into(),
            affected_count,
            summary: summary.into(),
            actor,
            timestamp,
        });
        const MAX_AUDIT_ENTRIES: usize = 100;
        if self.audit_log.len() > MAX_AUDIT_ENTRIES {
            let drop_count = self.audit_log.len() - MAX_AUDIT_ENTRIES;
            self.audit_log.drain(0..drop_count);
        }
    }
}

pub fn detect_pii_confidence(column_name: &str) -> Option<&'static str> {
    let lower = column_name.trim().to_ascii_lowercase();
    let category = detect_pii_heuristic(&lower)?;
    let confidence = match category {
        PiiCategory::Secret | PiiCategory::IdCard | PiiCategory::BankCard | PiiCategory::Email => {
            "high"
        }
        PiiCategory::Phone | PiiCategory::Ip => {
            if lower == "phone"
                || lower == "mobile"
                || lower == "email"
                || lower.ends_with("_phone")
                || lower.ends_with("_mobile")
                || lower == "ip"
                || lower.ends_with("_ip")
            {
                "high"
            } else {
                "medium"
            }
        }
        PiiCategory::Name | PiiCategory::Address => "medium",
        PiiCategory::Custom => "low",
    };
    Some(confidence)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectiveColumnGovernance {
    pub security_level: Option<SecurityLevel>,
    pub pii_state: Option<PiiState>,
    pub pii_category: Option<PiiCategory>,
    pub mask_policy: MaskPolicy,
    pub owner: Option<String>,
    pub domain: Option<String>,
}

pub fn detect_pii_heuristic(column_name: &str) -> Option<PiiCategory> {
    let lower = column_name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if [
        "password",
        "passwd",
        "pwd",
        "secret",
        "token",
        "api_key",
        "private_key",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return Some(PiiCategory::Secret);
    }
    if ["id_card", "idcard", "identity_no", "ssn", "passport"]
        .iter()
        .any(|k| lower.contains(k))
    {
        return Some(PiiCategory::IdCard);
    }
    if ["bank_card", "bankcard", "card_no", "iban"]
        .iter()
        .any(|k| lower.contains(k))
    {
        return Some(PiiCategory::BankCard);
    }
    if ["phone", "mobile", "tel", "cellphone"]
        .iter()
        .any(|k| lower.contains(k))
    {
        return Some(PiiCategory::Phone);
    }
    if ["email", "e_mail", "mail"]
        .iter()
        .any(|k| lower.contains(k))
    {
        return Some(PiiCategory::Email);
    }
    if [
        "real_name",
        "full_name",
        "true_name",
        "customer_name",
        "user_name",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return Some(PiiCategory::Name);
    }
    if ["address", "home_addr", "detail_addr"]
        .iter()
        .any(|k| lower.contains(k))
    {
        return Some(PiiCategory::Address);
    }
    if lower == "ip" || lower.ends_with("_ip") || lower.contains("ip_addr") {
        return Some(PiiCategory::Ip);
    }
    None
}

pub fn lookup_table_governance<'a>(
    doc: &'a GovernanceDocument,
    table_name: &str,
) -> Option<&'a TableGovernance> {
    if let Some(exact) = doc.tables.get(table_name) {
        return Some(exact);
    }
    let bare = table_name.rsplit('.').next().unwrap_or(table_name);
    doc.tables.get(bare).or_else(|| {
        doc.tables
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(table_name) || key.eq_ignore_ascii_case(bare))
            .map(|(_, value)| value)
    })
}

pub fn resolve_column_governance(
    table_name: &str,
    column_name: &str,
    doc: Option<&GovernanceDocument>,
) -> EffectiveColumnGovernance {
    let table_gov = doc.and_then(|d| lookup_table_governance(d, table_name));
    let col_gov = table_gov.and_then(|tg| {
        tg.columns.get(column_name).or_else(|| {
            tg.columns
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(column_name))
                .map(|(_, v)| v)
        })
    });

    let heuristic = detect_pii_heuristic(column_name);
    let pii_state = match col_gov.and_then(|c| c.pii_state) {
        Some(explicit) => Some(explicit),
        None => heuristic.map(|_| PiiState::Suspected),
    };

    let pii_category = match pii_state {
        Some(PiiState::Dismissed) => None,
        Some(_) => col_gov.and_then(|c| c.pii_category).or(heuristic),
        None => None,
    };

    let min_pii_level = match (pii_state, pii_category) {
        (Some(PiiState::Confirmed | PiiState::Suspected), Some(PiiCategory::Secret)) => {
            Some(SecurityLevel::L4)
        }
        (Some(PiiState::Confirmed | PiiState::Suspected), _) => Some(SecurityLevel::L3),
        _ => None,
    };

    let explicit_or_table = col_gov
        .and_then(|c| c.security_level)
        .or_else(|| table_gov.and_then(|t| t.security_level));

    let security_level = match (explicit_or_table, min_pii_level) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };

    let mask_policy = match col_gov.and_then(|c| c.mask_policy) {
        Some(MaskPolicy::Auto) | None => match pii_state {
            Some(PiiState::Dismissed) => {
                if security_level == Some(SecurityLevel::L4) {
                    MaskPolicy::Redact
                } else {
                    MaskPolicy::None
                }
            }
            Some(PiiState::Confirmed | PiiState::Suspected) => {
                if pii_category == Some(PiiCategory::Secret)
                    || security_level == Some(SecurityLevel::L4)
                {
                    MaskPolicy::Redact
                } else {
                    MaskPolicy::Partial
                }
            }
            None => match security_level {
                Some(SecurityLevel::L4) => MaskPolicy::Redact,
                Some(SecurityLevel::L3) => MaskPolicy::Partial,
                _ => MaskPolicy::None,
            },
        },
        Some(explicit) => explicit,
    };

    EffectiveColumnGovernance {
        security_level,
        pii_state,
        pii_category,
        mask_policy,
        owner: table_gov.and_then(|t| t.owner.clone()),
        domain: table_gov.and_then(|t| t.domain.clone()),
    }
}

pub fn effective_table_security_level(
    table_name: &str,
    column_names: &[&str],
    doc: Option<&GovernanceDocument>,
) -> Option<SecurityLevel> {
    let mut level = doc
        .and_then(|d| lookup_table_governance(d, table_name))
        .and_then(|t| t.security_level);
    for col in column_names {
        let col_level = resolve_column_governance(table_name, col, doc).security_level;
        level = match (level, col_level) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
    }
    level
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heuristic_detects_secret_as_l4_redact_and_phone_as_l3_partial() {
        let secret = resolve_column_governance("users", "api_key_hash", None);
        assert_eq!(secret.pii_state, Some(PiiState::Suspected));
        assert_eq!(secret.pii_category, Some(PiiCategory::Secret));
        assert_eq!(secret.security_level, Some(SecurityLevel::L4));
        assert_eq!(secret.mask_policy, MaskPolicy::Redact);

        let phone = resolve_column_governance("users", "mobile_no", None);
        assert_eq!(phone.pii_state, Some(PiiState::Suspected));
        assert_eq!(phone.pii_category, Some(PiiCategory::Phone));
        assert_eq!(phone.security_level, Some(SecurityLevel::L3));
        assert_eq!(phone.mask_policy, MaskPolicy::Partial);
    }

    #[test]
    fn dismissed_pii_unmasks_false_positives() {
        let mut doc = GovernanceDocument::default();
        let mut tg = TableGovernance {
            security_level: Some(SecurityLevel::L2),
            owner: Some("growth-team".to_string()),
            domain: Some("CRM".to_string()),
            tags: vec!["core".to_string()],
            columns: BTreeMap::new(),
        };
        tg.columns.insert(
            "email_send_count".to_string(),
            ColumnGovernance {
                pii_state: Some(PiiState::Dismissed),
                ..ColumnGovernance::default()
            },
        );
        doc.tables.insert("crm.campaigns".to_string(), tg);

        let resolved = resolve_column_governance("crm.campaigns", "email_send_count", Some(&doc));
        assert_eq!(resolved.pii_state, Some(PiiState::Dismissed));
        assert_eq!(resolved.security_level, Some(SecurityLevel::L2));
        assert_eq!(resolved.mask_policy, MaskPolicy::None);
        assert_eq!(resolved.owner.as_deref(), Some("growth-team"));
        assert_eq!(resolved.domain.as_deref(), Some("CRM"));
    }

    #[test]
    fn confirmed_pii_elevates_table_security_level() {
        let mut doc = GovernanceDocument::default();
        let mut tg = TableGovernance {
            security_level: Some(SecurityLevel::L1),
            ..TableGovernance::default()
        };
        tg.columns.insert(
            "custom_gov_id".to_string(),
            ColumnGovernance {
                pii_state: Some(PiiState::Confirmed),
                pii_category: Some(PiiCategory::IdCard),
                ..ColumnGovernance::default()
            },
        );
        doc.tables.insert("orders".to_string(), tg);

        let level = effective_table_security_level("orders", &["id", "custom_gov_id"], Some(&doc));
        assert_eq!(level, Some(SecurityLevel::L3));
    }
}
