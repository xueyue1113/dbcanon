use std::path::Path;

use clap::Args;
use dbcanon_core::gate::{
    evaluate_gate, load_thresholds, metrics_for_project, render_gate_markdown, render_gate_sarif,
    GateReport,
};
use dbcanon_core::project::ProjectPaths;

use crate::CliResult;

#[derive(Debug, Args)]
pub struct GateArgs {
    #[arg(
        value_name = "PROJECT_DIR",
        help = "Project directory written by scan --project-dir."
    )]
    pub project: String,
    #[arg(
        long,
        value_name = "FILE",
        help = "Gate config file; defaults to <project>/gate.json."
    )]
    pub config: Option<String>,
    #[arg(
        long,
        value_name = "PCT",
        help = "Minimum documented-column percentage (0-100)."
    )]
    pub min_column_coverage: Option<f64>,
    #[arg(long, value_name = "N", help = "Maximum columns without a comment.")]
    pub max_missing_columns: Option<usize>,
    #[arg(
        long,
        value_name = "N",
        help = "Maximum tables and views without a comment."
    )]
    pub max_missing_tables: Option<usize>,
    #[arg(long, value_name = "N", help = "Maximum unresolved conflict issues.")]
    pub max_conflicts: Option<usize>,
    #[arg(
        long,
        value_name = "N",
        help = "Maximum open issues without a resolution."
    )]
    pub max_issues: Option<usize>,
    #[arg(
        long,
        value_name = "N",
        help = "Maximum unhandled semantic value mismatches from semantic check."
    )]
    pub max_semantic_mismatches: Option<usize>,
    #[arg(
        long,
        value_name = "N",
        help = "Maximum age of the scan snapshot in days."
    )]
    pub max_stale_days: Option<u64>,
    #[arg(
        long,
        value_name = "N",
        help = "Maximum suspected PII columns awaiting confirmation."
    )]
    pub max_unconfirmed_pii: Option<usize>,
    #[arg(
        long,
        value_name = "N",
        help = "Maximum L3/L4 sensitive tables without a Data Owner."
    )]
    pub max_unowned_sensitive: Option<usize>,
    #[arg(
        long,
        help = "Emit GitHub Actions ::error:: annotations for failed checks."
    )]
    pub github_annotations: bool,
    #[arg(
        long,
        value_name = "FILE",
        help = "Write SARIF 2.1.0 report to FILE for GitHub Code Scanning / Security tab."
    )]
    pub sarif: Option<String>,
    #[arg(
        long,
        help = "Print a Markdown governance scorecard suitable for PR comments."
    )]
    pub markdown: bool,
    #[arg(long, help = "Print the gate report as JSON.")]
    pub json: bool,
}

pub fn evaluate(args: &GateArgs) -> Result<GateReport, String> {
    let paths = ProjectPaths::new(args.project.trim());
    if !paths.has_snapshot() {
        return Err(format!(
            "no scan snapshot in project {}; run scan --project-dir first",
            paths.root.display()
        ));
    }
    let config = args.config.as_deref().map(Path::new);
    let mut thresholds = load_thresholds(&paths, config).map_err(|error| error.to_string())?;
    if let Some(value) = args.min_column_coverage {
        thresholds.min_column_coverage_pct = value;
    }
    if let Some(value) = args.max_missing_columns {
        thresholds.max_missing_columns = Some(value);
    }
    if let Some(value) = args.max_missing_tables {
        thresholds.max_missing_tables = Some(value);
    }
    if let Some(value) = args.max_conflicts {
        thresholds.max_conflicts = Some(value);
    }
    if let Some(value) = args.max_issues {
        thresholds.max_issues = Some(value);
    }
    if let Some(value) = args.max_semantic_mismatches {
        thresholds.max_semantic_mismatches = Some(value);
    }
    if let Some(value) = args.max_stale_days {
        thresholds.max_stale_days = Some(value);
    }
    if let Some(value) = args.max_unconfirmed_pii {
        thresholds.max_unconfirmed_pii = Some(value);
    }
    if let Some(value) = args.max_unowned_sensitive {
        thresholds.max_unowned_sensitive_tables = Some(value);
    }
    let metrics = metrics_for_project(&paths).map_err(|error| error.to_string())?;
    Ok(evaluate_gate(&metrics, &thresholds))
}

pub fn gate_command(args: &GateArgs) -> CliResult {
    let report = evaluate(args)?;
    if let Some(sarif_path) = args.sarif.as_deref() {
        let path = Path::new(sarif_path);
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let sarif_json = serde_json::to_string_pretty(&render_gate_sarif(&report))?;
        std::fs::write(path, sarif_json)?;
    }
    if args.json {
        let text = serde_json::to_string_pretty(&report)
            .map_err(|error| format!("gate report serialize failed: {error}"))?;
        println!("{text}");
    } else if args.markdown {
        println!("{}", render_gate_markdown(&args.project, &report));
    } else {
        println!("project: {}", args.project);
        for check in &report.checks {
            println!(
                "{}: {} (required {}) {}",
                check.id,
                check.actual,
                check.required,
                if check.passed { "PASS" } else { "FAIL" }
            );
        }
        let metrics = &report.metrics;
        println!(
            "metrics: tables={} views={} columns={} documented={} coverage={:.1}% missing_columns={} missing_tables={} missing_views={} conflicts={} open_issues={} semantic_mismatches={} stale_days={}",
            metrics.total_tables,
            metrics.total_views,
            metrics.total_columns,
            metrics.documented_columns,
            metrics.comment_coverage_pct,
            metrics.missing_columns,
            metrics.missing_tables,
            metrics.missing_views,
            metrics.conflicts,
            metrics.open_issues,
            metrics.open_semantic_mismatches,
            metrics
                .stale_days
                .map_or_else(|| "unknown".to_string(), |days| days.to_string())
        );
        if args.github_annotations {
            for check in report.checks.iter().filter(|check| !check.passed) {
                println!(
                    "::error title=dbcanon gate ({})::{} actual {} (required {})",
                    check.id, check.id, check.actual, check.required
                );
            }
        }
        println!("gate: {}", if report.passed { "PASSED" } else { "FAILED" });
    }
    if report.passed {
        return Ok(());
    }
    let failed: Vec<String> = report
        .checks
        .iter()
        .filter(|check| !check.passed)
        .map(|check| {
            format!(
                "{} {} (required {})",
                check.id, check.actual, check.required
            )
        })
        .collect();
    Err(format!("gate failed: {}", failed.join("; ")).into())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn project(tag: &str, comments: bool) -> std::path::PathBuf {
        use dbcanon_types::{Catalog, ColumnMeta, DriverKind, ScanSnapshot, TableMeta};
        let dir = std::env::temp_dir().join(format!("dbcanon-gate-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let paths = ProjectPaths::new(&dir);
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                tables: vec![TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: comments.then(|| "订单".to_string()),
                    columns: vec![
                        ColumnMeta {
                            name: "id".to_string(),
                            data_type: "bigint".to_string(),
                            nullable: false,
                            comment: Some("主键".to_string()),
                            primary_key: true,
                            unique: false,
                            comment_source: Some("source".to_string()),
                        },
                        ColumnMeta {
                            name: "note".to_string(),
                            data_type: "text".to_string(),
                            nullable: true,
                            comment: None,
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                    ],
                }],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        paths
            .save_scan_inputs(
                &dbcanon_core::project::ProjectMeta::new(DriverKind::Sqlite),
                &snapshot,
                &dbcanon_core::project::StoredSqlDocuments::default(),
            )
            .unwrap();
        dir
    }

    fn args(project: &Path) -> GateArgs {
        GateArgs {
            project: project.to_string_lossy().into_owned(),
            config: None,
            min_column_coverage: Some(50.0),
            max_missing_columns: None,
            max_missing_tables: None,
            max_conflicts: None,
            max_issues: None,
            max_semantic_mismatches: None,
            max_stale_days: None,
            max_unconfirmed_pii: None,
            max_unowned_sensitive: None,
            github_annotations: false,
            sarif: None,
            markdown: false,
            json: false,
        }
    }

    #[test]
    fn gate_passes_when_coverage_meets_the_threshold() {
        let dir = project("pass", true);
        let report = evaluate(&args(&dir)).unwrap();
        assert!(report.passed, "{:?}", report.checks);
        assert_eq!(report.metrics.comment_coverage_pct, 50.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gate_fails_and_names_the_failed_rule() {
        let dir = project("fail", false);
        let mut options = args(&dir);
        options.min_column_coverage = Some(80.0);
        let report = evaluate(&options).unwrap();
        assert!(!report.passed);
        let error = gate_command(&options).unwrap_err().to_string();
        assert!(error.contains("column_comment_coverage 50.0%"), "{error}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_file_thresholds_apply_and_cli_overrides_them() {
        let dir = project("config", true);
        std::fs::write(
            dir.join("gate.json"),
            r#"{"min_column_coverage_pct": 90.0, "max_stale_days": null, "max_conflicts": null, "max_semantic_mismatches": null}"#,
        )
        .unwrap();
        let mut options = args(&dir);
        options.min_column_coverage = None;
        let report = evaluate(&options).unwrap();
        assert!(!report.passed);
        assert!(report
            .checks
            .iter()
            .all(|check| check.id == "column_comment_coverage"));
        options.min_column_coverage = Some(40.0);
        assert!(evaluate(&options).unwrap().passed);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
