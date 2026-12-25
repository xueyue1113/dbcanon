use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use dbcanon_types::active_gov::MaskingSpec;
use dbcanon_types::digest::sha256_hex;
use dbcanon_types::enterprise_gov::{
    ComplianceControl, CompliancePack, CustomDetector, CustomDetectorSpec, FederationSpec,
};
use dbcanon_types::governance::{
    detect_pii_heuristic, GovernanceDocument, PiiCategory, PiiState, SecurityLevel, TableGovernance,
};
use dbcanon_types::standards::GlossaryDocument;
use dbcanon_types::{Catalog, DbCanonError};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComplianceStatus {
    Pass,
    Partial,
    Fail,
}

impl ComplianceStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Partial => "partial",
            Self::Fail => "fail",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComplianceControlResult {
    pub id: String,
    pub clause: String,
    pub title: String,
    pub check_kind: String,
    pub status: ComplianceStatus,
    pub evidence: String,
    pub remediation: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComplianceReport {
    pub pack_id: String,
    pub pack_name: String,
    pub version: String,
    pub jurisdiction: String,
    pub controls: Vec<ComplianceControlResult>,
    pub pass_count: usize,
    pub partial_count: usize,
    pub fail_count: usize,
    pub coverage_pct: f64,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvidenceBundle {
    pub operator: String,
    pub timestamp_iso: String,
    pub schema_version: u32,
    pub report_count: usize,
    pub overall_coverage_pct: f64,
    pub catalog_tables: usize,
    pub catalog_columns: usize,
    pub classified_tables: usize,
    pub reports: Vec<ComplianceReport>,
    pub sha256sums: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DsarColumnMatch {
    pub table: String,
    pub column: String,
    pub match_reason: String,
    pub security_level: Option<String>,
    pub pii_category: Option<String>,
    pub has_owner: bool,
    pub owner: Option<String>,
    pub retention_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DsarMapReport {
    pub subject_key: String,
    pub tables_impacted: usize,
    pub subject_key_tables: Vec<String>,
    pub columns: Vec<DsarColumnMatch>,
    pub unclassified_personal_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossBorderFlowFinding {
    pub from_source: String,
    pub from_table: String,
    pub from_residency: String,
    pub to_source: String,
    pub to_table: String,
    pub to_residency: String,
    pub max_level: String,
    pub severity: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinimizationFinding {
    pub table: String,
    pub column: String,
    pub security_level: String,
    pub table_width: usize,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomDetectorHit {
    pub detector_id: String,
    pub detector_name: String,
    pub table: String,
    pub column: String,
    pub security_level: String,
    pub matched_count: usize,
    pub sample_count: usize,
    pub check_digit_passed: Option<bool>,
    pub reason: String,
}

fn ctrl(
    id: &str,
    clause: &str,
    title: &str,
    description: &str,
    check_kind: &str,
    min_level: &str,
) -> ComplianceControl {
    ComplianceControl {
        id: id.to_string(),
        clause: clause.to_string(),
        title: title.to_string(),
        description: description.to_string(),
        check_kind: check_kind.to_string(),
        min_level: min_level.to_string(),
    }
}

pub fn builtin_compliance_packs() -> Vec<CompliancePack> {
    let mut packs = vec![
        CompliancePack {
            schema_version: 1,
            id: "pipl".into(),
            name: "PIPL Personal Information Protection Law".into(),
            version: "2021.11".into(),
            jurisdiction: "CN".into(),
            controls: vec![
                ctrl(
                    "pipl-51-1",
                    "Art. 51(1)",
                    "Internal Security Classification",
                    "Classify personal information tables and sensitive columns.",
                    "classification_coverage",
                    "L3",
                ),
                ctrl(
                    "pipl-51-2",
                    "Art. 51(2)",
                    "De-identification & Masking",
                    "Apply masking bindings to confirmed sensitive personal columns.",
                    "pii_masking",
                    "L3",
                ),
                ctrl(
                    "pipl-51-3",
                    "Art. 51(3)",
                    "Encryption in Transit",
                    "Protect database connections carrying personal data with TLS.",
                    "encryption_tls",
                    "L3",
                ),
                ctrl(
                    "pipl-51-4",
                    "Art. 51(4)",
                    "Access & Audit Trail",
                    "Maintain governance audit logging for sensitive assets.",
                    "audit_logging",
                    "L3",
                ),
                ctrl(
                    "pipl-28",
                    "Art. 28",
                    "Sensitive Personal Data Leveling",
                    "Assign L3/L4 security levels to sensitive PII columns.",
                    "min_security_level",
                    "L3",
                ),
            ],
        },
        CompliancePack {
            schema_version: 1,
            id: "dsl".into(),
            name: "DSL Data Security Law".into(),
            version: "2021.09".into(),
            jurisdiction: "CN".into(),
            controls: vec![
                ctrl(
                    "dsl-21",
                    "Art. 21",
                    "Tiered Data Classification",
                    "Maintain catalog-wide classification and security level labels.",
                    "classification_coverage",
                    "L2",
                ),
                ctrl(
                    "dsl-27-owner",
                    "Art. 27",
                    "Data Ownership & Stewardship",
                    "Assign accountable owners and domains to governed tables.",
                    "retention_or_owner",
                    "L2",
                ),
                ctrl(
                    "dsl-27-audit",
                    "Art. 27",
                    "Security Audit Log",
                    "Enable audit log records for governance and schema changes.",
                    "audit_logging",
                    "L2",
                ),
                ctrl(
                    "dsl-29",
                    "Art. 29",
                    "Risk Monitoring & Masking",
                    "Mask high-sensitivity L3/L4 columns to mitigate exposure.",
                    "pii_masking",
                    "L3",
                ),
            ],
        },
        CompliancePack {
            schema_version: 1,
            id: "gdpr".into(),
            name: "GDPR General Data Protection Regulation".into(),
            version: "2016/679".into(),
            jurisdiction: "EU".into(),
            controls: vec![
                ctrl(
                    "gdpr-5-1-c",
                    "Art. 5(1)(c)",
                    "Data Minimization Review",
                    "Ensure personal data assets are classified and scoped to purpose.",
                    "classification_coverage",
                    "L3",
                ),
                ctrl(
                    "gdpr-15",
                    "Art. 15",
                    "Subject Access Ownership",
                    "Assign owners for tables containing personal data to handle DSARs.",
                    "retention_or_owner",
                    "L3",
                ),
                ctrl(
                    "gdpr-32-mask",
                    "Art. 32(1)(a)",
                    "Pseudonymisation & Masking",
                    "Apply masking or pseudonymisation to personal identifiers.",
                    "pii_masking",
                    "L3",
                ),
                ctrl(
                    "gdpr-32-tls",
                    "Art. 32(1)(a)",
                    "Transport Encryption",
                    "Encrypt data in transit using TLS.",
                    "encryption_tls",
                    "L3",
                ),
                ctrl(
                    "gdpr-30",
                    "Art. 30",
                    "Records of Processing Activities",
                    "Maintain governance audit logs for processing records.",
                    "audit_logging",
                    "L2",
                ),
            ],
        },
        CompliancePack {
            schema_version: 1,
            id: "soc2".into(),
            name: "SOC 2 Type II Trust Services Criteria".into(),
            version: "2017".into(),
            jurisdiction: "GLOBAL".into(),
            controls: vec![
                ctrl(
                    "soc2-cc6-1",
                    "CC6.1",
                    "Asset Inventory & Classification",
                    "Classify data assets and assign sensitivity levels.",
                    "classification_coverage",
                    "L2",
                ),
                ctrl(
                    "soc2-cc6-7",
                    "CC6.7",
                    "Transmission Protection",
                    "Require TLS encryption for database transport.",
                    "encryption_tls",
                    "L2",
                ),
                ctrl(
                    "soc2-cc7-2",
                    "CC7.2",
                    "Change & Access Audit Logging",
                    "Record governance and policy modifications in audit logs.",
                    "audit_logging",
                    "L2",
                ),
                ctrl(
                    "soc2-cc8-1",
                    "CC8.1",
                    "Review Sign-off Coverage",
                    "Review sensitive columns with explicit reviewer attribution.",
                    "access_review",
                    "L3",
                ),
                ctrl(
                    "soc2-c1-1",
                    "C1.1",
                    "Confidential Data Masking",
                    "Protect L3/L4 confidential columns with masking bindings.",
                    "pii_masking",
                    "L3",
                ),
            ],
        },
        CompliancePack {
            schema_version: 1,
            id: "pci-dss".into(),
            name: "PCI-DSS Payment Card Industry Data Security Standard".into(),
            version: "4.0".into(),
            jurisdiction: "GLOBAL".into(),
            controls: vec![
                ctrl(
                    "pci-3-1",
                    "Req. 3.1",
                    "Cardholder Data Inventory",
                    "Classify all tables and columns handling payment data.",
                    "classification_coverage",
                    "L4",
                ),
                ctrl(
                    "pci-3-4",
                    "Req. 3.4",
                    "PAN Masking & Rendering Unreadable",
                    "Mask cardholder and L4 restricted columns.",
                    "pii_masking",
                    "L4",
                ),
                ctrl(
                    "pci-4-2",
                    "Req. 4.2",
                    "Strong Cryptography in Transit",
                    "Require TLS encryption for cardholder data transmission.",
                    "encryption_tls",
                    "L4",
                ),
                ctrl(
                    "pci-10-2",
                    "Req. 10.2",
                    "Audit Log Retention",
                    "Maintain immutable audit logs for sensitive data governance.",
                    "audit_logging",
                    "L3",
                ),
                ctrl(
                    "pci-12-5",
                    "Req. 12.5",
                    "Minimum Security Level Enforcement",
                    "Mark payment/sensitive columns as L3 or L4.",
                    "min_security_level",
                    "L4",
                ),
            ],
        },
        CompliancePack {
            schema_version: 1,
            id: "hipaa".into(),
            name: "HIPAA Security & Privacy Rule".into(),
            version: "2013".into(),
            jurisdiction: "US".into(),
            controls: vec![
                ctrl(
                    "hipaa-164-308",
                    "164.308(a)(1)",
                    "ePHI Risk Inventory",
                    "Classify tables and assign accountable stewards for ePHI.",
                    "classification_coverage",
                    "L3",
                ),
                ctrl(
                    "hipaa-164-312-a",
                    "164.312(a)(2)(iv)",
                    "De-identification & Masking",
                    "Apply masking rules to sensitive personal/health fields.",
                    "pii_masking",
                    "L3",
                ),
                ctrl(
                    "hipaa-164-312-b",
                    "164.312(b)",
                    "Audit Controls",
                    "Enable governance audit logging for access and changes.",
                    "audit_logging",
                    "L3",
                ),
                ctrl(
                    "hipaa-164-312-e",
                    "164.312(e)(1)",
                    "Transmission Security",
                    "Protect transmitted data with TLS encryption.",
                    "encryption_tls",
                    "L3",
                ),
                ctrl(
                    "hipaa-164-308-r",
                    "164.308(a)(8)",
                    "Periodic Review Attestation",
                    "Ensure sensitive fields have recorded reviewer sign-offs.",
                    "access_review",
                    "L3",
                ),
            ],
        },
    ];
    for pack in &mut packs {
        pack.normalize_sorted();
    }
    packs.sort_by_key(|p| p.id.to_ascii_lowercase());
    packs
}

fn find_table_gov<'a>(
    gov: &'a GovernanceDocument,
    table_name: &str,
) -> Option<&'a TableGovernance> {
    if let Some(tg) = gov.tables.get(table_name) {
        return Some(tg);
    }
    let lower = table_name.trim().to_ascii_lowercase();
    let bare = lower.rsplit('.').next().unwrap_or(&lower);
    gov.tables.iter().find_map(|(key, val)| {
        let k_low = key.trim().to_ascii_lowercase();
        let k_bare = k_low.rsplit('.').next().unwrap_or(&k_low);
        if k_low == lower || k_bare == bare {
            Some(val)
        } else {
            None
        }
    })
}

fn resolve_col_level(
    gov: &GovernanceDocument,
    table_name: &str,
    column_name: &str,
) -> Option<SecurityLevel> {
    let tg = find_table_gov(gov, table_name)?;
    if let Some(cg) = tg.columns.get(column_name).or_else(|| {
        tg.columns
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(column_name))
            .map(|(_, v)| v)
    }) {
        if cg.security_level.is_some() {
            return cg.security_level;
        }
    }
    tg.security_level
}

fn resolve_table_max_level(gov: &GovernanceDocument, table_name: &str) -> Option<SecurityLevel> {
    let tg = find_table_gov(gov, table_name)?;
    let mut best = tg.security_level;
    for cg in tg.columns.values() {
        if let Some(lv) = cg.security_level {
            best = Some(match best {
                Some(prev) => prev.max(lv),
                None => lv,
            });
        }
    }
    best
}

fn has_mask_binding(masking: Option<&MaskingSpec>, table: &str, column: &str) -> bool {
    let Some(spec) = masking else {
        return false;
    };
    let t_low = table.trim().to_ascii_lowercase();
    let t_bare = t_low.rsplit('.').next().unwrap_or(&t_low);
    let c_low = column.trim().to_ascii_lowercase();
    spec.bindings.iter().any(|b| {
        if !b.enabled {
            return false;
        }
        let bt = b.table.trim().to_ascii_lowercase();
        let bt_bare = bt.rsplit('.').next().unwrap_or(&bt);
        (bt == t_low || bt_bare == t_bare) && b.column.trim().eq_ignore_ascii_case(&c_low)
    })
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn evaluate_control(
    control: &ComplianceControl,
    catalog: &Catalog,
    gov: &GovernanceDocument,
    masking: Option<&MaskingSpec>,
    has_tls: bool,
    has_audit_log: bool,
) -> ComplianceControlResult {
    let total_tables = catalog.tables.len();
    let classified_tables = catalog
        .tables
        .iter()
        .filter(|t| {
            find_table_gov(gov, &t.name)
                .is_some_and(|tg| tg.security_level.is_some() || !tg.columns.is_empty())
        })
        .count();
    let owned_tables = catalog
        .tables
        .iter()
        .filter(|t| {
            find_table_gov(gov, &t.name)
                .is_some_and(|tg| tg.owner.as_deref().is_some_and(|o| !o.trim().is_empty()))
        })
        .count();

    let min_level = SecurityLevel::parse(&control.min_level).unwrap_or(SecurityLevel::L3);
    let mut sensitive_cols = 0usize;
    let mut masked_cols = 0usize;
    let mut leveled_cols = 0usize;
    let mut reviewed_cols = 0usize;
    let mut pii_candidates = 0usize;

    for table in &catalog.tables {
        let tg = find_table_gov(gov, &table.name);
        for col in &table.columns {
            let cg = tg.and_then(|g| {
                g.columns.get(&col.name).or_else(|| {
                    g.columns
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case(&col.name))
                        .map(|(_, v)| v)
                })
            });
            let eff_level = cg
                .and_then(|c| c.security_level)
                .or_else(|| tg.and_then(|g| g.security_level));
            let is_pii_suspected = !gov.is_pii_ignored(&table.name, &col.name)
                && (cg.is_some_and(|c| c.pii_state == Some(PiiState::Confirmed))
                    || detect_pii_heuristic(&col.name).is_some());
            if is_pii_suspected {
                pii_candidates += 1;
                if eff_level.is_some_and(|lv| lv >= min_level.min(SecurityLevel::L3)) {
                    leveled_cols += 1;
                }
            }
            if eff_level.is_some_and(|lv| lv >= SecurityLevel::L3) || is_pii_suspected {
                sensitive_cols += 1;
                if has_mask_binding(masking, &table.name, &col.name) {
                    masked_cols += 1;
                }
                if cg.is_some_and(|c| {
                    c.reviewed_by
                        .as_deref()
                        .is_some_and(|r| !r.trim().is_empty())
                }) {
                    reviewed_cols += 1;
                }
            }
        }
    }

    let (status, evidence, remediation) = match control.check_kind.as_str() {
        "classification_coverage" => {
            if total_tables == 0 {
                (
                    ComplianceStatus::Partial,
                    "catalog has 0 tables".into(),
                    "Scan a database catalog to evaluate classification coverage.".into(),
                )
            } else {
                let pct = classified_tables as f64 * 100.0 / total_tables as f64;
                let st = if pct >= 80.0 {
                    ComplianceStatus::Pass
                } else if pct >= 30.0 {
                    ComplianceStatus::Partial
                } else {
                    ComplianceStatus::Fail
                };
                (
                    st,
                    format!(
                        "{classified_tables}/{total_tables} tables classified ({:.1}%)",
                        pct
                    ),
                    if st == ComplianceStatus::Pass {
                        String::new()
                    } else {
                        "Assign security_level entries in governance.yaml to cover >=80% of tables."
                            .into()
                    },
                )
            }
        }
        "pii_masking" => {
            if sensitive_cols == 0 {
                (
                    ComplianceStatus::Pass,
                    "no sensitive L3/L4 or PII candidate columns detected".into(),
                    String::new(),
                )
            } else {
                let pct = masked_cols as f64 * 100.0 / sensitive_cols as f64;
                let st = if pct >= 100.0 {
                    ComplianceStatus::Pass
                } else if pct > 0.0 {
                    ComplianceStatus::Partial
                } else {
                    ComplianceStatus::Fail
                };
                (
                    st,
                    format!(
                        "{masked_cols}/{sensitive_cols} sensitive columns masked ({:.1}%)",
                        pct
                    ),
                    if st == ComplianceStatus::Pass {
                        String::new()
                    } else {
                        "Add enabled masking bindings in .dbcanon/masking.yaml for all sensitive columns."
                            .into()
                    },
                )
            }
        }
        "encryption_tls" => {
            if has_tls {
                (
                    ComplianceStatus::Pass,
                    "TLS transport encryption enabled".into(),
                    String::new(),
                )
            } else {
                (
                    ComplianceStatus::Fail,
                    "TLS transport encryption is not confirmed".into(),
                    "Enable TLS/SSL on database connections and verify certificate validation."
                        .into(),
                )
            }
        }
        "audit_logging" => {
            let log_active = has_audit_log || !gov.audit_log.is_empty();
            if log_active {
                (
                    ComplianceStatus::Pass,
                    format!(
                        "audit logging active ({} recorded governance entries)",
                        gov.audit_log.len()
                    ),
                    String::new(),
                )
            } else {
                (
                    ComplianceStatus::Fail,
                    "no audit logging configured and governance audit_log is empty".into(),
                    "Enable audit logging for database access and governance mutations.".into(),
                )
            }
        }
        "min_security_level" => {
            if pii_candidates == 0 {
                (
                    ComplianceStatus::Pass,
                    "no PII candidate columns requiring level enforcement".into(),
                    String::new(),
                )
            } else {
                let pct = leveled_cols as f64 * 100.0 / pii_candidates as f64;
                let st = if pct >= 100.0 {
                    ComplianceStatus::Pass
                } else if pct > 0.0 {
                    ComplianceStatus::Partial
                } else {
                    ComplianceStatus::Fail
                };
                (
                    st,
                    format!(
                        "{leveled_cols}/{pii_candidates} PII columns assigned >= {} ({:.1}%)",
                        min_level.min(SecurityLevel::L3).as_str(),
                        pct
                    ),
                    if st == ComplianceStatus::Pass {
                        String::new()
                    } else {
                        "Set security_level to L3 or L4 on every PII candidate column.".into()
                    },
                )
            }
        }
        "retention_or_owner" => {
            if total_tables == 0 {
                (
                    ComplianceStatus::Partial,
                    "catalog has 0 tables".into(),
                    "Scan a catalog and assign table owners.".into(),
                )
            } else {
                let pct = owned_tables as f64 * 100.0 / total_tables as f64;
                let st = if pct >= 80.0 {
                    ComplianceStatus::Pass
                } else if pct >= 30.0 {
                    ComplianceStatus::Partial
                } else {
                    ComplianceStatus::Fail
                };
                (
                    st,
                    format!(
                        "{owned_tables}/{total_tables} tables have an owner ({:.1}%)",
                        pct
                    ),
                    if st == ComplianceStatus::Pass {
                        String::new()
                    } else {
                        "Assign table owners in governance.yaml for accountability and retention."
                            .into()
                    },
                )
            }
        }
        "access_review" => {
            if sensitive_cols == 0 {
                (
                    ComplianceStatus::Pass,
                    "no sensitive columns requiring review sign-off".into(),
                    String::new(),
                )
            } else {
                let pct = reviewed_cols as f64 * 100.0 / sensitive_cols as f64;
                let st = if pct >= 80.0 {
                    ComplianceStatus::Pass
                } else if pct > 0.0 {
                    ComplianceStatus::Partial
                } else {
                    ComplianceStatus::Fail
                };
                (
                    st,
                    format!(
                        "{reviewed_cols}/{sensitive_cols} sensitive columns reviewed ({:.1}%)",
                        pct
                    ),
                    if st == ComplianceStatus::Pass {
                        String::new()
                    } else {
                        "Record reviewed_by attestations on sensitive columns.".into()
                    },
                )
            }
        }
        other => (
            ComplianceStatus::Partial,
            format!("unrecognized check_kind '{other}' requires manual review"),
            "Map this control to a built-in check_kind or attach manual audit evidence.".into(),
        ),
    };

    ComplianceControlResult {
        id: control.id.clone(),
        clause: control.clause.clone(),
        title: control.title.clone(),
        check_kind: control.check_kind.clone(),
        status,
        evidence,
        remediation,
    }
}

pub fn evaluate_compliance_pack(
    pack: &CompliancePack,
    catalog: &Catalog,
    gov: &GovernanceDocument,
    masking: Option<&MaskingSpec>,
    has_tls: bool,
    has_audit_log: bool,
) -> ComplianceReport {
    let mut controls = Vec::with_capacity(pack.controls.len());
    let mut pass_count = 0usize;
    let mut partial_count = 0usize;
    let mut fail_count = 0usize;
    for control in &pack.controls {
        let res = evaluate_control(control, catalog, gov, masking, has_tls, has_audit_log);
        match res.status {
            ComplianceStatus::Pass => pass_count += 1,
            ComplianceStatus::Partial => partial_count += 1,
            ComplianceStatus::Fail => fail_count += 1,
        }
        controls.push(res);
    }
    controls.sort_by_key(|c| c.id.to_ascii_lowercase());
    let total = controls.len();
    let coverage_pct = if total == 0 {
        100.0
    } else {
        round1(((pass_count as f64) + (partial_count as f64) * 0.5) * 100.0 / total as f64)
    };
    let summary = format!(
        "{}: {pass_count} pass, {partial_count} partial, {fail_count} fail ({coverage_pct:.1}% coverage)",
        pack.id
    );
    ComplianceReport {
        pack_id: pack.id.clone(),
        pack_name: pack.name.clone(),
        version: pack.version.clone(),
        jurisdiction: pack.jurisdiction.clone(),
        controls,
        pass_count,
        partial_count,
        fail_count,
        coverage_pct,
        summary,
    }
}

pub fn build_evidence_bundle(
    reports: &[ComplianceReport],
    catalog: &Catalog,
    gov: &GovernanceDocument,
    operator: &str,
    timestamp_iso: &str,
) -> EvidenceBundle {
    let mut sorted_reports = reports.to_vec();
    sorted_reports.sort_by_key(|r| r.pack_id.to_ascii_lowercase());

    let mut sha256sums = BTreeMap::new();
    for report in &sorted_reports {
        let key = format!("reports/{}.json", report.pack_id);
        let body = serde_json::to_string(report).unwrap_or_default();
        sha256sums.insert(key, sha256_hex(body.as_bytes()));
    }

    let catalog_summary = serde_json::to_string(catalog).unwrap_or_default();
    sha256sums.insert(
        "catalog/snapshot.json".to_string(),
        sha256_hex(catalog_summary.as_bytes()),
    );
    let gov_summary = serde_json::to_string(gov).unwrap_or_default();
    sha256sums.insert(
        "governance/governance.json".to_string(),
        sha256_hex(gov_summary.as_bytes()),
    );

    let overall_coverage_pct = if sorted_reports.is_empty() {
        0.0
    } else {
        let sum: f64 = sorted_reports.iter().map(|r| r.coverage_pct).sum();
        round1(sum / sorted_reports.len() as f64)
    };
    let catalog_tables = catalog.tables.len();
    let catalog_columns: usize = catalog.tables.iter().map(|t| t.columns.len()).sum();
    let classified_tables = catalog
        .tables
        .iter()
        .filter(|t| {
            find_table_gov(gov, &t.name)
                .is_some_and(|tg| tg.security_level.is_some() || !tg.columns.is_empty())
        })
        .count();

    let manifest_payload = format!(
        "{operator}|{timestamp_iso}|{catalog_tables}|{catalog_columns}|{classified_tables}|{:.1}",
        overall_coverage_pct
    );
    sha256sums.insert(
        "manifest.txt".to_string(),
        sha256_hex(manifest_payload.as_bytes()),
    );

    EvidenceBundle {
        operator: operator.to_string(),
        timestamp_iso: timestamp_iso.to_string(),
        schema_version: 1,
        report_count: sorted_reports.len(),
        overall_coverage_pct,
        catalog_tables,
        catalog_columns,
        classified_tables,
        reports: sorted_reports,
        sha256sums,
    }
}

fn personal_category_hint(
    column_name: &str,
    glossary: Option<&GlossaryDocument>,
) -> Option<String> {
    if let Some(cat) = detect_pii_heuristic(column_name) {
        return Some(cat.as_str().to_string());
    }
    let lower = column_name.trim().to_ascii_lowercase();
    if let Some(doc) = glossary {
        for term in &doc.terms {
            if let Some(lv) = term.security_level {
                if lv >= SecurityLevel::L3 {
                    let en = term.en_name.trim().to_ascii_lowercase();
                    let abbr = term.abbr.trim().to_ascii_lowercase();
                    if (!en.is_empty() && lower.contains(&en))
                        || (!abbr.is_empty() && lower.split('_').any(|tok| tok == abbr))
                    {
                        return Some("glossary_sensitive".to_string());
                    }
                }
            }
        }
    }
    None
}

pub fn locate_data_subject_columns(
    catalog: &Catalog,
    gov: &GovernanceDocument,
    glossary: Option<&GlossaryDocument>,
    subject_key: &str,
) -> DsarMapReport {
    let key_low = subject_key.trim().to_ascii_lowercase();
    let mut subject_key_tables = BTreeSet::new();
    let mut fk_subject_cols: BTreeSet<(String, String)> = BTreeSet::new();

    for fk in &catalog.foreign_keys.constraints {
        if fk
            .from_columns
            .iter()
            .any(|c| c.eq_ignore_ascii_case(&key_low))
            || fk
                .to_columns
                .iter()
                .any(|c| c.eq_ignore_ascii_case(&key_low))
        {
            subject_key_tables.insert(fk.from_table.clone());
            subject_key_tables.insert(fk.to_table.clone());
            for c in &fk.from_columns {
                fk_subject_cols
                    .insert((fk.from_table.to_ascii_lowercase(), c.to_ascii_lowercase()));
            }
            for c in &fk.to_columns {
                fk_subject_cols.insert((fk.to_table.to_ascii_lowercase(), c.to_ascii_lowercase()));
            }
        }
    }

    for table in &catalog.tables {
        if table
            .columns
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(&key_low))
        {
            subject_key_tables.insert(table.name.clone());
        }
    }

    let mut columns = Vec::new();
    let mut impacted_tables = BTreeSet::new();
    let mut unclassified_personal_count = 0usize;

    for table in &catalog.tables {
        let has_subject = subject_key_tables
            .iter()
            .any(|t| t.eq_ignore_ascii_case(&table.name));
        let tg = find_table_gov(gov, &table.name);
        let owner = tg.and_then(|g| g.owner.clone());
        let has_owner = owner.as_deref().is_some_and(|o| !o.trim().is_empty());
        let retention_hint = tg.and_then(|g| {
            g.tags
                .iter()
                .find(|tag| tag.to_ascii_lowercase().starts_with("retention"))
                .cloned()
        });

        for col in &table.columns {
            let c_low = col.name.to_ascii_lowercase();
            let is_direct_key = !key_low.is_empty() && c_low == key_low;
            let is_fk_key =
                fk_subject_cols.contains(&(table.name.to_ascii_lowercase(), c_low.clone()));
            let cg = tg.and_then(|g| {
                g.columns.get(&col.name).or_else(|| {
                    g.columns
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case(&col.name))
                        .map(|(_, v)| v)
                })
            });
            let eff_level = cg
                .and_then(|c| c.security_level)
                .or_else(|| tg.and_then(|g| g.security_level));
            let gov_pii = cg
                .and_then(|c| c.pii_category)
                .map(PiiCategory::as_str)
                .map(String::from);
            let pii_cat = gov_pii
                .clone()
                .or_else(|| personal_category_hint(&col.name, glossary));

            let match_reason = if is_direct_key {
                Some("subject_key".to_string())
            } else if is_fk_key {
                Some("foreign_key".to_string())
            } else if has_subject && pii_cat.is_some() {
                Some("subject_table_personal_column".to_string())
            } else if has_subject && eff_level.is_some_and(|lv| lv >= SecurityLevel::L3) {
                Some("subject_table_sensitive_column".to_string())
            } else {
                None
            };

            if let Some(reason) = match_reason {
                if pii_cat.is_some() && eff_level.is_none() {
                    unclassified_personal_count += 1;
                }
                impacted_tables.insert(table.name.clone());
                columns.push(DsarColumnMatch {
                    table: table.name.clone(),
                    column: col.name.clone(),
                    match_reason: reason,
                    security_level: eff_level.map(|lv| lv.as_str().to_string()),
                    pii_category: pii_cat,
                    has_owner,
                    owner: owner.clone(),
                    retention_hint: retention_hint.clone(),
                });
            }
        }
    }

    columns.sort_by(|a, b| {
        (a.table.to_ascii_lowercase(), a.column.to_ascii_lowercase())
            .cmp(&(b.table.to_ascii_lowercase(), b.column.to_ascii_lowercase()))
    });

    DsarMapReport {
        subject_key: subject_key.to_string(),
        tables_impacted: impacted_tables.len(),
        subject_key_tables: subject_key_tables.into_iter().collect(),
        columns,
        unclassified_personal_count,
    }
}

pub fn audit_cross_border_flows(
    fed: &FederationSpec,
    gov: &GovernanceDocument,
) -> Vec<CrossBorderFlowFinding> {
    let source_residency: BTreeMap<String, String> = fed
        .sources
        .iter()
        .map(|s| (s.id.to_ascii_lowercase(), s.residency.trim().to_string()))
        .collect();
    let mut findings = Vec::new();
    for edge in &fed.edges {
        let from_res = source_residency
            .get(&edge.from_source.to_ascii_lowercase())
            .map(String::as_str)
            .unwrap_or("");
        let to_res = source_residency
            .get(&edge.to_source.to_ascii_lowercase())
            .map(String::as_str)
            .unwrap_or("");
        if from_res.is_empty() || to_res.is_empty() || from_res.eq_ignore_ascii_case(to_res) {
            continue;
        }
        let from_lv = resolve_table_max_level(gov, &edge.from_table);
        let to_lv = resolve_table_max_level(gov, &edge.to_table);
        let max_lv = match (from_lv, to_lv) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        if let Some(level) = max_lv {
            if level >= SecurityLevel::L3 {
                let severity = if level == SecurityLevel::L4 {
                    "critical"
                } else {
                    "warning"
                };
                findings.push(CrossBorderFlowFinding {
                    from_source: edge.from_source.clone(),
                    from_table: edge.from_table.clone(),
                    from_residency: from_res.to_string(),
                    to_source: edge.to_source.clone(),
                    to_table: edge.to_table.clone(),
                    to_residency: to_res.to_string(),
                    max_level: level.as_str().to_string(),
                    severity: severity.to_string(),
                    reason: format!(
                        "{} data flows across residency boundary {} -> {} via {} ({})",
                        level.as_str(),
                        from_res,
                        to_res,
                        edge.sync_mode,
                        edge.schedule
                    ),
                });
            }
        }
    }
    findings.sort_by(|a, b| {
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
    findings
}

pub fn audit_data_minimization(
    catalog: &Catalog,
    gov: &GovernanceDocument,
    edges: &[(String, String)],
) -> Vec<MinimizationFinding> {
    let tables_with_downstream: BTreeSet<String> = edges
        .iter()
        .map(|(from, _)| {
            let low = from.trim().to_ascii_lowercase();
            low.rsplit('.').next().unwrap_or(&low).to_string()
        })
        .collect();

    let mut findings = Vec::new();
    for table in &catalog.tables {
        let t_low = table.name.trim().to_ascii_lowercase();
        let t_bare = t_low.rsplit('.').next().unwrap_or(&t_low);
        let is_wide_or_ads = table.columns.len() >= 12
            || t_bare.starts_with("ads_")
            || t_bare.starts_with("dws_")
            || t_bare.starts_with("rpt_");
        if !is_wide_or_ads || tables_with_downstream.contains(t_bare) {
            continue;
        }
        for col in &table.columns {
            if let Some(level) = resolve_col_level(gov, &table.name, &col.name) {
                if level >= SecurityLevel::L3 {
                    findings.push(MinimizationFinding {
                        table: table.name.clone(),
                        column: col.name.clone(),
                        security_level: level.as_str().to_string(),
                        table_width: table.columns.len(),
                        reason: format!(
                            "{} column in wide/analytical table ({} cols) has no downstream reference",
                            level.as_str(),
                            table.columns.len()
                        ),
                    });
                }
            }
        }
    }
    findings.sort_by(|a, b| {
        (a.table.to_ascii_lowercase(), a.column.to_ascii_lowercase())
            .cmp(&(b.table.to_ascii_lowercase(), b.column.to_ascii_lowercase()))
    });
    findings
}

pub fn load_custom_detectors(dir: &Path) -> Result<Vec<CustomDetector>, DbCanonError> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|err| DbCanonError::Io(format!("failed to read {}: {err}", dir.display())))?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && matches!(
                    p.extension()
                        .and_then(|s| s.to_str())
                        .map(|s| s.to_ascii_lowercase())
                        .as_deref(),
                    Some("yaml") | Some("yml")
                )
        })
        .collect();
    entries.sort();

    let mut out = Vec::new();
    for path in entries {
        let text = fs::read_to_string(&path)
            .map_err(|err| DbCanonError::Io(format!("failed to read {}: {err}", path.display())))?;
        if text.trim().is_empty() {
            continue;
        }
        if let Ok(spec) = serde_yaml::from_str::<CustomDetectorSpec>(&text) {
            if !spec.detectors.is_empty() {
                out.extend(spec.detectors);
                continue;
            }
        }
        if let Ok(single) = serde_yaml::from_str::<CustomDetector>(&text) {
            out.push(single);
            continue;
        }
        if let Ok(list) = serde_yaml::from_str::<Vec<CustomDetector>>(&text) {
            out.extend(list);
            continue;
        }
        return Err(DbCanonError::Parse(format!(
            "failed to parse detector file {}",
            path.display()
        )));
    }
    out.sort_by_key(|d| d.id.to_ascii_lowercase());
    Ok(out)
}

#[derive(Debug, Clone)]
enum CharClassItem {
    Single(char),
    Range(char, char),
    Digit,
    NonDigit,
    Word,
    NonWord,
    Space,
    NonSpace,
}

#[derive(Debug, Clone)]
enum RegexAtom {
    Literal(char),
    Any,
    Digit,
    NonDigit,
    Word,
    NonWord,
    Space,
    NonSpace,
    Class {
        negated: bool,
        items: Vec<CharClassItem>,
    },
    Group(Vec<RegexBranch>),
    AnchorStart,
    AnchorEnd,
}

#[derive(Debug, Clone)]
struct RegexPiece {
    atom: RegexAtom,
    min: usize,
    max: Option<usize>,
}

#[derive(Debug, Clone)]
struct RegexBranch {
    pieces: Vec<RegexPiece>,
}

struct RegexParser<'a> {
    chars: &'a [char],
    pos: usize,
}

impl<'a> RegexParser<'a> {
    fn new(chars: &'a [char]) -> Self {
        Self { chars, pos: 0 }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += 1;
        Some(ch)
    }

    fn parse_alternation(&mut self) -> Option<Vec<RegexBranch>> {
        let mut branches = Vec::new();
        branches.push(self.parse_branch()?);
        while self.peek() == Some('|') {
            self.next();
            branches.push(self.parse_branch()?);
        }
        Some(branches)
    }

    fn parse_branch(&mut self) -> Option<RegexBranch> {
        let mut pieces = Vec::new();
        while let Some(ch) = self.peek() {
            if ch == '|' || ch == ')' {
                break;
            }
            let atom = match ch {
                '^' => {
                    self.next();
                    RegexAtom::AnchorStart
                }
                '$' => {
                    self.next();
                    RegexAtom::AnchorEnd
                }
                '.' => {
                    self.next();
                    RegexAtom::Any
                }
                '\\' => {
                    self.next();
                    match self.next()? {
                        'd' => RegexAtom::Digit,
                        'D' => RegexAtom::NonDigit,
                        'w' => RegexAtom::Word,
                        'W' => RegexAtom::NonWord,
                        's' => RegexAtom::Space,
                        'S' => RegexAtom::NonSpace,
                        other => RegexAtom::Literal(other),
                    }
                }
                '[' => self.parse_class()?,
                '(' => {
                    self.next();
                    if self.peek() == Some('?') && self.chars.get(self.pos + 1) == Some(&':') {
                        self.pos += 2;
                    }
                    let inner = self.parse_alternation()?;
                    if self.next() != Some(')') {
                        return None;
                    }
                    RegexAtom::Group(inner)
                }
                c => {
                    self.next();
                    RegexAtom::Literal(c)
                }
            };
            let (min, max) = self.parse_quantifier();
            pieces.push(RegexPiece { atom, min, max });
        }
        Some(RegexBranch { pieces })
    }

    fn parse_class(&mut self) -> Option<RegexAtom> {
        self.next();
        let negated = if self.peek() == Some('^') {
            self.next();
            true
        } else {
            false
        };
        let mut items = Vec::new();
        while let Some(ch) = self.peek() {
            if ch == ']' && !items.is_empty() {
                self.next();
                return Some(RegexAtom::Class { negated, items });
            }
            let first = if ch == '\\' {
                self.next();
                match self.next()? {
                    'd' => {
                        items.push(CharClassItem::Digit);
                        continue;
                    }
                    'D' => {
                        items.push(CharClassItem::NonDigit);
                        continue;
                    }
                    'w' => {
                        items.push(CharClassItem::Word);
                        continue;
                    }
                    'W' => {
                        items.push(CharClassItem::NonWord);
                        continue;
                    }
                    's' => {
                        items.push(CharClassItem::Space);
                        continue;
                    }
                    'S' => {
                        items.push(CharClassItem::NonSpace);
                        continue;
                    }
                    esc => esc,
                }
            } else {
                self.next()?
            };
            if self.peek() == Some('-') && self.chars.get(self.pos + 1) != Some(&']') {
                self.next();
                let end = if self.peek() == Some('\\') {
                    self.next();
                    self.next()?
                } else {
                    self.next()?
                };
                items.push(CharClassItem::Range(first, end));
            } else {
                items.push(CharClassItem::Single(first));
            }
        }
        None
    }

    fn parse_quantifier(&mut self) -> (usize, Option<usize>) {
        match self.peek() {
            Some('?') => {
                self.next();
                (0, Some(1))
            }
            Some('*') => {
                self.next();
                (0, None)
            }
            Some('+') => {
                self.next();
                (1, None)
            }
            Some('{') => {
                let save = self.pos;
                self.next();
                let Some(min) = self.parse_number() else {
                    self.pos = save;
                    return (1, Some(1));
                };
                match self.peek() {
                    Some('}') => {
                        self.next();
                        (min, Some(min))
                    }
                    Some(',') => {
                        self.next();
                        if self.peek() == Some('}') {
                            self.next();
                            (min, None)
                        } else if let Some(max) = self.parse_number() {
                            if self.peek() == Some('}') {
                                self.next();
                                (min, Some(max))
                            } else {
                                self.pos = save;
                                (1, Some(1))
                            }
                        } else {
                            self.pos = save;
                            (1, Some(1))
                        }
                    }
                    _ => {
                        self.pos = save;
                        (1, Some(1))
                    }
                }
            }
            _ => (1, Some(1)),
        }
    }

    fn parse_number(&mut self) -> Option<usize> {
        let start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.next();
        }
        if self.pos == start {
            return None;
        }
        let s: String = self.chars[start..self.pos].iter().collect();
        s.parse::<usize>().ok()
    }
}

fn char_matches_atom(atom: &RegexAtom, ch: char) -> bool {
    match atom {
        RegexAtom::Literal(expected) => *expected == ch,
        RegexAtom::Any => ch != '\n',
        RegexAtom::Digit => ch.is_ascii_digit(),
        RegexAtom::NonDigit => !ch.is_ascii_digit(),
        RegexAtom::Word => ch.is_ascii_alphanumeric() || ch == '_',
        RegexAtom::NonWord => !(ch.is_ascii_alphanumeric() || ch == '_'),
        RegexAtom::Space => ch.is_whitespace(),
        RegexAtom::NonSpace => !ch.is_whitespace(),
        RegexAtom::Class { negated, items } => {
            let hit = items.iter().any(|item| match item {
                CharClassItem::Single(c) => *c == ch,
                CharClassItem::Range(a, b) => ch >= *a && ch <= *b,
                CharClassItem::Digit => ch.is_ascii_digit(),
                CharClassItem::NonDigit => !ch.is_ascii_digit(),
                CharClassItem::Word => ch.is_ascii_alphanumeric() || ch == '_',
                CharClassItem::NonWord => !(ch.is_ascii_alphanumeric() || ch == '_'),
                CharClassItem::Space => ch.is_whitespace(),
                CharClassItem::NonSpace => !ch.is_whitespace(),
            });
            if *negated {
                !hit
            } else {
                hit
            }
        }
        RegexAtom::Group(_) | RegexAtom::AnchorStart | RegexAtom::AnchorEnd => false,
    }
}

fn match_pieces(pieces: &[RegexPiece], idx: usize, input: &[char], pos: usize) -> Vec<usize> {
    if idx >= pieces.len() {
        return vec![pos];
    }
    let piece = &pieces[idx];
    match &piece.atom {
        RegexAtom::AnchorStart => {
            if pos == 0 {
                match_pieces(pieces, idx + 1, input, pos)
            } else {
                Vec::new()
            }
        }
        RegexAtom::AnchorEnd => {
            if pos == input.len() {
                match_pieces(pieces, idx + 1, input, pos)
            } else {
                Vec::new()
            }
        }
        RegexAtom::Group(branches) => {
            let mut results = Vec::new();
            let mut states = vec![(pos, 0usize)];
            let mut seen = BTreeSet::new();
            seen.insert((pos, 0usize));
            while let Some((cur, count)) = states.pop() {
                if count >= piece.min {
                    results.extend(match_pieces(pieces, idx + 1, input, cur));
                }
                if piece.max.is_some_and(|m| count >= m) {
                    continue;
                }
                for branch in branches {
                    for next in match_pieces(&branch.pieces, 0, input, cur) {
                        if next == cur && count >= piece.min {
                            continue;
                        }
                        let st = (next, count + 1);
                        if seen.insert(st) {
                            states.push(st);
                        }
                    }
                }
            }
            results
        }
        atom => {
            let mut positions = Vec::new();
            let mut cur = pos;
            let mut count = 0usize;
            if piece.min == 0 {
                positions.push(cur);
            }
            while piece.max.is_none_or(|m| count < m) {
                let Some(&ch) = input.get(cur) else {
                    break;
                };
                if !char_matches_atom(atom, ch) {
                    break;
                }
                cur += 1;
                count += 1;
                if count >= piece.min {
                    positions.push(cur);
                }
            }
            let mut out = Vec::new();
            for p in positions.into_iter().rev() {
                out.extend(match_pieces(pieces, idx + 1, input, p));
            }
            out
        }
    }
}

fn regex_is_match(pattern: &str, text: &str) -> bool {
    let p_chars: Vec<char> = pattern.chars().collect();
    let mut parser = RegexParser::new(&p_chars);
    let Some(branches) = parser.parse_alternation() else {
        return false;
    };
    if parser.pos != p_chars.len() {
        return false;
    }
    let input: Vec<char> = text.chars().collect();
    for start in 0..=input.len() {
        for branch in &branches {
            if !match_pieces(&branch.pieces, 0, &input, start).is_empty() {
                return true;
            }
        }
    }
    false
}

fn verify_luhn(value: &str) -> bool {
    let digits: Vec<u32> = value
        .chars()
        .filter(|c| !matches!(c, ' ' | '-'))
        .filter_map(|c| c.to_digit(10))
        .collect();
    if digits.len() < 12
        || digits.len() != value.chars().filter(|c| !matches!(c, ' ' | '-')).count()
    {
        return false;
    }
    let mut sum = 0u32;
    let mut dbl = false;
    for d in digits.into_iter().rev() {
        if dbl {
            let mut x = d * 2;
            if x > 9 {
                x -= 9;
            }
            sum += x;
        } else {
            sum += d;
        }
        dbl = !dbl;
    }
    sum.is_multiple_of(10)
}

fn verify_cn_id_18(value: &str) -> bool {
    let bytes = value.trim().as_bytes();
    if bytes.len() != 18 || !bytes[..17].iter().all(|b| b.is_ascii_digit()) {
        return false;
    }
    const WEIGHTS: [u32; 17] = [7, 9, 10, 5, 8, 4, 2, 1, 6, 3, 7, 9, 10, 5, 8, 4, 2];
    const CHECK: [u8; 11] = *b"10X98765432";
    let sum: u32 = bytes[..17]
        .iter()
        .zip(WEIGHTS.iter())
        .map(|(b, w)| u32::from(b - b'0') * w)
        .sum();
    CHECK[(sum % 11) as usize] == bytes[17].to_ascii_uppercase()
}

fn verify_cn_uscc(value: &str) -> bool {
    const CHARSET: &[u8] = b"0123456789ABCDEFGHJKLMNPQRTUWXY";
    const WEIGHTS: [u32; 17] = [
        1, 3, 9, 27, 19, 26, 16, 17, 20, 29, 25, 13, 8, 24, 10, 30, 28,
    ];
    let bytes: Vec<u8> = value
        .trim()
        .bytes()
        .map(|b| b.to_ascii_uppercase())
        .collect();
    if bytes.len() != 18 {
        return false;
    }
    let mut sum = 0u32;
    for (i, &b) in bytes[..17].iter().enumerate() {
        let Some(pos) = CHARSET.iter().position(|&c| c == b) else {
            return false;
        };
        sum += (pos as u32) * WEIGHTS[i];
    }
    let rem = (31 - (sum % 31)) % 31;
    CHARSET[rem as usize] == bytes[17]
}

fn verify_iban_mod97(value: &str) -> bool {
    let clean: String = value
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if clean.len() < 15 || clean.len() > 34 {
        return false;
    }
    let rearranged = format!("{}{}", &clean[4..], &clean[..4]);
    let mut rem = 0u32;
    for ch in rearranged.chars() {
        if ch.is_ascii_digit() {
            rem = (rem * 10 + ch.to_digit(10).unwrap_or(0)) % 97;
        } else if ch.is_ascii_uppercase() {
            let val = (ch as u32) - ('A' as u32) + 10;
            rem = (rem * 100 + val) % 97;
        } else {
            return false;
        }
    }
    rem == 1
}

fn run_check_digit(kind: &str, value: &str) -> Option<bool> {
    match kind.trim().to_ascii_lowercase().as_str() {
        "luhn" => Some(verify_luhn(value)),
        "cn_id_18" | "cn_id" => Some(verify_cn_id_18(value)),
        "cn_uscc" | "uscc" => Some(verify_cn_uscc(value)),
        "iban" | "mod97" => Some(verify_iban_mod97(value)),
        _ => None,
    }
}

pub fn run_custom_detectors(
    detectors: &[CustomDetector],
    table: &str,
    column: &str,
    sample_values: &[String],
) -> Vec<CustomDetectorHit> {
    let mut hits = Vec::new();
    for detector in detectors {
        let mut matched_count = 0usize;
        let mut check_digit_any = false;
        let mut check_digit_ok = false;
        for sample in sample_values {
            let trimmed = sample.trim();
            if trimmed.is_empty() {
                continue;
            }
            if regex_is_match(&detector.regex, trimmed) {
                matched_count += 1;
                if let Some(kind) = detector.check_digit.as_deref() {
                    if let Some(passed) = run_check_digit(kind, trimmed) {
                        check_digit_any = true;
                        if passed {
                            check_digit_ok = true;
                        }
                    }
                }
            }
        }
        if matched_count > 0 {
            let check_digit_passed = if check_digit_any {
                Some(check_digit_ok)
            } else {
                None
            };
            if check_digit_passed == Some(false) {
                continue;
            }
            hits.push(CustomDetectorHit {
                detector_id: detector.id.clone(),
                detector_name: detector.name.clone(),
                table: table.to_string(),
                column: column.to_string(),
                security_level: detector.security_level.clone(),
                matched_count,
                sample_count: sample_values.len(),
                check_digit_passed,
                reason: format!(
                    "detector '{}' matched {matched_count}/{} samples",
                    detector.id,
                    sample_values.len()
                ),
            });
        }
    }
    hits.sort_by_key(|h| h.detector_id.to_ascii_lowercase());
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::active_gov::{ColumnMaskBinding, MaskAlgorithm};
    use dbcanon_types::enterprise_gov::{CrossDbSyncEdge, FederationSource};
    use dbcanon_types::governance::ColumnGovernance;
    use dbcanon_types::{ColumnMeta, ForeignKey, ForeignKeys, TableMeta};

    fn sample_catalog() -> Catalog {
        let mut cols = vec![
            ColumnMeta {
                name: "user_id".into(),
                data_type: "bigint".into(),
                nullable: false,
                comment: None,
                primary_key: true,
                unique: true,
                comment_source: None,
            },
            ColumnMeta {
                name: "mobile_phone".into(),
                data_type: "varchar(32)".into(),
                nullable: true,
                comment: None,
                primary_key: false,
                unique: false,
                comment_source: None,
            },
            ColumnMeta {
                name: "email".into(),
                data_type: "varchar(128)".into(),
                nullable: true,
                comment: None,
                primary_key: false,
                unique: false,
                comment_source: None,
            },
        ];
        for i in 0..10 {
            cols.push(ColumnMeta {
                name: format!("extra_{i}"),
                data_type: "varchar(64)".into(),
                nullable: true,
                comment: None,
                primary_key: false,
                unique: false,
                comment_source: None,
            });
        }
        Catalog {
            tables: vec![TableMeta {
                name: "ads_user_profile".into(),
                kind: "table".into(),
                comment: None,
                columns: cols,
            }],
            foreign_keys: ForeignKeys {
                constraints: vec![ForeignKey {
                    name: Some("fk_u".into()),
                    from_table: "orders".into(),
                    from_columns: vec!["user_id".into()],
                    to_table: "ads_user_profile".into(),
                    to_columns: vec!["user_id".into()],
                }],
                unavailable_reason: None,
            },
        }
    }

    #[test]
    fn builtin_packs_and_evaluation_work() {
        let packs = builtin_compliance_packs();
        assert_eq!(packs.len(), 6);
        let cat = sample_catalog();
        let mut gov = GovernanceDocument::default();
        let mut tg = TableGovernance {
            security_level: Some(SecurityLevel::L3),
            owner: Some("sec-team".into()),
            ..TableGovernance::default()
        };
        tg.columns.insert(
            "mobile_phone".into(),
            ColumnGovernance {
                security_level: Some(SecurityLevel::L3),
                pii_state: Some(PiiState::Confirmed),
                pii_category: Some(PiiCategory::Phone),
                reviewed_by: Some("alice".into()),
                ..ColumnGovernance::default()
            },
        );
        gov.tables.insert("ads_user_profile".into(), tg);
        gov.record_audit("init", 1, "baseline", Some("alice".into()), None);
        let masking = MaskingSpec {
            bindings: vec![ColumnMaskBinding {
                table: "ads_user_profile".into(),
                column: "mobile_phone".into(),
                rule: None,
                algorithm: MaskAlgorithm::PartialMask,
                enabled: true,
                note: None,
            }],
            ..MaskingSpec::default()
        };
        let pipl = packs.iter().find(|p| p.id == "pipl").expect("pipl");
        let report = evaluate_compliance_pack(pipl, &cat, &gov, Some(&masking), true, true);
        assert_eq!(report.controls.len(), 5);
        assert!(report.coverage_pct >= 70.0);

        let bundle =
            build_evidence_bundle(&[report], &cat, &gov, "auditor", "2026-12-25T00:00:00Z");
        assert!(bundle.sha256sums.contains_key("reports/pipl.json"));
        assert!(bundle.sha256sums.contains_key("manifest.txt"));
        assert_eq!(bundle.sha256sums["manifest.txt"].len(), 64);
    }

    #[test]
    fn dsar_cross_border_and_minimization() {
        let cat = sample_catalog();
        let mut gov = GovernanceDocument::default();
        let mut tg = TableGovernance {
            security_level: Some(SecurityLevel::L4),
            ..TableGovernance::default()
        };
        tg.columns.insert(
            "mobile_phone".into(),
            ColumnGovernance {
                security_level: Some(SecurityLevel::L3),
                ..ColumnGovernance::default()
            },
        );
        gov.tables.insert("ads_user_profile".into(), tg);

        let dsar = locate_data_subject_columns(&cat, &gov, None, "user_id");
        assert!(dsar.tables_impacted >= 1);
        assert!(dsar.columns.iter().any(|c| c.column == "mobile_phone"));

        let fed = FederationSpec {
            sources: vec![
                FederationSource {
                    id: "cn_db".into(),
                    residency: "cn-shanghai".into(),
                    ..FederationSource::default()
                },
                FederationSource {
                    id: "eu_db".into(),
                    residency: "eu-frankfurt".into(),
                    ..FederationSource::default()
                },
            ],
            edges: vec![CrossDbSyncEdge {
                from_source: "cn_db".into(),
                from_table: "ads_user_profile".into(),
                to_source: "eu_db".into(),
                to_table: "user_copy".into(),
                sync_mode: "cdc".into(),
                schedule: "realtime".into(),
            }],
            ..FederationSpec::default()
        };
        let cb = audit_cross_border_flows(&fed, &gov);
        assert_eq!(cb.len(), 1);
        assert_eq!(cb[0].severity, "critical");

        let min_findings = audit_data_minimization(&cat, &gov, &[]);
        assert!(!min_findings.is_empty());
    }

    #[test]
    fn custom_detectors_match_regex_and_check_digit() {
        let detectors = vec![
            CustomDetector {
                id: "emp_code".into(),
                name: "Employee Code".into(),
                regex: r"^EMP-\d{6}$".into(),
                security_level: "L2".into(),
                check_digit: None,
                description: "Internal employee badge".into(),
            },
            CustomDetector {
                id: "cn_id".into(),
                name: "PRC ID".into(),
                regex: r"^\d{17}[\dXx]$".into(),
                security_level: "L4".into(),
                check_digit: Some("cn_id_18".into()),
                description: "18-digit national ID".into(),
            },
        ];
        let hits = run_custom_detectors(
            &detectors,
            "staff",
            "badge",
            &["EMP-123456".into(), "invalid".into()],
        );
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].detector_id, "emp_code");
        assert_eq!(hits[0].matched_count, 1);

        let id_hits_bad =
            run_custom_detectors(&detectors, "users", "id_no", &["110105194912310020".into()]);
        assert!(id_hits_bad.is_empty());

        let id_hits_ok =
            run_custom_detectors(&detectors, "users", "id_no", &["11010519491231002X".into()]);
        assert_eq!(id_hits_ok.len(), 1);
        assert_eq!(id_hits_ok[0].check_digit_passed, Some(true));
    }
}
