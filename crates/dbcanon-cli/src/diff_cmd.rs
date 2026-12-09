use clap::Args;
use dbcanon_core::project::ProjectPaths;
use dbcanon_types::{DbCanonError, ExportLang};

use crate::{CliResult, OutputFormat};

#[derive(Debug, Clone, Args)]
pub struct DiffArgs {
    #[arg(
        value_name = "TARGET",
        help = "Project directory (with snapshot.previous.json) or source snapshot/registry file."
    )]
    pub target: String,
    #[arg(
        value_name = "TO",
        help = "Optional second snapshot.json or registry.yaml/json file to compare against."
    )]
    pub to: Option<String>,
    #[arg(
        long,
        value_name = "DIR",
        help = "Output directory for changeset.json and changeset.md."
    )]
    pub out: Option<String>,
    #[arg(
        long,
        value_enum,
        default_value_t = OutputFormat::Text,
        help = "Output format."
    )]
    pub format: OutputFormat,
    #[arg(long, help = "Output language: en (default) or zh.")]
    pub lang: Option<String>,
}

pub fn run_diff(args: DiffArgs) -> CliResult {
    let _ = args;
    Err(DbCanonError::NotImplemented("dbcanon diff is not implemented yet".to_string()).into())
}

pub fn on_scan_complete(
    paths: &ProjectPaths,
    format: OutputFormat,
    lang: ExportLang,
    diff: bool,
) -> CliResult {
    let _ = (paths, format, lang);
    if diff {
        return Err(DbCanonError::NotImplemented(
            "dbcanon scan --diff is not implemented yet".to_string(),
        )
        .into());
    }
    Ok(())
}
