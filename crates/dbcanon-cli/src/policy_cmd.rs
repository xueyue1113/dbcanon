use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;

use clap::{Subcommand, ValueEnum};
use dbcanon_core::custom_rules::{
    evaluate_rulepacks, load_rulepack_path, render_rule_eval_markdown, RuleEvalReport,
};
use dbcanon_core::governance::{
    audit_governance, load_governance, prune_stale_governance, save_governance,
    upsert_column_governance, upsert_table_governance,
};
use dbcanon_core::governance_split::{load_split_governance_dir, write_split_governance_dir};
use dbcanon_core::project::ProjectPaths;
use dbcanon_core::warehouse::{diff_governance_semantic, render_governance_semantic_diff_markdown};
use dbcanon_types::governance::{
    GovernanceDocument, MaskPolicy, PiiCategory, PiiState, SecurityLevel,
};

use crate::CliResult;

#[derive(Debug, Subcommand)]
pub enum PolicyCommand {
    #[command(
        about = "Show L1-L4 security posture, PII confirmation counts, and governance drift."
    )]
    Status {
        #[arg(value_name = "PROJECT_DIR")]
        project: String,
        #[arg(long, help = "Print status report as JSON.")]
        json: bool,
    },
    #[command(
        about = "Audit governance.yaml against the latest snapshot for stale entries, unconfirmed PII, and unowned L3/L4 tables."
    )]
    Audit {
        #[arg(value_name = "PROJECT_DIR")]
        project: String,
        #[arg(
            long,
            help = "Exit non-zero if stale entries, unconfirmed PII, or unowned sensitive tables exist."
        )]
        strict: bool,
        #[arg(long, help = "Print audit report as JSON.")]
        json: bool,
    },
    #[command(about = "Set table-level security level (L1-L4), Data Owner, domain, and tags.")]
    SetTable {
        #[arg(value_name = "PROJECT_DIR")]
        project: String,
        #[arg(long, value_name = "TABLE")]
        table: String,
        #[arg(long, value_name = "L1|L2|L3|L4")]
        level: Option<String>,
        #[arg(long, value_name = "OWNER")]
        owner: Option<String>,
        #[arg(long, value_name = "DOMAIN")]
        domain: Option<String>,
        #[arg(long, value_name = "TAG1,TAG2")]
        tags: Option<String>,
    },
    #[command(about = "Confirm a column as PII and record reviewer + UTC timestamp.")]
    ConfirmPii {
        #[arg(value_name = "PROJECT_DIR")]
        project: String,
        #[arg(long, value_name = "TABLE")]
        table: String,
        #[arg(long, value_name = "COLUMN")]
        column: String,
        #[arg(long, value_name = "CATEGORY")]
        category: Option<String>,
        #[arg(long, value_name = "auto|partial|redact|none")]
        mask: Option<String>,
        #[arg(long, value_name = "L1|L2|L3|L4")]
        level: Option<String>,
        #[arg(long, value_name = "REVIEWER")]
        by: Option<String>,
    },
    #[command(about = "Dismiss a false-positive PII column and record reviewer + UTC timestamp.")]
    DismissPii {
        #[arg(value_name = "PROJECT_DIR")]
        project: String,
        #[arg(long, value_name = "TABLE")]
        table: String,
        #[arg(long, value_name = "COLUMN")]
        column: String,
        #[arg(long, value_name = "REVIEWER")]
        by: Option<String>,
    },
    #[command(
        about = "Remove stale tables and columns from governance.yaml that no longer exist in the snapshot."
    )]
    PruneStale {
        #[arg(value_name = "PROJECT_DIR")]
        project: String,
        #[arg(
            long,
            help = "Preview stale entries without modifying governance.yaml."
        )]
        dry_run: bool,
        #[arg(long, help = "Print prune result as JSON.")]
        json: bool,
    },
    #[command(
        about = "Evaluate declarative Policy-as-Code YAML rules against the snapshot and governance metadata."
    )]
    CheckRules {
        #[arg(value_name = "PROJECT_DIR")]
        project: String,
        #[arg(
            long,
            value_name = "PATH",
            help = "Rulepack YAML file or directory; defaults to <project>/.dbcanon/rules or <project>/rules."
        )]
        rules: Option<String>,
        #[arg(
            long,
            help = "Exit non-zero if warning violations exist in addition to errors."
        )]
        strict: bool,
        #[arg(long, help = "Print rule evaluation report as JSON.")]
        json: bool,
        #[arg(long, help = "Print rule evaluation report as Markdown.")]
        markdown: bool,
    },
    #[command(
        about = "Split governance.yaml into index.yaml and per-table files under governance.d."
    )]
    Split {
        #[arg(value_name = "PROJECT_DIR")]
        project_root: PathBuf,
        #[arg(
            long,
            value_name = "DIR",
            help = "Output directory for split governance files (defaults to <project>/governance.d)."
        )]
        out_dir: Option<PathBuf>,
        #[arg(long, help = "Print split result as JSON.")]
        json: bool,
    },
    #[command(about = "Merge split governance directory back into governance.yaml.")]
    Merge {
        #[arg(value_name = "PROJECT_DIR")]
        project_root: PathBuf,
        #[arg(
            long,
            value_name = "DIR",
            help = "Split governance directory to merge (defaults to <project>/governance.d)."
        )]
        dir: Option<PathBuf>,
        #[arg(long, help = "Print merge result as JSON.")]
        json: bool,
    },
    #[command(about = "Write a starter Policy-as-Code YAML rulepack preset to disk.")]
    InitRules {
        #[arg(long, value_name = "PATH", help = "Destination YAML file path.")]
        out: PathBuf,
        #[arg(
            long,
            default_value = "dw",
            value_name = "dw|finance|ecommerce|pii",
            help = "Rulepack preset name."
        )]
        preset: String,
        #[arg(long, help = "Overwrite destination file if it already exists.")]
        force: bool,
    },
    #[command(about = "Compute a semantic diff between two governance.yaml files or git refs.")]
    Diff {
        #[arg(
            value_name = "BASE",
            help = "Base governance.yaml path or git ref (e.g. main or main:governance.yaml)."
        )]
        base: String,
        #[arg(value_name = "HEAD", help = "Head governance.yaml path or git ref.")]
        head: String,
        #[arg(long, value_enum, default_value_t = PolicyDiffFormat::Table, help = "Output format.")]
        format: PolicyDiffFormat,
    },
    #[command(about = "Split governance.yaml into one standalone YAML file per table.")]
    SplitPerTable {
        #[arg(long, default_value = ".", value_name = "DIR")]
        project_dir: PathBuf,
        #[arg(long, value_name = "DIR")]
        out_dir: PathBuf,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum PolicyDiffFormat {
    Table,
    Json,
    Md,
}

fn load_governance_source(spec: &str) -> Result<GovernanceDocument, Box<dyn std::error::Error>> {
    let trimmed = spec.trim();
    let path = Path::new(trimmed);
    if path.is_file() {
        return Ok(load_governance(path)?);
    }
    let candidates: Vec<String> = if trimmed.contains(':') {
        vec![trimmed.to_string()]
    } else {
        vec![
            format!("{trimmed}:governance.yaml"),
            format!("{trimmed}:.dbcanon/governance.yaml"),
        ]
    };
    let mut last_err = String::new();
    for git_spec in candidates {
        let output = ProcessCommand::new("git")
            .args(["show", &git_spec])
            .output()?;
        if output.status.success() {
            let text = String::from_utf8(output.stdout)?;
            let doc: GovernanceDocument = serde_yaml::from_str(&text)
                .map_err(|err| format!("failed to parse governance YAML from {git_spec}: {err}"))?;
            return Ok(doc);
        }
        last_err = String::from_utf8_lossy(&output.stderr).trim().to_string();
    }
    Err(format!("unable to load governance source '{trimmed}': {last_err}").into())
}

fn render_governance_diff_table(diff: &dbcanon_types::standards::GovernanceSemanticDiff) -> String {
    if !diff.has_changes {
        return "No semantic governance changes.\n".to_string();
    }
    let mut lines = vec![format!(
        "Governance semantic diff: {} change(s)",
        diff.changes.len()
    )];
    for change in &diff.changes {
        let target = match &change.column {
            Some(col) if !col.is_empty() => format!("{}.{}", change.table, col),
            _ => change.table.clone(),
        };
        let before = change.before.as_deref().unwrap_or("-");
        let after = change.after.as_deref().unwrap_or("-");
        lines.push(format!(
            "  [{}] {} ({} -> {}) {}",
            change.kind, target, before, after, change.summary
        ));
    }
    lines.push(String::new());
    lines.join("\n")
}

const RULEPACK_DW: &str = include_str!("../../../examples/rulepacks/dw-standard.yaml");
const RULEPACK_FINANCE: &str = include_str!("../../../examples/rulepacks/finance-compliance.yaml");
const RULEPACK_ECOMMERCE: &str = include_str!("../../../examples/rulepacks/ecommerce-dw.yaml");
const RULEPACK_PII: &str = include_str!("../../../examples/rulepacks/pii-strict.yaml");

fn rulepack_preset_content(preset: &str) -> Result<&'static str, String> {
    match preset.trim().to_ascii_lowercase().as_str() {
        "dw" | "dw-standard" => Ok(RULEPACK_DW),
        "finance" | "finance-compliance" => Ok(RULEPACK_FINANCE),
        "ecommerce" | "ecommerce-dw" => Ok(RULEPACK_ECOMMERCE),
        "pii" | "pii-strict" => Ok(RULEPACK_PII),
        other => Err(format!(
            "unknown rulepack preset '{other}' (expected dw, finance, ecommerce, or pii)"
        )),
    }
}

fn split_governance_dir(project_root: &Path) -> PathBuf {
    project_root.join("governance.d")
}

fn resolve_rules_path(project_root: &Path, explicit: Option<&str>) -> Result<PathBuf, String> {
    if let Some(raw) = explicit.map(str::trim).filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(raw));
    }
    let dot_rules = project_root.join(".dbcanon").join("rules");
    if dot_rules.exists() {
        return Ok(dot_rules);
    }
    let plain_rules = project_root.join("rules");
    if plain_rules.exists() {
        return Ok(plain_rules);
    }
    Err(format!(
        "no rulepack path found (checked {} and {}); pass --rules <PATH>",
        dot_rules.display(),
        plain_rules.display()
    ))
}

fn evaluate_project_rules(
    project: &str,
    rules: Option<&str>,
) -> Result<RuleEvalReport, Box<dyn std::error::Error>> {
    let paths = ProjectPaths::new(project.trim());
    let rules_path = resolve_rules_path(&paths.root, rules)?;
    let rulepacks = load_rulepack_path(&rules_path)?;
    let snapshot = paths.annotated_snapshot()?;
    let governance = load_governance(&paths.governance_path())?;
    Ok(evaluate_rulepacks(&rulepacks, &snapshot, Some(&governance)))
}

fn should_fail_check_rules(report: &RuleEvalReport, strict: bool) -> bool {
    report.error_count > 0 || (strict && report.warning_count > 0)
}

fn parse_security_level(raw: Option<&str>) -> Result<Option<SecurityLevel>, String> {
    match raw {
        None => Ok(None),
        Some(value) => SecurityLevel::parse(value).map(Some).ok_or_else(|| {
            format!("invalid security level '{value}' (expected L1, L2, L3, or L4)")
        }),
    }
}

fn parse_pii_category(raw: Option<&str>) -> Result<Option<PiiCategory>, String> {
    match raw {
        None => Ok(None),
        Some(value) => PiiCategory::parse(value).map(Some).ok_or_else(|| {
            format!(
                "invalid PII category '{value}' (expected secret, phone, email, id_card, bank_card, name, address, ip, or custom)"
            )
        }),
    }
}

fn parse_mask_policy(raw: Option<&str>) -> Result<Option<MaskPolicy>, String> {
    match raw {
        None => Ok(None),
        Some(value) => MaskPolicy::parse(value).map(Some).ok_or_else(|| {
            format!("invalid mask policy '{value}' (expected auto, partial, redact, or none)")
        }),
    }
}

pub fn policy_command(command: PolicyCommand) -> CliResult {
    match command {
        PolicyCommand::Status { project, json } => {
            let paths = ProjectPaths::new(project.trim());
            let snapshot = paths.annotated_snapshot()?;
            let doc = load_governance(&paths.governance_path())?;
            let report = audit_governance(&snapshot, &doc);
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!("project: {}", paths.root.display());
                println!(
                    "tables: total={} governed={} (L1={} L2={} L3={} L4={} unclassified={})",
                    report.total_tables,
                    report.governed_tables,
                    report.security_levels.l1,
                    report.security_levels.l2,
                    report.security_levels.l3,
                    report.security_levels.l4,
                    report.security_levels.unclassified
                );
                println!(
                    "pii: confirmed={} suspected={} dismissed={}",
                    report.confirmed_pii_columns,
                    report.suspected_pii_columns,
                    report.dismissed_pii_columns
                );
                println!(
                    "attention: unowned_sensitive={} stale_tables={} stale_columns={}",
                    report.unowned_sensitive_tables.len(),
                    report.stale_tables.len(),
                    report.stale_columns.len()
                );
            }
            Ok(())
        }
        PolicyCommand::Audit {
            project,
            strict,
            json,
        } => {
            let paths = ProjectPaths::new(project.trim());
            let snapshot = paths.annotated_snapshot()?;
            let doc = load_governance(&paths.governance_path())?;
            let report = audit_governance(&snapshot, &doc);
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!("project: {}", paths.root.display());
                for item in &report.unconfirmed_pii {
                    println!(
                        "unconfirmed_pii: {}.{} (category={}, mask={})",
                        item.table,
                        item.column,
                        item.category.map_or("unknown", |c| c.as_str()),
                        item.mask_policy.as_str()
                    );
                }
                for table in &report.unowned_sensitive_tables {
                    println!("unowned_sensitive_table: {table}");
                }
                for table in &report.stale_tables {
                    println!("stale_table: {table}");
                }
                for col in &report.stale_columns {
                    println!("stale_column: {}.{}", col.table, col.column);
                }
                println!(
                    "audit: {}",
                    if report.has_action_items() {
                        "ACTION_REQUIRED"
                    } else {
                        "CLEAN"
                    }
                );
            }
            if strict && report.has_action_items() {
                return Err(format!(
                    "governance audit failed: unconfirmed_pii={}, unowned_sensitive={}, stale_tables={}, stale_columns={}",
                    report.unconfirmed_pii.len(),
                    report.unowned_sensitive_tables.len(),
                    report.stale_tables.len(),
                    report.stale_columns.len()
                )
                .into());
            }
            Ok(())
        }
        PolicyCommand::SetTable {
            project,
            table,
            level,
            owner,
            domain,
            tags,
        } => {
            let paths = ProjectPaths::new(project.trim());
            let parsed_level = parse_security_level(level.as_deref())?;
            let tag_list: Vec<String> = tags
                .unwrap_or_default()
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let saved = upsert_table_governance(
                &paths.governance_path(),
                table.trim(),
                parsed_level,
                owner.as_deref(),
                domain.as_deref(),
                tag_list,
            )?;
            println!(
                "updated table governance: {} level={} owner={} domain={}",
                table.trim(),
                saved.security_level.map_or("-", |l| l.as_str()),
                saved.owner.as_deref().unwrap_or("-"),
                saved.domain.as_deref().unwrap_or("-")
            );
            Ok(())
        }
        PolicyCommand::ConfirmPii {
            project,
            table,
            column,
            category,
            mask,
            level,
            by,
        } => {
            let paths = ProjectPaths::new(project.trim());
            let parsed_level = parse_security_level(level.as_deref())?;
            let parsed_cat = parse_pii_category(category.as_deref())?;
            let parsed_mask = parse_mask_policy(mask.as_deref())?;
            let eff = upsert_column_governance(
                &paths.governance_path(),
                table.trim(),
                column.trim(),
                parsed_level,
                Some(PiiState::Confirmed),
                parsed_cat,
                parsed_mask,
                by.as_deref(),
            )?;
            println!(
                "confirmed PII: {}.{} level={} mask={}",
                table.trim(),
                column.trim(),
                eff.security_level.map_or("-", |l| l.as_str()),
                eff.mask_policy.as_str()
            );
            Ok(())
        }
        PolicyCommand::DismissPii {
            project,
            table,
            column,
            by,
        } => {
            let paths = ProjectPaths::new(project.trim());
            let eff = upsert_column_governance(
                &paths.governance_path(),
                table.trim(),
                column.trim(),
                None,
                Some(PiiState::Dismissed),
                None,
                Some(MaskPolicy::None),
                by.as_deref(),
            )?;
            println!(
                "dismissed PII: {}.{} mask={}",
                table.trim(),
                column.trim(),
                eff.mask_policy.as_str()
            );
            Ok(())
        }
        PolicyCommand::PruneStale {
            project,
            dry_run,
            json,
        } => {
            let paths = ProjectPaths::new(project.trim());
            let snapshot = paths.annotated_snapshot()?;
            let result = prune_stale_governance(&paths.governance_path(), &snapshot, dry_run)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "prune_stale ({}): removed_tables={} removed_columns={}",
                    if dry_run { "dry-run" } else { "applied" },
                    result.removed_tables.len(),
                    result.removed_columns.len()
                );
            }
            Ok(())
        }
        PolicyCommand::CheckRules {
            project,
            rules,
            strict,
            json,
            markdown,
        } => {
            let report = evaluate_project_rules(&project, rules.as_deref())?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else if markdown {
                print!("{}", render_rule_eval_markdown(&report));
            } else {
                for v in &report.violations {
                    let target = match v.column.as_deref() {
                        Some(col) => format!("{}.{col}", v.table),
                        None => v.table.clone(),
                    };
                    println!(
                        "{} [{}] {}: {}",
                        v.severity.as_str(),
                        v.rule_id,
                        target,
                        v.message
                    );
                }
                println!(
                    "rules: evaluated={} errors={} warnings={} info={} status={}",
                    report.evaluated_rules,
                    report.error_count,
                    report.warning_count,
                    report.info_count,
                    if should_fail_check_rules(&report, strict) {
                        "FAILED"
                    } else {
                        "PASSED"
                    }
                );
            }
            if should_fail_check_rules(&report, strict) {
                return Err(format!(
                    "policy rule check failed: errors={}, warnings={}, info={}",
                    report.error_count, report.warning_count, report.info_count
                )
                .into());
            }
            Ok(())
        }
        PolicyCommand::Split {
            project_root,
            out_dir,
            json,
        } => {
            let paths = ProjectPaths::new(&project_root);
            let doc = load_governance(&paths.governance_path())?;
            let target_dir = out_dir.unwrap_or_else(|| split_governance_dir(&paths.root));
            let written = write_split_governance_dir(&target_dir, &doc)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "project_root": paths.root,
                        "out_dir": target_dir,
                        "file_count": written.len(),
                        "files": written,
                    }))?
                );
            } else {
                println!(
                    "split governance: dir={} files={}",
                    target_dir.display(),
                    written.len()
                );
            }
            Ok(())
        }
        PolicyCommand::Merge {
            project_root,
            dir,
            json,
        } => {
            let paths = ProjectPaths::new(&project_root);
            let split_dir = dir.unwrap_or_else(|| split_governance_dir(&paths.root));
            let doc = load_split_governance_dir(&split_dir)?;
            let governance_path = paths.governance_path();
            save_governance(&governance_path, &doc)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "project_root": paths.root,
                        "dir": split_dir,
                        "governance_path": governance_path,
                        "table_count": doc.tables.len(),
                    }))?
                );
            } else {
                println!(
                    "merged governance: path={} tables={}",
                    governance_path.display(),
                    doc.tables.len()
                );
            }
            Ok(())
        }
        PolicyCommand::InitRules { out, preset, force } => {
            let content = rulepack_preset_content(&preset)?;
            if out.exists() && !force {
                return Err(format!(
                    "destination already exists: {} (pass --force to overwrite)",
                    out.display()
                )
                .into());
            }
            if let Some(parent) = out.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent)?;
                }
            }
            std::fs::write(&out, content)?;
            println!(
                "initialized rulepack '{}' at {}",
                preset.trim(),
                out.display()
            );
            Ok(())
        }
        PolicyCommand::SplitPerTable {
            project_dir,
            out_dir,
        } => crate::enterprise_cmd::run_policy_split_per_table(&project_dir, &out_dir),
        PolicyCommand::Diff { base, head, format } => {
            let base_doc = load_governance_source(&base)?;
            let head_doc = load_governance_source(&head)?;
            let diff = diff_governance_semantic(&base_doc, &head_doc);
            match format {
                PolicyDiffFormat::Table => print!("{}", render_governance_diff_table(&diff)),
                PolicyDiffFormat::Json => println!("{}", serde_json::to_string_pretty(&diff)?),
                PolicyDiffFormat::Md => {
                    print!("{}", render_governance_semantic_diff_markdown(&diff))
                }
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use clap::Parser;
    use dbcanon_types::{Catalog, ColumnMeta, DriverKind, ScanSnapshot, TableMeta};

    use super::*;

    #[derive(Debug, Parser)]
    struct TestCli {
        #[command(subcommand)]
        command: PolicyCommand,
    }

    fn setup_project(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dbcanon-policy-check-rules-{tag}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let paths = ProjectPaths::new(&dir);
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                tables: vec![TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![ColumnMeta {
                        name: "id".to_string(),
                        data_type: "bigint".to_string(),
                        nullable: false,
                        comment: Some("pk".to_string()),
                        primary_key: true,
                        unique: false,
                        comment_source: None,
                    }],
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

    #[test]
    fn parses_check_rules_subcommand_flags() {
        let parsed = TestCli::try_parse_from([
            "policy",
            "check-rules",
            "proj",
            "--rules",
            "custom.yaml",
            "--strict",
            "--markdown",
        ])
        .unwrap();
        assert!(matches!(
            parsed.command,
            PolicyCommand::CheckRules {
                project,
                rules,
                strict: true,
                json: false,
                markdown: true,
            } if project == "proj" && rules.as_deref() == Some("custom.yaml")
        ));
    }

    #[test]
    fn resolve_rules_path_prefers_dot_dbcanon_then_rules_then_explicit() {
        let dir = setup_project("resolve");
        assert!(resolve_rules_path(&dir, None).is_err());

        let plain = dir.join("rules");
        fs::create_dir_all(&plain).unwrap();
        assert_eq!(resolve_rules_path(&dir, None).unwrap(), plain);

        let dot = dir.join(".dbcanon").join("rules");
        fs::create_dir_all(&dot).unwrap();
        assert_eq!(resolve_rules_path(&dir, None).unwrap(), dot);

        let explicit = dir.join("override.yaml");
        assert_eq!(
            resolve_rules_path(&dir, Some(explicit.to_str().unwrap())).unwrap(),
            explicit
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_rules_handles_warnings_strict_and_errors() {
        let dir = setup_project("eval");
        let rules_dir = dir.join(".dbcanon").join("rules");
        fs::create_dir_all(&rules_dir).unwrap();
        fs::write(
            rules_dir.join("base.yaml"),
            r#"
name: base
rules:
  - id: tbl-comment
    name: Require table comment
    severity: warning
    target: table
    require_comment: true
"#,
        )
        .unwrap();

        assert!(policy_command(PolicyCommand::CheckRules {
            project: dir.to_string_lossy().to_string(),
            rules: None,
            strict: false,
            json: false,
            markdown: true,
        })
        .is_ok());

        assert!(policy_command(PolicyCommand::CheckRules {
            project: dir.to_string_lossy().to_string(),
            rules: None,
            strict: true,
            json: true,
            markdown: false,
        })
        .is_err());

        let err_file = dir.join("strict.yaml");
        fs::write(
            &err_file,
            r#"
name: strict
rules:
  - id: tbl-prefix
    name: Require dwd prefix
    severity: error
    target: table
    name_prefix: dwd_
"#,
        )
        .unwrap();
        assert!(policy_command(PolicyCommand::CheckRules {
            project: dir.to_string_lossy().to_string(),
            rules: Some(err_file.to_string_lossy().to_string()),
            strict: false,
            json: false,
            markdown: false,
        })
        .is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn all_bundled_rulepack_presets_parse_cleanly() {
        for preset in ["dw", "finance", "ecommerce", "pii"] {
            let content = rulepack_preset_content(preset).unwrap();
            let doc = dbcanon_core::custom_rules::parse_rulepack_yaml(content).unwrap();
            assert!(!doc.name.trim().is_empty());
            assert!(doc.rules.len() >= 5);
        }
        assert!(rulepack_preset_content("unknown-pack").is_err());
    }

    #[test]
    fn init_rules_creates_parents_and_respects_force_flag() {
        let dir = setup_project("init-rules");
        let target = dir.join("nested").join("rules").join("finance.yaml");

        policy_command(PolicyCommand::InitRules {
            out: target.clone(),
            preset: "finance".to_string(),
            force: false,
        })
        .unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), RULEPACK_FINANCE);

        assert!(policy_command(PolicyCommand::InitRules {
            out: target.clone(),
            preset: "pii".to_string(),
            force: false,
        })
        .is_err());

        policy_command(PolicyCommand::InitRules {
            out: target.clone(),
            preset: "pii".to_string(),
            force: true,
        })
        .unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), RULEPACK_PII);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn split_and_merge_roundtrip_governance_yaml() {
        let dir = setup_project("split-merge");
        let paths = ProjectPaths::new(&dir);
        upsert_table_governance(
            &paths.governance_path(),
            "orders",
            Some(SecurityLevel::L3),
            Some("fin_team"),
            Some("finance"),
            vec!["core".to_string()],
        )
        .unwrap();
        let original = load_governance(&paths.governance_path()).unwrap();

        let split_dir = dir.join("governance.d");
        policy_command(PolicyCommand::Split {
            project_root: dir.clone(),
            out_dir: None,
            json: true,
        })
        .unwrap();
        assert!(split_dir.join("index.yaml").is_file());
        assert!(split_dir.join("tables").is_dir());

        fs::remove_file(paths.governance_path()).unwrap();
        policy_command(PolicyCommand::Merge {
            project_root: dir.clone(),
            dir: None,
            json: true,
        })
        .unwrap();
        let merged = load_governance(&paths.governance_path()).unwrap();
        assert_eq!(merged.tables, original.tables);
        assert_eq!(merged.version, original.version);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn policy_diff_compares_two_governance_yaml_files() {
        let dir = setup_project("policy-diff");
        let base_path = dir.join("base.yaml");
        let head_path = dir.join("head.yaml");
        upsert_table_governance(
            &base_path,
            "orders",
            Some(SecurityLevel::L2),
            Some("team_a"),
            Some("trade"),
            vec![],
        )
        .unwrap();
        upsert_table_governance(
            &head_path,
            "orders",
            Some(SecurityLevel::L4),
            Some("team_b"),
            Some("trade"),
            vec![],
        )
        .unwrap();
        policy_command(PolicyCommand::Diff {
            base: base_path.to_string_lossy().to_string(),
            head: head_path.to_string_lossy().to_string(),
            format: PolicyDiffFormat::Md,
        })
        .unwrap();
        policy_command(PolicyCommand::Diff {
            base: base_path.to_string_lossy().to_string(),
            head: head_path.to_string_lossy().to_string(),
            format: PolicyDiffFormat::Json,
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }
}
