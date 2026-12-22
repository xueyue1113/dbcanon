use std::fs;
use std::path::PathBuf;

use clap::{Args, ValueEnum};
use dbcanon_core::project::ProjectPaths;
use dbcanon_export::contracts::{render_dbt_schema_yml, render_odcs_bundle};

use crate::CliResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ContractFormat {
    Odcs,
    Dbt,
}

#[derive(Debug, Args)]
pub struct ContractArgs {
    #[arg(
        value_name = "PROJECT_DIR",
        help = "Project directory written by scan --project-dir."
    )]
    pub project: String,
    #[arg(
        long,
        value_enum,
        default_value_t = ContractFormat::Odcs,
        help = "Contract standard to export: odcs (Open Data Contract Standard v3.0.2) or dbt (dbt schema.yml)."
    )]
    pub format: ContractFormat,
    #[arg(
        long,
        value_name = "PATH",
        help = "Output directory (for odcs) or file path (for dbt). Omit to print to stdout."
    )]
    pub out: Option<String>,
    #[arg(
        long,
        value_name = "NAME",
        default_value = "dbcanon",
        help = "Source or dataset prefix name embedded in exported contracts."
    )]
    pub source_name: String,
}

pub fn contract_command(args: &ContractArgs) -> CliResult {
    let paths = ProjectPaths::new(args.project.trim());
    if !paths.has_snapshot() {
        return Err(format!(
            "no scan snapshot in project {}; run scan --project-dir first",
            paths.root.display()
        )
        .into());
    }
    let snapshot = paths.annotated_snapshot()?;
    let governance = paths.load_governance().ok();

    match args.format {
        ContractFormat::Dbt => {
            let yaml = render_dbt_schema_yml(&snapshot, governance.as_ref(), &args.source_name)?;
            if let Some(out_path) = args.out.as_deref() {
                let target = PathBuf::from(out_path);
                if let Some(parent) = target.parent() {
                    if !parent.as_os_str().is_empty() {
                        fs::create_dir_all(parent)?;
                    }
                }
                fs::write(&target, yaml)?;
                println!("wrote dbt schema.yml -> {}", target.display());
            } else {
                print!("{yaml}");
            }
        }
        ContractFormat::Odcs => {
            let bundle = render_odcs_bundle(&snapshot, governance.as_ref(), &args.source_name)?;
            if let Some(out_dir) = args.out.as_deref() {
                let dir = PathBuf::from(out_dir);
                fs::create_dir_all(&dir)?;
                for (filename, yaml) in &bundle {
                    fs::write(dir.join(filename), yaml)?;
                }
                println!(
                    "wrote {} ODCS v3.0.2 data contracts -> {}",
                    bundle.len(),
                    dir.display()
                );
            } else {
                for (filename, yaml) in &bundle {
                    println!("# --- {filename} ---");
                    print!("{yaml}");
                }
            }
        }
    }
    Ok(())
}
