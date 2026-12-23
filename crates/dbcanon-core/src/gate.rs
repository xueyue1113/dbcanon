use std::path::Path;
use std::time::SystemTime;

use dbcanon_types::governance::{
    effective_table_security_level, lookup_table_governance, resolve_column_governance,
    GovernanceDocument, PiiState, SecurityLevel,
};
use dbcanon_types::{AssetStatus, DbCanonError, ScanSnapshot};
use serde::{Deserialize, Serialize};

use crate::project::ProjectPaths;

pub const GATE_FILE: &str = "gate.json";
const ISSUE_RESOLUTION: &str = "issue_resolution";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GateThresholds {
    pub min_column_coverage_pct: f64,
    pub max_missing_columns: Option<usize>,
    pub max_missing_tables: Option<usize>,
    pub max_conflicts: Option<usize>,
    pub max_issues: Option<usize>,
    pub max_semantic_mismatches: Option<usize>,
    pub max_stale_days: Option<u64>,
    pub max_unconfirmed_pii: Option<usize>,
    pub max_unowned_sensitive_tables: Option<usize>,
}

impl Default for GateThresholds {
    fn default() -> Self {
        Self {
            min_column_coverage_pct: 60.0,
            max_missing_columns: None,
            max_missing_tables: None,
            max_conflicts: Some(0),
            max_issues: None,
            max_semantic_mismatches: Some(0),
            max_stale_days: Some(7),
            max_unconfirmed_pii: None,
            max_unowned_sensitive_tables: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GateMetrics {
    pub total_tables: usize,
    pub total_views: usize,
    pub total_columns: usize,
    pub documented_columns: usize,
    pub comment_coverage_pct: f64,
    pub missing_columns: usize,
    pub missing_tables: usize,
    pub missing_views: usize,
    pub conflicts: usize,
    pub open_issues: usize,
    pub open_semantic_mismatches: usize,
    pub stale_days: Option<u64>,
    pub scanned_at: Option<String>,
    #[serde(default)]
    pub unconfirmed_pii_columns: usize,
    #[serde(default)]
    pub confirmed_pii_columns: usize,
    #[serde(default)]
    pub sensitive_tables: usize,
    #[serde(default)]
    pub unowned_sensitive_tables: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GateCheck {
    pub id: String,
    pub passed: bool,
    pub actual: String,
    pub required: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GateReport {
    pub passed: bool,
    pub metrics: GateMetrics,
    pub checks: Vec<GateCheck>,
    pub thresholds: GateThresholds,
}

pub fn load_thresholds(
    paths: &ProjectPaths,
    config: Option<&Path>,
) -> Result<GateThresholds, DbCanonError> {
    let path = match config {
        Some(path) => path.to_path_buf(),
        None => paths.root.join(GATE_FILE),
    };
    if !path.is_file() {
        return Ok(GateThresholds::default());
    }
    let text =
        std::fs::read_to_string(&path).map_err(|error| DbCanonError::Io(error.to_string()))?;
    serde_json::from_str(&text).map_err(|error| {
        DbCanonError::InvalidInput(format!("gate config {}: {error}", path.display()))
    })
}

pub fn metrics_for_project(paths: &ProjectPaths) -> Result<GateMetrics, DbCanonError> {
    let snapshot = paths.annotated_snapshot()?;
    let registry = paths.load_registry().ok();
    let governance = paths.load_governance().ok();
    let scanned_at = scan_time(paths);
    Ok(metrics_of_with_governance(
        &snapshot,
        registry.as_ref(),
        governance.as_ref(),
        scanned_at,
        SystemTime::now(),
    ))
}

fn scan_time(paths: &ProjectPaths) -> Option<SystemTime> {
    if let Some(stamp) = paths.load_meta().ok().and_then(|meta| {
        meta.scanned_at
            .as_deref()
            .and_then(dbcanon_types::time::parse_iso8601_utc)
    }) {
        return Some(stamp);
    }
    paths
        .snapshot_path()
        .metadata()
        .and_then(|meta| meta.modified())
        .ok()
}

pub fn metrics_of(
    snapshot: &ScanSnapshot,
    registry: Option<&dbcanon_export::registry::RegistryDocument>,
    scanned_at: Option<SystemTime>,
    now: SystemTime,
) -> GateMetrics {
    metrics_of_with_governance(snapshot, registry, None, scanned_at, now)
}

pub fn round_pct_1dec(numerator: usize, denominator: usize, empty_default: f64) -> f64 {
    if denominator == 0 {
        empty_default
    } else {
        ((numerator as f64) * 1000.0 / (denominator as f64)).round() / 10.0
    }
}

pub fn metrics_of_with_governance(
    snapshot: &ScanSnapshot,
    registry: Option<&dbcanon_export::registry::RegistryDocument>,
    governance: Option<&GovernanceDocument>,
    scanned_at: Option<SystemTime>,
    now: SystemTime,
) -> GateMetrics {
    let mut total_tables = 0usize;
    let mut total_views = 0usize;
    let mut total_columns = 0usize;
    let mut documented_columns = 0usize;
    let mut missing_tables = 0usize;
    let mut missing_views = 0usize;
    for table in &snapshot.catalog.tables {
        let is_view = table.kind.eq_ignore_ascii_case("view");
        if is_view {
            total_views += 1;
        } else {
            total_tables += 1;
        }
        let has_table_comment = table
            .comment
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty());
        if !has_table_comment {
            if is_view {
                missing_views += 1;
            } else {
                missing_tables += 1;
            }
        }
        for column in &table.columns {
            total_columns += 1;
            if column
                .comment
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
            {
                documented_columns += 1;
            }
        }
    }
    let missing_columns = total_columns - documented_columns;
    let comment_coverage_pct = round_pct_1dec(documented_columns, total_columns, 100.0);
    let conflicts = registry
        .map(|registry| {
            registry
                .issues
                .iter()
                .filter(|issue| issue.status == AssetStatus::Conflict)
                .count()
        })
        .unwrap_or(0);
    let open_issues = registry
        .map(|registry| {
            registry
                .issues
                .iter()
                .filter(|issue| {
                    !issue
                        .evidence
                        .iter()
                        .any(|entry| entry.kind == ISSUE_RESOLUTION)
                })
                .count()
        })
        .unwrap_or(0);
    let open_semantic_mismatches = registry
        .map(|registry| {
            registry
                .issues
                .iter()
                .filter(|issue| {
                    issue.kind == dbcanon_types::semantic::ISSUE_KIND_SEMANTIC_MISMATCH
                        && !issue
                            .evidence
                            .iter()
                            .any(|entry| entry.kind == ISSUE_RESOLUTION)
                })
                .count()
        })
        .unwrap_or(0);
    let stale_days = scanned_at.map(|stamp| {
        now.duration_since(stamp)
            .map(|age| age.as_secs() / 86_400)
            .unwrap_or(0)
    });
    let mut unconfirmed_pii_columns = 0usize;
    let mut confirmed_pii_columns = 0usize;
    let mut sensitive_tables = 0usize;
    let mut unowned_sensitive_tables = 0usize;
    for table in &snapshot.catalog.tables {
        let col_names: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
        let level = effective_table_security_level(&table.name, &col_names, governance);
        if matches!(level, Some(SecurityLevel::L3 | SecurityLevel::L4)) {
            sensitive_tables += 1;
            let has_owner = governance
                .and_then(|doc| lookup_table_governance(doc, &table.name))
                .and_then(|t| t.owner.as_deref())
                .is_some_and(|owner| !owner.trim().is_empty());
            if !has_owner {
                unowned_sensitive_tables += 1;
            }
        }
        for column in &table.columns {
            let effective = resolve_column_governance(&table.name, &column.name, governance);
            match effective.pii_state {
                Some(PiiState::Suspected) => unconfirmed_pii_columns += 1,
                Some(PiiState::Confirmed) => confirmed_pii_columns += 1,
                Some(PiiState::Dismissed) | None => {}
            }
        }
    }
    GateMetrics {
        total_tables,
        total_views,
        total_columns,
        documented_columns,
        comment_coverage_pct,
        missing_columns,
        missing_tables,
        missing_views,
        conflicts,
        open_issues,
        open_semantic_mismatches,
        stale_days,
        scanned_at: scanned_at.map(dbcanon_types::time::iso8601_utc),
        unconfirmed_pii_columns,
        confirmed_pii_columns,
        sensitive_tables,
        unowned_sensitive_tables,
    }
}

pub fn evaluate_gate(metrics: &GateMetrics, thresholds: &GateThresholds) -> GateReport {
    let mut checks = Vec::new();
    checks.push(GateCheck {
        id: "column_comment_coverage".to_string(),
        passed: metrics.comment_coverage_pct >= thresholds.min_column_coverage_pct,
        actual: format!("{:.1}%", metrics.comment_coverage_pct),
        required: format!(">= {:.1}%", thresholds.min_column_coverage_pct),
    });
    if let Some(max) = thresholds.max_missing_columns {
        checks.push(GateCheck {
            id: "missing_columns".to_string(),
            passed: metrics.missing_columns <= max,
            actual: metrics.missing_columns.to_string(),
            required: format!("<= {max}"),
        });
    }
    if let Some(max) = thresholds.max_missing_tables {
        checks.push(GateCheck {
            id: "missing_tables".to_string(),
            passed: metrics.missing_tables + metrics.missing_views <= max,
            actual: (metrics.missing_tables + metrics.missing_views).to_string(),
            required: format!("<= {max}"),
        });
    }
    if let Some(max) = thresholds.max_conflicts {
        checks.push(GateCheck {
            id: "conflicts".to_string(),
            passed: metrics.conflicts <= max,
            actual: metrics.conflicts.to_string(),
            required: format!("<= {max}"),
        });
    }
    if let Some(max) = thresholds.max_issues {
        checks.push(GateCheck {
            id: "open_issues".to_string(),
            passed: metrics.open_issues <= max,
            actual: metrics.open_issues.to_string(),
            required: format!("<= {max}"),
        });
    }
    if let Some(max) = thresholds.max_semantic_mismatches {
        checks.push(GateCheck {
            id: "semantic_mismatch".to_string(),
            passed: metrics.open_semantic_mismatches <= max,
            actual: metrics.open_semantic_mismatches.to_string(),
            required: format!("<= {max}"),
        });
    }
    if let Some(max) = thresholds.max_stale_days {
        let actual = metrics.stale_days;
        checks.push(GateCheck {
            id: "snapshot_freshness".to_string(),
            passed: actual.is_some_and(|days| days <= max),
            actual: actual.map_or_else(|| "unknown".to_string(), |days| format!("{days}d")),
            required: format!("<= {max}d"),
        });
    }
    if let Some(max) = thresholds.max_unconfirmed_pii {
        checks.push(GateCheck {
            id: "unconfirmed_pii".to_string(),
            passed: metrics.unconfirmed_pii_columns <= max,
            actual: metrics.unconfirmed_pii_columns.to_string(),
            required: format!("<= {max}"),
        });
    }
    if let Some(max) = thresholds.max_unowned_sensitive_tables {
        checks.push(GateCheck {
            id: "unowned_sensitive_tables".to_string(),
            passed: metrics.unowned_sensitive_tables <= max,
            actual: metrics.unowned_sensitive_tables.to_string(),
            required: format!("<= {max}"),
        });
    }
    GateReport {
        passed: checks.iter().all(|check| check.passed),
        metrics: metrics.clone(),
        checks,
        thresholds: thresholds.clone(),
    }
}

fn gate_rule_artifact_uri(check_id: &str) -> &'static str {
    match check_id {
        "unconfirmed_pii" | "unowned_sensitive_tables" => crate::governance::GOVERNANCE_FILE,
        _ => GATE_FILE,
    }
}

pub fn render_gate_sarif(report: &GateReport) -> serde_json::Value {
    let rules: Vec<serde_json::Value> = report
        .checks
        .iter()
        .map(|check| {
            serde_json::json!({
                "id": format!("dbcanon/gate/{}", check.id),
                "name": check.id,
                "shortDescription": {
                    "text": format!("dbcanon governance gate rule: {}", check.id)
                },
                "defaultConfiguration": {
                    "level": "error"
                }
            })
        })
        .collect();

    let results: Vec<serde_json::Value> = report
        .checks
        .iter()
        .filter(|check| !check.passed)
        .map(|check| {
            serde_json::json!({
                "ruleId": format!("dbcanon/gate/{}", check.id),
                "level": "error",
                "message": {
                    "text": format!(
                        "Governance gate '{}' failed: actual {} (required {})",
                        check.id, check.actual, check.required
                    )
                },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": {
                            "uri": gate_rule_artifact_uri(&check.id)
                        },
                        "region": {
                            "startLine": 1
                        }
                    }
                }]
            })
        })
        .collect();

    serde_json::json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "dbcanon",
                    "version": env!("CARGO_PKG_VERSION"),
                    "informationUri": "https://github.com/xueyue1113/dbcanon",
                    "rules": rules
                }
            },
            "results": results
        }]
    })
}

pub fn render_gate_markdown(project: &str, report: &GateReport) -> String {
    let status = if report.passed { "PASSED" } else { "FAILED" };
    let m = &report.metrics;
    let mut out = String::new();
    out.push_str(&format!(
        "### dbcanon Governance Gate: **{status}**

"
    ));
    out.push_str(&format!(
        "- **Project**: `{project}` | **Tables**: {} | **Views**: {} | **Columns**: {}
",
        m.total_tables, m.total_views, m.total_columns
    ));
    out.push_str(&format!(
        "- **Coverage**: {:.1}% | **Confirmed PII**: {} | **Unconfirmed PII**: {} | **Unowned L3/L4**: {}

",
        m.comment_coverage_pct,
        m.confirmed_pii_columns,
        m.unconfirmed_pii_columns,
        m.unowned_sensitive_tables
    ));
    out.push_str(
        "| Check | Actual | Required | Status |
",
    );
    out.push_str(
        "| --- | --- | --- | --- |
",
    );
    for check in &report.checks {
        let badge = if check.passed { "PASS" } else { "FAIL" };
        out.push_str(&format!(
            "| `{}` | {} | {} | {} |
",
            check.id, check.actual, check.required, badge
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{Catalog, ColumnMeta, TableMeta};

    fn table(
        name: &str,
        kind: &str,
        comment: Option<&str>,
        columns: &[(&str, Option<&str>)],
    ) -> TableMeta {
        TableMeta {
            name: name.to_string(),
            kind: kind.to_string(),
            comment: comment.map(str::to_string),
            columns: columns
                .iter()
                .map(|(name, comment)| ColumnMeta {
                    name: name.to_string(),
                    data_type: "text".to_string(),
                    nullable: true,
                    comment: comment.map(str::to_string),
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                })
                .collect(),
        }
    }

    fn snapshot() -> ScanSnapshot {
        ScanSnapshot {
            catalog: Catalog {
                tables: vec![
                    table(
                        "orders",
                        "table",
                        Some("订单"),
                        &[("id", Some("主键")), ("note", None)],
                    ),
                    table("refunds", "table", None, &[("id", Some("主键"))]),
                    table("v_sales", "view", None, &[("amount", None)]),
                ],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        }
    }

    #[test]
    fn metrics_count_comments_by_object_kind() {
        let now = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_000);
        let metrics = metrics_of(&snapshot(), None, None, now);
        assert_eq!(metrics.total_tables, 2);
        assert_eq!(metrics.total_views, 1);
        assert_eq!(metrics.total_columns, 4);
        assert_eq!(metrics.documented_columns, 2);
        assert_eq!(metrics.missing_columns, 2);
        assert_eq!(metrics.missing_tables, 1);
        assert_eq!(metrics.missing_views, 1);
        assert_eq!(metrics.comment_coverage_pct, 50.0);
        assert_eq!(metrics.stale_days, None);
    }

    #[test]
    fn stale_days_measures_the_age_of_the_scan() {
        let now = std::time::UNIX_EPOCH + std::time::Duration::from_secs(10 * 86_400 + 3600);
        let scanned = std::time::UNIX_EPOCH + std::time::Duration::from_secs(86_400);
        let metrics = metrics_of(&snapshot(), None, Some(scanned), now);
        assert_eq!(metrics.stale_days, Some(9));
        assert_eq!(metrics.scanned_at.as_deref(), Some("1970-01-02T00:00:00Z"));
    }

    #[test]
    fn gate_fails_when_coverage_is_below_the_threshold() {
        let now = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_000);
        let metrics = metrics_of(&snapshot(), None, Some(now), now);
        let report = evaluate_gate(
            &metrics,
            &GateThresholds {
                min_column_coverage_pct: 80.0,
                max_conflicts: None,
                max_stale_days: None,
                ..GateThresholds::default()
            },
        );
        assert!(!report.passed);
        let coverage = report
            .checks
            .iter()
            .find(|check| check.id == "column_comment_coverage")
            .unwrap();
        assert!(!coverage.passed);
        assert_eq!(coverage.actual, "50.0%");
        assert_eq!(coverage.required, ">= 80.0%");
    }

    #[test]
    fn gate_passes_when_every_enabled_rule_is_met() {
        let now = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_000);
        let metrics = metrics_of(&snapshot(), None, Some(now), now);
        let report = evaluate_gate(
            &metrics,
            &GateThresholds {
                min_column_coverage_pct: 40.0,
                max_missing_columns: Some(2),
                max_missing_tables: Some(2),
                max_conflicts: Some(0),
                max_issues: Some(3),
                max_semantic_mismatches: Some(0),
                max_stale_days: Some(1),
                ..GateThresholds::default()
            },
        );
        assert!(report.passed, "{:?}", report.checks);
        assert_eq!(report.checks.len(), 7);
    }

    #[test]
    fn freshness_fails_when_the_scan_time_is_unknown() {
        let metrics = metrics_of(
            &snapshot(),
            None,
            None,
            std::time::UNIX_EPOCH + std::time::Duration::from_secs(10),
        );
        let report = evaluate_gate(
            &metrics,
            &GateThresholds {
                min_column_coverage_pct: 0.0,
                max_conflicts: None,
                max_stale_days: Some(7),
                ..GateThresholds::default()
            },
        );
        assert!(!report.passed);
        let freshness = report
            .checks
            .iter()
            .find(|check| check.id == "snapshot_freshness")
            .unwrap();
        assert!(!freshness.passed);
        assert_eq!(freshness.actual, "unknown");
    }

    #[test]
    fn partial_gate_config_keeps_defaults_and_allows_disabling_rules() {
        let dir = std::env::temp_dir().join(format!("dbcanon-gate-config-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let paths = ProjectPaths::new(&dir);
        std::fs::write(dir.join(GATE_FILE), r#"{"min_column_coverage_pct": 85.5}"#).unwrap();
        let thresholds = load_thresholds(&paths, None).unwrap();
        assert_eq!(thresholds.min_column_coverage_pct, 85.5);
        assert_eq!(thresholds.max_conflicts, Some(0));
        assert_eq!(thresholds.max_stale_days, Some(7));
        std::fs::write(
            dir.join(GATE_FILE),
            r#"{"max_conflicts": null, "max_stale_days": null, "max_issues": 4}"#,
        )
        .unwrap();
        let thresholds = load_thresholds(&paths, None).unwrap();
        assert_eq!(thresholds.min_column_coverage_pct, 60.0);
        assert_eq!(thresholds.max_conflicts, None);
        assert_eq!(thresholds.max_stale_days, None);
        assert_eq!(thresholds.max_issues, Some(4));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn semantic_issue(resolved: bool) -> dbcanon_types::Issue {
        let mut evidence = vec![
            dbcanon_types::Evidence {
                kind: dbcanon_types::semantic::EVIDENCE_KIND_SEMANTIC_MISMATCH.to_string(),
                summary: "orders.status 注释「0:待支付」；未声明值 9".to_string(),
                source: Some("orders.status".to_string()),
                score: None,
                data_verified: false,
            },
            dbcanon_types::Evidence {
                kind: dbcanon_types::semantic::EVIDENCE_KIND_SEMANTIC_SIGNATURE.to_string(),
                summary: "sig-a".to_string(),
                source: None,
                score: None,
                data_verified: false,
            },
        ];
        if resolved {
            evidence.push(dbcanon_types::Evidence {
                kind: dbcanon_types::semantic::EVIDENCE_KIND_ISSUE_RESOLUTION.to_string(),
                summary: dbcanon_types::semantic::LABEL_CONFIRMED.to_string(),
                source: Some("manual".to_string()),
                score: None,
                data_verified: false,
            });
        }
        dbcanon_types::Issue {
            id: "issue_semantic_mismatch_orders_status".to_string(),
            kind: dbcanon_types::semantic::ISSUE_KIND_SEMANTIC_MISMATCH.to_string(),
            severity: "medium".to_string(),
            evidence,
            status: if resolved {
                AssetStatus::Confirmed
            } else {
                AssetStatus::Pending
            },
            source: Some("semantic_check".to_string()),
        }
    }

    #[test]
    fn semantic_mismatch_rule_flags_only_unhandled_findings() {
        let now = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_000);
        let mut registry = dbcanon_export::registry::RegistryDocument::new();
        registry.issues.push(semantic_issue(false));
        let metrics = metrics_of(&snapshot(), Some(&registry), Some(now), now);
        assert_eq!(metrics.open_semantic_mismatches, 1);
        let thresholds = GateThresholds {
            min_column_coverage_pct: 0.0,
            max_missing_columns: None,
            max_missing_tables: None,
            max_conflicts: None,
            max_issues: None,
            max_semantic_mismatches: Some(0),
            max_stale_days: None,
            ..GateThresholds::default()
        };
        let report = evaluate_gate(&metrics, &thresholds);
        let check = report
            .checks
            .iter()
            .find(|check| check.id == "semantic_mismatch")
            .unwrap();
        assert!(!check.passed);
        assert_eq!(check.actual, "1");
        assert_eq!(check.required, "<= 0");
        registry.issues[0] = semantic_issue(true);
        let metrics = metrics_of(&snapshot(), Some(&registry), Some(now), now);
        assert_eq!(metrics.open_semantic_mismatches, 0);
        assert!(evaluate_gate(&metrics, &thresholds).passed);
    }

    #[test]
    fn governance_gate_flags_unconfirmed_pii_and_unowned_sensitive_tables() {
        let now = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_000);
        let snap = ScanSnapshot {
            catalog: Catalog {
                tables: vec![table(
                    "users",
                    "table",
                    Some("Users"),
                    &[("id", Some("PK")), ("mobile_phone", Some("Phone"))],
                )],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let metrics = metrics_of_with_governance(&snap, None, None, Some(now), now);
        assert_eq!(metrics.unconfirmed_pii_columns, 1);
        assert_eq!(metrics.sensitive_tables, 1);
        assert_eq!(metrics.unowned_sensitive_tables, 1);
        let report = evaluate_gate(
            &metrics,
            &GateThresholds {
                min_column_coverage_pct: 0.0,
                max_conflicts: None,
                max_semantic_mismatches: None,
                max_stale_days: None,
                max_unconfirmed_pii: Some(0),
                max_unowned_sensitive_tables: Some(0),
                ..GateThresholds::default()
            },
        );
        assert!(!report.passed);
        assert!(report
            .checks
            .iter()
            .any(|c| c.id == "unconfirmed_pii" && !c.passed));
        assert!(report
            .checks
            .iter()
            .any(|c| c.id == "unowned_sensitive_tables" && !c.passed));
    }

    #[test]
    fn sarif_and_markdown_render_failed_governance_checks() {
        let now = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_000);
        let snap = ScanSnapshot {
            catalog: Catalog {
                tables: vec![table(
                    "users",
                    "table",
                    Some("Users"),
                    &[("id", Some("PK")), ("mobile_phone", Some("Phone"))],
                )],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let metrics = metrics_of_with_governance(&snap, None, None, Some(now), now);
        let report = evaluate_gate(
            &metrics,
            &GateThresholds {
                min_column_coverage_pct: 0.0,
                max_conflicts: None,
                max_semantic_mismatches: None,
                max_stale_days: None,
                max_unconfirmed_pii: Some(0),
                max_unowned_sensitive_tables: Some(0),
                ..GateThresholds::default()
            },
        );
        let sarif = render_gate_sarif(&report);
        assert_eq!(sarif["version"], "2.1.0");
        assert_eq!(sarif["runs"][0]["results"].as_array().unwrap().len(), 2);
        assert_eq!(
            sarif["runs"][0]["results"][0]["locations"][0]["physicalLocation"]["artifactLocation"]
                ["uri"],
            "governance.yaml"
        );
        let md = render_gate_markdown("./gov", &report);
        assert!(md.contains("FAILED"));
        assert!(md.contains("`unconfirmed_pii`"));
    }

    #[test]
    fn round_pct_1dec_matches_one_decimal_contract() {
        assert_eq!(round_pct_1dec(0, 0, 0.0), 0.0);
        assert_eq!(round_pct_1dec(0, 0, 100.0), 100.0);
        assert_eq!(round_pct_1dec(14488, 15725, 0.0), 92.1);
        assert_eq!(round_pct_1dec(13775, 15725, 0.0), 87.6);
        assert_eq!(round_pct_1dec(1237, 15725, 0.0), 7.9);
    }
}
