use clap::Args;
use dbcanon_core::gate::{evaluate_gate, load_thresholds, metrics_for_project};
use dbcanon_core::governance::{audit_governance, load_governance};
use dbcanon_core::project::ProjectPaths;
use dbcanon_core::standards::{load_standards_bundle, validate_standards_cross_refs};
use serde::{Deserialize, Serialize};

use crate::standards_cmd::has_standards_files;
use crate::CliResult;

#[derive(Debug, Args)]
pub struct DoctorArgs {
    #[arg(
        value_name = "PROJECT_DIR",
        help = "Optional project directory to inspect for snapshot, governance.yaml, gate.json, and registry health."
    )]
    pub project: Option<String>,
    #[arg(long, help = "Print diagnostic report as JSON.")]
    pub json: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorCheck {
    pub id: String,
    pub status: String,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_step: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorReport {
    pub healthy: bool,
    pub drivers: Vec<String>,
    pub checks: Vec<DoctorCheck>,
}

pub fn build_doctor_report(project: Option<&str>) -> DoctorReport {
    let drivers: Vec<String> = dbcanon_drivers::available_kinds()
        .into_iter()
        .map(|k| k.as_str().to_string())
        .collect();
    let mut checks = vec![DoctorCheck {
        id: "drivers".to_string(),
        status: if drivers.is_empty() { "fail" } else { "ok" }.to_string(),
        summary: format!(
            "{} read-only drivers available: {}",
            drivers.len(),
            drivers.join(", ")
        ),
        next_step: None,
    }];

    if let Some(project_dir) = project.map(str::trim).filter(|s| !s.is_empty()) {
        let paths = ProjectPaths::new(project_dir);
        if paths.has_snapshot() {
            match paths.annotated_snapshot() {
                Ok(snapshot) => {
                    let col_count: usize = snapshot
                        .catalog
                        .tables
                        .iter()
                        .map(|t| t.columns.len())
                        .sum();
                    checks.push(DoctorCheck {
                        id: "snapshot".to_string(),
                        status: "ok".to_string(),
                        summary: format!(
                            "snapshot loaded: {} tables/views, {} columns",
                            snapshot.catalog.tables.len(),
                            col_count
                        ),
                        next_step: None,
                    });

                    match load_governance(&paths.governance_path()) {
                        Ok(doc) => {
                            let audit = audit_governance(&snapshot, &doc);
                            checks.push(DoctorCheck {
                                id: "governance_yaml".to_string(),
                                status: "ok".to_string(),
                                summary: format!(
                                    "governance.yaml valid ({} governed tables, {} confirmed PII)",
                                    audit.governed_tables, audit.confirmed_pii_columns
                                ),
                                next_step: None,
                            });
                            if audit.has_drift() {
                                checks.push(DoctorCheck {
                                    id: "governance_drift".to_string(),
                                    status: "warn".to_string(),
                                    summary: format!(
                                        "{} stale tables and {} stale columns in governance.yaml",
                                        audit.stale_tables.len(),
                                        audit.stale_columns.len()
                                    ),
                                    next_step: Some(format!(
                                        "dbcanon policy prune-stale {project_dir}"
                                    )),
                                });
                            } else {
                                checks.push(DoctorCheck {
                                    id: "governance_drift".to_string(),
                                    status: "ok".to_string(),
                                    summary: "governance.yaml matches current schema snapshot"
                                        .to_string(),
                                    next_step: None,
                                });
                            }
                            if !audit.unconfirmed_pii.is_empty()
                                || !audit.unowned_sensitive_tables.is_empty()
                            {
                                checks.push(DoctorCheck {
                                    id: "governance_backlog".to_string(),
                                    status: "warn".to_string(),
                                    summary: format!(
                                        "{} suspected PII columns awaiting review, {} unowned L3/L4 tables",
                                        audit.unconfirmed_pii.len(),
                                        audit.unowned_sensitive_tables.len()
                                    ),
                                    next_step: Some(format!("dbcanon policy audit {project_dir}")),
                                });
                            } else {
                                checks.push(DoctorCheck {
                                    id: "governance_backlog".to_string(),
                                    status: "ok".to_string(),
                                    summary: "no unconfirmed PII or unowned L3/L4 tables"
                                        .to_string(),
                                    next_step: None,
                                });
                            }
                        }
                        Err(err) => {
                            checks.push(DoctorCheck {
                                id: "governance_yaml".to_string(),
                                status: "fail".to_string(),
                                summary: format!("governance.yaml invalid: {err}"),
                                next_step: Some(format!(
                                    "Fix YAML syntax in {}",
                                    paths.governance_path().display()
                                )),
                            });
                        }
                    }

                    match load_thresholds(&paths, None) {
                        Ok(thresholds) => {
                            if let Ok(metrics) = metrics_for_project(&paths) {
                                let gate = evaluate_gate(&metrics, &thresholds);
                                checks.push(DoctorCheck {
                                    id: "gate".to_string(),
                                    status: if gate.passed { "ok" } else { "warn" }.to_string(),
                                    summary: format!(
                                        "gate {}: {:.1}% column coverage, {} conflicts",
                                        if gate.passed { "PASSED" } else { "FAILED" },
                                        metrics.comment_coverage_pct,
                                        metrics.conflicts
                                    ),
                                    next_step: if gate.passed {
                                        None
                                    } else {
                                        Some(format!("dbcanon gate {project_dir}"))
                                    },
                                });
                            }
                        }
                        Err(err) => {
                            checks.push(DoctorCheck {
                                id: "gate".to_string(),
                                status: "fail".to_string(),
                                summary: format!("gate.json invalid: {err}"),
                                next_step: Some("Fix JSON syntax in gate.json".to_string()),
                            });
                        }
                    }
                }
                Err(err) => {
                    checks.push(DoctorCheck {
                        id: "snapshot".to_string(),
                        status: "fail".to_string(),
                        summary: format!("snapshot unreadable: {err}"),
                        next_step: Some(format!(
                            "dbcanon scan --url <URL> --project-dir {project_dir}"
                        )),
                    });
                }
            }
        } else {
            checks.push(DoctorCheck {
                id: "snapshot".to_string(),
                status: "warn".to_string(),
                summary: format!("no snapshot found in {project_dir}"),
                next_step: Some(format!(
                    "dbcanon scan --url <URL> --project-dir {project_dir}"
                )),
            });
        }

        checks.push(DoctorCheck {
            id: "registry".to_string(),
            status: if paths.has_registry() { "ok" } else { "warn" }.to_string(),
            summary: if paths.has_registry() {
                "registry.yaml present and ready for MCP / contract export".to_string()
            } else {
                "registry.yaml not built yet".to_string()
            },
            next_step: if paths.has_registry() {
                None
            } else {
                Some(format!("dbcanon report {project_dir}"))
            },
        });

        if has_standards_files(&paths.root) {
            match load_standards_bundle(&paths.root) {
                Ok(bundle) => {
                    let issues = validate_standards_cross_refs(&bundle);
                    if issues.is_empty() {
                        checks.push(DoctorCheck {
                            id: "standards".to_string(),
                            status: "ok".to_string(),
                            summary: format!(
                                ".dbcanon standards valid ({} roots, {} terms, {} codesets, {} metrics, {} layers)",
                                bundle.glossary.roots.len(),
                                bundle.glossary.terms.len(),
                                bundle.codesets.codesets.len(),
                                bundle.metrics.metrics.len(),
                                bundle.layers.layers.len()
                            ),
                            next_step: None,
                        });
                    } else {
                        let preview = issues
                            .iter()
                            .take(3)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join("; ");
                        checks.push(DoctorCheck {
                            id: "standards".to_string(),
                            status: "warn".to_string(),
                            summary: format!(
                                "{} cross-file reference issue(s) in .dbcanon/*.yaml: {preview}",
                                issues.len()
                            ),
                            next_step: Some(format!("dbcanon standard lint --dir {project_dir}")),
                        });
                    }
                }
                Err(err) => {
                    checks.push(DoctorCheck {
                        id: "standards".to_string(),
                        status: "fail".to_string(),
                        summary: format!(".dbcanon standards invalid: {err}"),
                        next_step: Some(format!("Fix YAML syntax under {project_dir}/.dbcanon/")),
                    });
                }
            }
        } else {
            checks.push(DoctorCheck {
                id: "standards".to_string(),
                status: "ok".to_string(),
                summary: "no .dbcanon standards contracts configured (skipped)".to_string(),
                next_step: Some(format!(
                    "dbcanon standard init --pack warehouse --dir {project_dir}"
                )),
            });
        }
    }

    let healthy = checks.iter().all(|c| c.status != "fail");
    DoctorReport {
        healthy,
        drivers,
        checks,
    }
}

pub fn doctor_command(args: &DoctorArgs) -> CliResult {
    let report = build_doctor_report(args.project.as_deref());
    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        for check in &report.checks {
            let tag = match check.status.as_str() {
                "ok" => "OK",
                "warn" => "WARN",
                _ => "FAIL",
            };
            println!("[{tag}] {}: {}", check.id, check.summary);
            if let Some(step) = &check.next_step {
                println!("       next: {step}");
            }
        }
        println!(
            "doctor: {}",
            if report.healthy {
                "HEALTHY"
            } else {
                "ISSUES_FOUND"
            }
        );
    }
    if report.healthy {
        Ok(())
    } else {
        Err("doctor detected blocking project issues".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doctor_reports_drivers_without_project_dir() {
        let report = build_doctor_report(None);
        assert!(report.healthy);
        assert!(!report.drivers.is_empty());
        assert_eq!(report.checks[0].id, "drivers");
        assert_eq!(report.checks[0].status, "ok");
    }

    #[test]
    fn doctor_skips_missing_standards_and_validates_present_bundle() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dbcanon-doctor-std-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        let skipped = build_doctor_report(Some(&dir.to_string_lossy()));
        assert!(skipped.healthy);
        assert!(skipped
            .checks
            .iter()
            .any(|c| c.id == "standards" && c.status == "ok"));

        dbcanon_core::standards::init_standards_pack(&dir, "warehouse").unwrap();
        let valid = build_doctor_report(Some(&dir.to_string_lossy()));
        assert!(valid.healthy);
        assert!(valid
            .checks
            .iter()
            .any(|c| c.id == "standards" && c.status == "ok"));

        let mut bundle = dbcanon_core::standards::load_standards_bundle(&dir).unwrap();
        for cs in &mut bundle.codesets.codesets {
            cs.domain = Some("missing_domain".to_string());
        }
        dbcanon_core::standards::save_codesets(&dir, &bundle.codesets).unwrap();
        let warned = build_doctor_report(Some(&dir.to_string_lossy()));
        assert!(warned.healthy);
        assert!(warned
            .checks
            .iter()
            .any(|c| c.id == "standards" && c.status == "warn"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
