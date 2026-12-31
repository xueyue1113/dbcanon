use std::fs;
use std::path::{Path, PathBuf};

use clap::Subcommand;
use dbcanon_core::demo::init_demo_workspace;
use dbcanon_core::golden_eval::run_golden_eval;
use dbcanon_core::metric_compiler::{compile_metric_from_project, MetricCompileRequest};
use dbcanon_core::project::ProjectPaths;
use dbcanon_core::query_heat::{analyze_query_log, save_query_heat};
use dbcanon_export::portal::export_static_portal;
use serde_json::json;

use crate::CliResult;

#[derive(Debug, Clone, Subcommand)]
pub enum DemoCommand {
    #[command(about = "Initialize a ready-to-use demo governance workspace.")]
    Init {
        #[arg(value_name = "DIR", help = "Target directory for the demo workspace.")]
        dir: PathBuf,
    },
}

#[derive(Debug, Clone, Subcommand)]
pub enum EvalSubcommand {
    #[command(about = "Run golden SQL recall and governance evaluation on a project directory.")]
    Golden {
        #[arg(
            long,
            default_value = ".",
            value_name = "DIR",
            help = "Project directory containing snapshot.json and .dbcanon/."
        )]
        project_dir: PathBuf,
        #[arg(long, help = "Print JSON output.")]
        json: bool,
    },
}

pub fn run_demo(command: DemoCommand) -> CliResult {
    match command {
        DemoCommand::Init { dir } => {
            let summary = init_demo_workspace(&dir)?;
            let seed_sql = dir.join("demo_seed.sql");
            let payload = json!({
                "project_root": summary.project_root,
                "db_path": summary.db_path,
                "seed_sql_path": seed_sql.display().to_string(),
                "sqlite_materialized": false,
                "table_count": summary.table_count,
                "saved_sql_count": summary.saved_sql_count,
                "lineage_graph_count": summary.lineage_graph_count,
                "metric_count": summary.metric_count,
                "open_ai_requests": summary.open_ai_requests,
            });
            println!("{}", serde_json::to_string_pretty(&payload)?);
            Ok(())
        }
    }
}

pub fn run_portal_export(project_dir: &Path, out: Option<&Path>) -> CliResult {
    let result = export_static_portal(project_dir, out)?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}

pub fn run_lineage_import_query_log(
    project_dir: &Path,
    input: &Path,
    format: Option<&str>,
) -> CliResult {
    let content = fs::read_to_string(input)?;
    let paths = ProjectPaths::new(project_dir);
    let catalog_tables: Vec<String> = if paths.has_snapshot() {
        paths
            .annotated_snapshot()
            .map(|snap| snap.catalog.tables.into_iter().map(|t| t.name).collect())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let report = analyze_query_log(&content, format, &catalog_tables);
    let saved_path = save_query_heat(project_dir, &report)?;
    let payload = json!({
        "saved_path": saved_path.display().to_string(),
        "source_format": report.source_format,
        "total_queries_parsed": report.total_queries_parsed,
        "hot_count": report.hot_count,
        "warm_count": report.warm_count,
        "cold_count": report.cold_count,
        "zombie_count": report.zombie_count,
        "frequent_joins_count": report.frequent_joins.len(),
        "inferred_lineage_count": report.inferred_lineage.len(),
        "zombie_tables": report.zombie_tables,
        "warnings": report.warnings,
    });
    println!("{}", serde_json::to_string_pretty(&payload)?);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn run_standard_compile_metric(
    project_dir: &Path,
    metric: String,
    dimensions: Option<String>,
    date_from: Option<String>,
    date_to: Option<String>,
    time_column: Option<String>,
    where_clauses: Vec<String>,
    limit: Option<usize>,
    dialect: Option<String>,
) -> CliResult {
    let dims: Vec<String> = dimensions
        .map(|raw| {
            raw.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();
    let req = MetricCompileRequest {
        metric,
        dimensions: dims,
        date_from,
        date_to,
        time_column,
        where_clauses,
        limit,
        dialect,
    };
    let compiled = compile_metric_from_project(project_dir, &req)?;
    println!("{}", serde_json::to_string_pretty(&compiled)?);
    Ok(())
}

pub fn run_eval_golden(project_dir: &Path, as_json: bool) -> CliResult {
    let report = run_golden_eval(project_dir)?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("{}", report.summary);
        println!(
            "cases={}/{} baseline_recall={:.2}% dbcanon_recall={:.2}% gain={:+.2}% gov_readiness={} overall={}",
            report.passed_cases,
            report.total_cases,
            report.baseline_avg_recall * 100.0,
            report.dbcanon_avg_recall * 100.0,
            report.recall_gain_pct,
            report.governance_readiness_score,
            report.overall_score
        );
    }
    Ok(())
}
