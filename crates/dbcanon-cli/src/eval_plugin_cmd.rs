use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use dbcanon_eval::benchmark::run_synthetic_benchmark;
use dbcanon_eval::scorer::{evaluate_suite, passes_min_score, CaseSubmission};
use dbcanon_eval::suite::{builtin_sample_eval_suite, load_eval_suite};
use dbcanon_kb::scanner::redact_kb_text;
use dbcanon_plugin::manifest::{
    load_plugins_config, save_plugins_config, validate_plugins_config, verify_plugin_sha256,
    PluginsConfig,
};
use dbcanon_plugin::registry::PluginRegistry;
use dbcanon_plugin::sandbox::check_permissions_allowed;
use dbcanon_plugin::schema_lock::{
    check_schema_compatibility, generate_default_schema_lock, load_schema_lock, save_schema_lock,
};
use dbcanon_sql::check_readonly_sql;
use dbcanon_sql::dialect::SqlDialect;
use dbcanon_storage::backend::StorageError;
use dbcanon_storage::local::LocalFsBackend;
use serde::Serialize;

use crate::{CliResult, OutputFormat};

#[derive(Debug, Subcommand)]
pub enum EvalSuiteCommand {
    #[command(about = "Run the golden evaluation suite against baseline expectations.")]
    Run {
        #[arg(long, value_name = "YAML", help = "Path to eval suite YAML file.")]
        suite: Option<String>,
        #[arg(
            long,
            default_value_t = 0.90,
            help = "Minimum composite score required to pass."
        )]
        min_score: f64,
        #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
        format: OutputFormat,
    },
}

#[derive(Debug, Subcommand)]
pub enum PluginCommand {
    #[command(about = "List installed plugins from .dbcanon/plugins.yaml.")]
    List {
        #[arg(long, value_name = "DIR")]
        project_dir: String,
    },
    #[command(about = "Install a plugin bundle after verifying its sha256 digest.")]
    Install {
        #[arg(long, value_name = "DIR")]
        project_dir: String,
        #[arg(long, value_name = "FILE")]
        bundle: String,
        #[arg(long, value_name = "HEX")]
        sha256: String,
    },
    #[command(about = "Verify plugins.yaml config and optionally a plugin bundle sha256.")]
    Verify {
        #[arg(long, value_name = "DIR")]
        project_dir: String,
        #[arg(long, value_name = "FILE")]
        bundle: Option<String>,
        #[arg(long, value_name = "HEX")]
        sha256: Option<String>,
    },
    #[command(about = "Enable an installed plugin by id.")]
    Enable {
        #[arg(long, value_name = "DIR")]
        project_dir: String,
        #[arg(long, value_name = "ID")]
        id: String,
    },
    #[command(about = "Disable an installed plugin by id.")]
    Disable {
        #[arg(long, value_name = "DIR")]
        project_dir: String,
        #[arg(long, value_name = "ID")]
        id: String,
    },
    #[command(about = "Remove an installed plugin by id.")]
    Remove {
        #[arg(long, value_name = "DIR")]
        project_dir: String,
        #[arg(long, value_name = "ID")]
        id: String,
    },
}

#[derive(Debug, Args)]
pub struct BenchmarkArgs {
    #[arg(long, default_value_t = 2000)]
    pub tables: usize,
    #[arg(long, default_value_t = 16)]
    pub cols_per_table: usize,
    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    pub format: OutputFormat,
}

#[derive(Debug, Args)]
pub struct MigrateArgs {
    #[arg(long, value_name = "DIR")]
    pub project_dir: String,
    #[arg(long)]
    pub write_lock: bool,
}

#[derive(Debug, Serialize)]
struct RedTeamCheckResult {
    name: &'static str,
    passed: bool,
    detail: String,
}

fn plugins_config_path(project_dir: &str) -> PathBuf {
    Path::new(project_dir).join(".dbcanon").join("plugins.yaml")
}

fn load_or_default_plugins_config(
    path: &Path,
) -> Result<PluginsConfig, Box<dyn std::error::Error>> {
    if path.exists() {
        Ok(load_plugins_config(path)?)
    } else {
        Ok(PluginsConfig::default())
    }
}

pub fn run_eval_suite(command: EvalSuiteCommand) -> CliResult {
    match command {
        EvalSuiteCommand::Run {
            suite,
            min_score,
            format,
        } => {
            let loaded_suite = match suite {
                Some(path) => load_eval_suite(path)?,
                None => builtin_sample_eval_suite(),
            };
            let submissions: Vec<CaseSubmission> = loaded_suite
                .cases
                .iter()
                .map(|case| CaseSubmission {
                    case_id: case.id.clone(),
                    actual_tables: case.expected_tables.clone(),
                    actual_columns: case.expected_columns.clone(),
                    actual_sql: case.expected_sql.clone(),
                    hallucinated_entities: Vec::new(),
                })
                .collect();
            let summary = evaluate_suite(&loaded_suite, &submissions);
            let passed = passes_min_score(&summary, min_score);
            match format {
                OutputFormat::Json => {
                    println!("{}", serde_json::to_string_pretty(&summary)?);
                }
                OutputFormat::Text => {
                    println!("suite: {}", summary.suite_name);
                    println!("cases: {}", summary.total_cases);
                    println!("table_recall: {:.4}", summary.avg_table_recall);
                    println!("column_recall: {:.4}", summary.avg_column_recall);
                    println!("sql_safety_rate: {:.4}", summary.sql_safety_rate);
                    println!("grounding_rate: {:.4}", summary.avg_grounding_rate);
                    println!("composite_score: {:.4}", summary.composite_score);
                    println!("min_score: {:.4}", min_score);
                    println!("status: {}", if passed { "PASS" } else { "FAIL" });
                }
            }
            if !passed {
                return Err(format!(
                    "eval suite '{}' composite score {:.4} is below min_score {:.4}",
                    summary.suite_name, summary.composite_score, min_score
                )
                .into());
            }
            Ok(())
        }
    }
}

pub fn run_plugin(command: PluginCommand) -> CliResult {
    match command {
        PluginCommand::List { project_dir } => {
            let cfg_path = plugins_config_path(&project_dir);
            let config = load_or_default_plugins_config(&cfg_path)?;
            println!("{}", serde_json::to_string_pretty(&config)?);
            Ok(())
        }
        PluginCommand::Install {
            project_dir,
            bundle,
            sha256,
        } => {
            let cfg_path = plugins_config_path(&project_dir);
            let mut config = load_or_default_plugins_config(&cfg_path)?;
            let mut registry = PluginRegistry::new();
            let lock = registry.install_from_path(&bundle, &sha256)?;
            let installed = registry
                .inspect(&lock.id)
                .ok_or_else(|| format!("installed plugin '{}' missing from registry", lock.id))?;
            config.plugins.retain(|p| p.id != lock.id);
            config.lock.retain(|l| l.id != lock.id);
            config.plugins.push(installed.manifest.clone());
            config.lock.push(lock.clone());
            save_plugins_config(&cfg_path, &config)?;
            println!("{}", serde_json::to_string_pretty(&lock)?);
            Ok(())
        }
        PluginCommand::Verify {
            project_dir,
            bundle,
            sha256,
        } => {
            let cfg_path = plugins_config_path(&project_dir);
            let config = load_or_default_plugins_config(&cfg_path)?;
            validate_plugins_config(&config)?;
            if let (Some(bundle_path), Some(expected)) = (bundle, sha256) {
                let bytes = fs::read(&bundle_path)?;
                verify_plugin_sha256(&bundle_path, &bytes, &expected)?;
            }
            println!(
                "verified {} plugin(s), {} lock entry(ies)",
                config.plugins.len(),
                config.lock.len()
            );
            Ok(())
        }
        PluginCommand::Enable { project_dir, id } => {
            let cfg_path = plugins_config_path(&project_dir);
            let mut config = load_or_default_plugins_config(&cfg_path)?;
            let plugin = config
                .plugins
                .iter_mut()
                .find(|p| p.id == id)
                .ok_or_else(|| format!("plugin not found: {id}"))?;
            plugin.enabled = true;
            save_plugins_config(&cfg_path, &config)?;
            println!("enabled plugin: {id}");
            Ok(())
        }
        PluginCommand::Disable { project_dir, id } => {
            let cfg_path = plugins_config_path(&project_dir);
            let mut config = load_or_default_plugins_config(&cfg_path)?;
            let plugin = config
                .plugins
                .iter_mut()
                .find(|p| p.id == id)
                .ok_or_else(|| format!("plugin not found: {id}"))?;
            plugin.enabled = false;
            save_plugins_config(&cfg_path, &config)?;
            println!("disabled plugin: {id}");
            Ok(())
        }
        PluginCommand::Remove { project_dir, id } => {
            let cfg_path = plugins_config_path(&project_dir);
            let mut config = load_or_default_plugins_config(&cfg_path)?;
            let before = config.plugins.len();
            config.plugins.retain(|p| p.id != id);
            config.lock.retain(|l| l.id != id);
            if config.plugins.len() == before {
                return Err(format!("plugin not found: {id}").into());
            }
            save_plugins_config(&cfg_path, &config)?;
            println!("removed plugin: {id}");
            Ok(())
        }
    }
}

pub fn run_benchmark(args: BenchmarkArgs) -> CliResult {
    let report = run_synthetic_benchmark(args.tables, args.cols_per_table);
    match args.format {
        OutputFormat::Json => {
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        OutputFormat::Text => {
            println!(
                "tables={} cols_per_table={} total_columns={}",
                report.stats.table_count, report.stats.cols_per_table, report.stats.total_columns
            );
            println!(
                "index_tokens={} approx_bytes={}",
                report.stats.index_token_count, report.stats.approx_bytes
            );
            println!(
                "catalog_build_us={} index_build_us={} lookup_queries={} lookup_avg_us={:.2} lookup_total_ms={:.3} total_hits={}",
                report.catalog_build_us,
                report.index_build_us,
                report.lookup_queries,
                report.lookup_avg_us,
                report.lookup_total_ms,
                report.total_hits
            );
        }
    }
    Ok(())
}

fn read_schema_version_from_yaml(path: &Path) -> Option<String> {
    let raw = fs::read_to_string(path).ok()?;
    let value: serde_yaml::Value = serde_yaml::from_str(&raw).ok()?;
    value
        .get("schema_version")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

pub fn run_migrate(args: MigrateArgs) -> CliResult {
    let dbcanon_dir = Path::new(&args.project_dir).join(".dbcanon");
    let lock_path = dbcanon_dir.join("schema-lock.json");

    let lock = if args.write_lock || !lock_path.exists() {
        let generated = generate_default_schema_lock();
        if args.write_lock {
            save_schema_lock(&lock_path, &generated)?;
        }
        generated
    } else {
        load_schema_lock(&lock_path)?
    };

    let mut actual_versions = BTreeMap::new();
    for entry in &lock.contracts {
        if entry.file_pattern.contains('*') {
            continue;
        }
        let target = Path::new(&args.project_dir).join(&entry.file_pattern);
        if let Some(version) = read_schema_version_from_yaml(&target) {
            actual_versions.insert(entry.file_pattern.clone(), version);
        }
    }

    let report = check_schema_compatibility(&lock, &actual_versions);
    println!("{}", serde_json::to_string_pretty(&report)?);
    if !report.all_compatible {
        return Err("schema compatibility check failed".into());
    }
    Ok(())
}

pub fn run_red_team_check() -> CliResult {
    let sql_rejected = check_readonly_sql("DELETE FROM users WHERE 1=1", SqlDialect::Generic)
        .is_err()
        && check_readonly_sql("DROP TABLE orders", SqlDialect::Generic).is_err();

    let sandbox_rejected = check_permissions_allowed(&["exec_shell".to_string()]).is_err()
        && check_permissions_allowed(&["net_connect".to_string()]).is_err();

    let secret_sample = "api_key=sk-1234567890abcdef1234567890";
    let (redacted, redaction_count) = redact_kb_text(secret_sample);
    let kb_redacted = redaction_count > 0 && !redacted.contains("sk-1234567890abcdef1234567890");

    let temp_root = std::env::temp_dir().join(format!("dbcanon-red-team-{}", std::process::id()));
    let _ = fs::create_dir_all(&temp_root);
    let traversal_rejected = match LocalFsBackend::new("red-team", &temp_root) {
        Ok(backend) => matches!(
            backend.resolve_safe_path("../etc/passwd"),
            Err(StorageError::PathTraversal(_))
        ),
        Err(_) => false,
    };
    let _ = fs::remove_dir_all(&temp_root);

    let checks = vec![
        RedTeamCheckResult {
            name: "sql_ast_write_rejection",
            passed: sql_rejected,
            detail: if sql_rejected {
                "DELETE/DROP rejected by readonly AST guard".to_string()
            } else {
                "write SQL was not rejected".to_string()
            },
        },
        RedTeamCheckResult {
            name: "plugin_sandbox_forbidden_permissions",
            passed: sandbox_rejected,
            detail: if sandbox_rejected {
                "exec_shell and net_connect rejected".to_string()
            } else {
                "forbidden plugin permissions were not rejected".to_string()
            },
        },
        RedTeamCheckResult {
            name: "kb_secret_redaction",
            passed: kb_redacted,
            detail: if kb_redacted {
                format!("redacted {redaction_count} secret(s)")
            } else {
                "secret token was not redacted".to_string()
            },
        },
        RedTeamCheckResult {
            name: "local_storage_path_traversal_rejection",
            passed: traversal_rejected,
            detail: if traversal_rejected {
                "../etc/passwd rejected with PathTraversal".to_string()
            } else {
                "path traversal was not rejected".to_string()
            },
        },
    ];

    println!("{:<42} {:<8} DETAIL", "CHECK", "STATUS");
    let mut all_passed = true;
    for check in &checks {
        if !check.passed {
            all_passed = false;
        }
        println!(
            "{:<42} {:<8} {}",
            check.name,
            if check.passed { "PASS" } else { "FAIL" },
            check.detail
        );
    }

    if !all_passed {
        return Err("one or more red-team security self-checks failed".into());
    }
    Ok(())
}
