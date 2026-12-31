use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use clap::{Subcommand, ValueEnum};
use dbcanon_core::active_security::load_masking_spec;
use dbcanon_core::collab_scale::{
    build_pr_review_summary, check_consumer_impacts, mine_standards_from_catalog,
    split_governance_per_table, verify_sql_metric_alignment,
};
use dbcanon_core::compliance::{
    build_evidence_bundle, builtin_compliance_packs, evaluate_compliance_pack, ComplianceReport,
};
use dbcanon_core::federation_ext::{
    audit_oltp_to_ods_parity, compute_ai_readiness, compute_finops_attribution,
    load_consumers_registry, load_federation_spec, plan_backfill_dag,
};
use dbcanon_core::governance::load_governance;
use dbcanon_core::project::ProjectPaths;
use dbcanon_core::standards::load_standards_bundle;
use dbcanon_export::enterprise_export::{
    build_static_catalog_portal_html, export_compliance_report_html, CatalogPortalColumn,
    CatalogPortalTable, PortalComplianceRow,
};
use dbcanon_types::digest::sha256_hex;
use dbcanon_types::governance::{GovernanceDocument, SecurityLevel};
use dbcanon_types::{Catalog, ScanSnapshot};
use serde_json::json;

use crate::CliResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ComplianceFormat {
    Json,
    Md,
    Html,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum TextJsonFormat {
    Json,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum MdJsonFormat {
    Md,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum JsonMdFormat {
    Json,
    Md,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum YamlJsonFormat {
    Yaml,
    Json,
}

#[derive(Debug, Subcommand)]
pub enum ComplianceCommand {
    #[command(
        about = "Evaluate built-in compliance packs (pipl, dsl, gdpr, soc2, pci-dss, hipaa, or all)."
    )]
    Check {
        #[arg(long, default_value = ".", value_name = "DIR")]
        project_dir: PathBuf,
        #[arg(long, default_value = "all", value_name = "PACK")]
        pack: String,
        #[arg(long, value_name = "DIR")]
        out_dir: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = ComplianceFormat::Json)]
        format: ComplianceFormat,
    },
}

#[derive(Debug, Subcommand)]
pub enum PortalCommand {
    #[command(about = "Build a zero-backend single-file searchable static catalog portal HTML.")]
    Build {
        #[arg(long, default_value = ".", value_name = "DIR")]
        project_dir: PathBuf,
        #[arg(long, value_name = "DIR_OR_HTML")]
        out: PathBuf,
        #[arg(long, default_value = "L4", value_name = "L1|L2|L3|L4")]
        max_level: String,
    },
    #[command(
        about = "Export a rich offline static data governance portal HTML with lineage, heat, glossary, and metrics."
    )]
    Export {
        #[arg(long, default_value = ".", value_name = "DIR")]
        project_dir: PathBuf,
        #[arg(long, value_name = "PATH")]
        out: Option<PathBuf>,
    },
}

#[derive(Debug, Subcommand)]
pub enum FederationCommand {
    #[command(about = "Audit OLTP-to-ODS schema parity across .dbcanon/federation.yaml sources.")]
    SyncCheck {
        #[arg(long, default_value = ".", value_name = "DIR")]
        project_dir: PathBuf,
        #[arg(long, value_enum, default_value_t = TextJsonFormat::Text)]
        format: TextJsonFormat,
    },
}

#[derive(Debug, Subcommand)]
pub enum PrCommand {
    #[command(
        about = "Generate a governance PR review summary for changed tables and consumer alerts."
    )]
    ReviewBot {
        #[arg(long, default_value = ".", value_name = "DIR")]
        project_dir: PathBuf,
        #[arg(long, value_name = "A,B")]
        changed_tables: Option<String>,
        #[arg(long, value_enum, default_value_t = MdJsonFormat::Md)]
        format: MdJsonFormat,
    },
}

#[derive(Debug, Subcommand)]
pub enum TeamCommand {
    #[command(about = "Produce a governance digest with AI readiness and FinOps summary.")]
    Digest {
        #[arg(long, default_value = ".", value_name = "DIR")]
        project_dir: PathBuf,
        #[arg(long, default_value = "7d", value_name = "WINDOW")]
        since: String,
        #[arg(long, value_enum, default_value_t = MdJsonFormat::Md)]
        format: MdJsonFormat,
    },
}

#[derive(Debug, Subcommand)]
pub enum SnapshotCommand {
    #[command(about = "Compare two snapshot JSON files for added, removed, and modified tables.")]
    Diff {
        #[arg(value_name = "SNAP_A")]
        snap_a: PathBuf,
        #[arg(value_name = "SNAP_B")]
        snap_b: PathBuf,
        #[arg(long, value_enum, default_value_t = JsonMdFormat::Json)]
        format: JsonMdFormat,
    },
}

pub(crate) fn load_project_catalog(dir: &Path) -> Result<Catalog, Box<dyn std::error::Error>> {
    let paths = ProjectPaths::new(dir);
    if paths.has_snapshot() {
        Ok(paths.annotated_snapshot()?.catalog)
    } else {
        Ok(Catalog::default())
    }
}

pub(crate) fn load_project_lineage_edges(dir: &Path) -> Vec<(String, String)> {
    let graphs = crate::lineage_cmd::load_project_lineage_graphs(dir).unwrap_or_default();
    let mut edges = Vec::new();
    for graph in graphs {
        let node_names: BTreeMap<String, String> =
            graph.nodes.into_iter().map(|n| (n.id, n.name)).collect();
        for edge in graph.edges {
            let from = node_names
                .get(&edge.source_node_id)
                .cloned()
                .unwrap_or_else(|| edge.source_node_id.clone());
            let to = node_names
                .get(&edge.target_node_id)
                .cloned()
                .unwrap_or_else(|| edge.target_node_id.clone());
            edges.push((from, to));
        }
    }
    edges
}

pub(crate) fn load_federation_catalogs(
    dir: &Path,
    local_catalog: &Catalog,
) -> BTreeMap<String, Catalog> {
    let fed = load_federation_spec(dir).unwrap_or_default();
    let mut catalogs = BTreeMap::new();
    catalogs.insert("local".to_string(), local_catalog.clone());
    for source in &fed.sources {
        let path = if source.snapshot_path.trim().is_empty() {
            continue;
        } else {
            let candidate = PathBuf::from(&source.snapshot_path);
            if candidate.is_absolute() {
                candidate
            } else {
                dir.join(candidate)
            }
        };
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(snapshot) = serde_json::from_str::<ScanSnapshot>(&raw) {
                catalogs.insert(source.id.clone(), snapshot.catalog);
            } else if let Ok(cat) = serde_json::from_str::<Catalog>(&raw) {
                catalogs.insert(source.id.clone(), cat);
            }
        }
    }
    catalogs
}

fn reports_to_portal_rows(reports: &[ComplianceReport]) -> Vec<PortalComplianceRow> {
    let mut rows = Vec::new();
    for report in reports {
        for c in &report.controls {
            rows.push(PortalComplianceRow {
                id: format!("{}:{}", report.pack_id, c.id),
                clause: c.clause.clone(),
                title: c.title.clone(),
                status: c.status.as_str().to_string(),
                evidence: c.evidence.clone(),
                remediation: c.remediation.clone(),
            });
        }
    }
    rows
}

fn render_compliance_md(reports: &[ComplianceReport], overall_pct: f64) -> String {
    let mut lines = vec![
        "# Compliance Check Report".to_string(),
        String::new(),
        format!("- **Packs evaluated**: {}", reports.len()),
        format!("- **Overall coverage**: {overall_pct:.1}%"),
    ];
    for report in reports {
        lines.push(String::new());
        lines.push(format!(
            "## {} ({}) - {:.1}%",
            report.pack_name, report.pack_id, report.coverage_pct
        ));
        lines.push(String::new());
        lines.push("| ID | Clause | Title | Status | Evidence |".to_string());
        lines.push("| --- | --- | --- | --- | --- |".to_string());
        for c in &report.controls {
            lines.push(format!(
                "| {} | {} | {} | {} | {} |",
                c.id,
                c.clause,
                c.title,
                c.status.as_str(),
                c.evidence
            ));
        }
    }
    lines.join("\n") + "\n"
}

pub fn run_compliance(command: ComplianceCommand) -> CliResult {
    match command {
        ComplianceCommand::Check {
            project_dir,
            pack,
            out_dir,
            format,
        } => {
            let catalog = load_project_catalog(&project_dir)?;
            let gov = load_governance(&ProjectPaths::new(&project_dir).governance_path())
                .unwrap_or_default();
            let masking = load_masking_spec(&project_dir).ok();
            let pack_low = pack.trim().to_ascii_lowercase();
            let packs: Vec<_> = builtin_compliance_packs()
                .into_iter()
                .filter(|p| pack_low == "all" || p.id.eq_ignore_ascii_case(&pack_low))
                .collect();
            if packs.is_empty() {
                return Err(format!("unknown compliance pack: {pack}").into());
            }

            let reports: Vec<ComplianceReport> = packs
                .iter()
                .map(|p| {
                    evaluate_compliance_pack(p, &catalog, &gov, masking.as_ref(), false, false)
                })
                .collect();
            let now = dbcanon_types::time::iso8601_utc(std::time::SystemTime::now());
            let bundle = build_evidence_bundle(&reports, &catalog, &gov, "cli", &now);
            let rows = reports_to_portal_rows(&reports);
            let manifest_lines: Vec<String> = bundle
                .sha256sums
                .iter()
                .map(|(k, v)| format!("{v}  {k}"))
                .collect();
            let manifest_text = manifest_lines.join("\n");
            let pack_label = if pack_low == "all" {
                "All Compliance Packs".to_string()
            } else {
                packs[0].name.clone()
            };
            let html = export_compliance_report_html(
                &pack_label,
                bundle.overall_coverage_pct.round() as u32,
                &rows,
                &manifest_text,
            );
            let evidence_json = serde_json::to_string_pretty(&bundle)?;

            if let Some(dir) = out_dir {
                fs::create_dir_all(&dir)?;
                let ev_path = dir.join("evidence.json");
                let html_path = dir.join("compliance-report.html");
                let sums_path = dir.join("SHA256SUMS.txt");
                fs::write(&ev_path, &evidence_json)?;
                fs::write(&html_path, &html)?;
                let sums = format!(
                    "{}  evidence.json\n{}  compliance-report.html\n",
                    sha256_hex(evidence_json.as_bytes()),
                    sha256_hex(html.as_bytes()),
                );
                fs::write(&sums_path, sums)?;
            }

            match format {
                ComplianceFormat::Json => println!("{evidence_json}"),
                ComplianceFormat::Md => {
                    print!(
                        "{}",
                        render_compliance_md(&reports, bundle.overall_coverage_pct)
                    );
                }
                ComplianceFormat::Html => print!("{html}"),
            }
            Ok(())
        }
    }
}

fn build_portal_tables(catalog: &Catalog, gov: &GovernanceDocument) -> Vec<CatalogPortalTable> {
    catalog
        .tables
        .iter()
        .map(|t| {
            let tg = gov
                .tables
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&t.name))
                .map(|(_, v)| v);
            let tbl_level = tg
                .and_then(|g| g.security_level)
                .unwrap_or(SecurityLevel::L1);
            let columns = t
                .columns
                .iter()
                .map(|c| {
                    let cg = tg.and_then(|g| {
                        g.columns
                            .iter()
                            .find(|(k, _)| k.eq_ignore_ascii_case(&c.name))
                            .map(|(_, v)| v)
                    });
                    let col_level = cg.and_then(|g| g.security_level).unwrap_or(tbl_level);
                    CatalogPortalColumn {
                        name: c.name.clone(),
                        data_type: c.data_type.clone(),
                        nullable: c.nullable,
                        security_level: col_level.as_str().to_string(),
                        pii_category: cg
                            .and_then(|g| g.pii_category.map(|p| p.as_str().to_string())),
                        comment: c.comment.clone(),
                        is_primary_key: c.primary_key,
                    }
                })
                .collect();
            CatalogPortalTable {
                name: t.name.clone(),
                domain: tg.and_then(|g| g.domain.clone()),
                layer: None,
                owner: tg.and_then(|g| g.owner.clone()),
                security_level: tbl_level.as_str().to_string(),
                comment: t.comment.clone(),
                row_count_hint: None,
                columns,
            }
        })
        .collect()
}

pub fn run_portal(command: PortalCommand) -> CliResult {
    match command {
        PortalCommand::Build {
            project_dir,
            out,
            max_level,
        } => {
            let catalog = load_project_catalog(&project_dir)?;
            let gov = load_governance(&ProjectPaths::new(&project_dir).governance_path())
                .unwrap_or_default();
            let tables = build_portal_tables(&catalog, &gov);
            let now = dbcanon_types::time::iso8601_utc(std::time::SystemTime::now());
            let html = build_static_catalog_portal_html(
                "dbcanon Catalog Portal",
                &tables,
                &max_level,
                &now,
            );

            let out_path = if out
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("html"))
            {
                if let Some(parent) = out.parent() {
                    if !parent.as_os_str().is_empty() {
                        fs::create_dir_all(parent)?;
                    }
                }
                out
            } else {
                fs::create_dir_all(&out)?;
                out.join("index.html")
            };
            fs::write(&out_path, html)?;
            println!("wrote static catalog portal: {}", out_path.display());
            Ok(())
        }
        PortalCommand::Export { project_dir, out } => {
            crate::v0135_cmd::run_portal_export(&project_dir, out.as_deref())
        }
    }
}

pub fn run_federation(command: FederationCommand) -> CliResult {
    match command {
        FederationCommand::SyncCheck {
            project_dir,
            format,
        } => {
            let fed = load_federation_spec(&project_dir).unwrap_or_default();
            let local_catalog = load_project_catalog(&project_dir)?;
            let catalogs = load_federation_catalogs(&project_dir, &local_catalog);
            let findings = audit_oltp_to_ods_parity(&fed, &catalogs);
            match format {
                TextJsonFormat::Json => {
                    println!("{}", serde_json::to_string_pretty(&findings)?);
                }
                TextJsonFormat::Text => {
                    if findings.is_empty() {
                        println!("federation sync-check: 0 parity findings");
                    } else {
                        println!("federation sync-check: {} finding(s)", findings.len());
                        for f in &findings {
                            println!(
                                "  [{}] {} -> {} : {}",
                                f.severity, f.from_table, f.to_table, f.reason
                            );
                        }
                    }
                }
            }
            Ok(())
        }
    }
}

pub fn run_pr(command: PrCommand) -> CliResult {
    match command {
        PrCommand::ReviewBot {
            project_dir,
            changed_tables,
            format,
        } => {
            let tables: Vec<String> = changed_tables
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect();
            let consumers = load_consumers_registry(&project_dir).unwrap_or_default();
            let alerts = check_consumer_impacts(&consumers, &tables);
            let mut findings = Vec::new();
            let gov = load_governance(&ProjectPaths::new(&project_dir).governance_path())
                .unwrap_or_default();
            for tbl in &tables {
                let entry = gov
                    .tables
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(tbl))
                    .map(|(_, v)| v);
                if entry
                    .and_then(|e| e.owner.as_deref())
                    .is_none_or(str::is_empty)
                {
                    findings.push(format!("table '{tbl}' has no assigned data owner"));
                }
            }
            match format {
                MdJsonFormat::Md => {
                    print!("{}", build_pr_review_summary(&tables, &findings, &alerts));
                }
                MdJsonFormat::Json => {
                    let payload = json!({
                        "changed_tables": tables,
                        "findings": findings,
                        "consumer_alerts": alerts,
                    });
                    println!("{}", serde_json::to_string_pretty(&payload)?);
                }
            }
            Ok(())
        }
    }
}

pub fn run_team(command: TeamCommand) -> CliResult {
    match command {
        TeamCommand::Digest {
            project_dir,
            since,
            format,
        } => {
            let catalog = load_project_catalog(&project_dir)?;
            let gov = load_governance(&ProjectPaths::new(&project_dir).governance_path())
                .unwrap_or_default();
            let bundle = load_standards_bundle(&project_dir).unwrap_or_default();
            let readiness = compute_ai_readiness(
                &catalog,
                &gov,
                Some(&bundle.glossary),
                Some(&bundle.metrics),
            );
            let finops = compute_finops_attribution(&catalog, &gov, Some(&bundle.layers));
            match format {
                MdJsonFormat::Json => {
                    let payload = json!({
                        "since": since,
                        "ai_readiness": readiness,
                        "finops": finops,
                    });
                    println!("{}", serde_json::to_string_pretty(&payload)?);
                }
                MdJsonFormat::Md => {
                    let lines = [
                        format!("# dbcanon Team Digest ({since})"),
                        String::new(),
                        format!(
                            "- **Tables**: {} | **Columns**: {}",
                            catalog.tables.len(),
                            finops.total_columns
                        ),
                        format!(
                            "- **AI Readiness**: {} ({})",
                            readiness.score, readiness.grade
                        ),
                        format!(
                            "- **Wide tables**: {} | **Temp tables**: {}",
                            finops.wide_table_count, finops.temp_table_count
                        ),
                    ];
                    println!("{}", lines.join("\n"));
                }
            }
            Ok(())
        }
    }
}

fn load_catalog_from_path(path: &Path) -> Result<Catalog, Box<dyn std::error::Error>> {
    let raw = fs::read_to_string(path)?;
    if let Ok(snap) = serde_json::from_str::<ScanSnapshot>(&raw) {
        return Ok(snap.catalog);
    }
    let cat: Catalog = serde_json::from_str(&raw)?;
    Ok(cat)
}

pub fn run_snapshot(command: SnapshotCommand) -> CliResult {
    match command {
        SnapshotCommand::Diff {
            snap_a,
            snap_b,
            format,
        } => {
            let cat_a = load_catalog_from_path(&snap_a)?;
            let cat_b = load_catalog_from_path(&snap_b)?;
            let map_a: BTreeMap<String, BTreeSet<String>> = cat_a
                .tables
                .iter()
                .map(|t| {
                    (
                        t.name.clone(),
                        t.columns.iter().map(|c| c.name.clone()).collect(),
                    )
                })
                .collect();
            let map_b: BTreeMap<String, BTreeSet<String>> = cat_b
                .tables
                .iter()
                .map(|t| {
                    (
                        t.name.clone(),
                        t.columns.iter().map(|c| c.name.clone()).collect(),
                    )
                })
                .collect();

            let added_tables: Vec<String> = map_b
                .keys()
                .filter(|k| !map_a.contains_key(*k))
                .cloned()
                .collect();
            let removed_tables: Vec<String> = map_a
                .keys()
                .filter(|k| !map_b.contains_key(*k))
                .cloned()
                .collect();
            let mut modified_tables = BTreeMap::new();
            for (tbl, cols_b) in &map_b {
                if let Some(cols_a) = map_a.get(tbl) {
                    let added_cols: Vec<String> = cols_b.difference(cols_a).cloned().collect();
                    let removed_cols: Vec<String> = cols_a.difference(cols_b).cloned().collect();
                    if !added_cols.is_empty() || !removed_cols.is_empty() {
                        modified_tables.insert(
                            tbl.clone(),
                            json!({
                                "added_columns": added_cols,
                                "removed_columns": removed_cols,
                            }),
                        );
                    }
                }
            }

            match format {
                JsonMdFormat::Json => {
                    let payload = json!({
                        "added_tables": added_tables,
                        "removed_tables": removed_tables,
                        "modified_tables": modified_tables,
                    });
                    println!("{}", serde_json::to_string_pretty(&payload)?);
                }
                JsonMdFormat::Md => {
                    let mut lines = vec![
                        "# Snapshot Diff".to_string(),
                        String::new(),
                        format!("- **Added tables**: {}", added_tables.len()),
                        format!("- **Removed tables**: {}", removed_tables.len()),
                        format!("- **Modified tables**: {}", modified_tables.len()),
                    ];
                    for t in &added_tables {
                        lines.push(format!("  - + table `{t}`"));
                    }
                    for t in &removed_tables {
                        lines.push(format!("  - - table `{t}`"));
                    }
                    for (t, v) in &modified_tables {
                        lines.push(format!("  - ~ table `{t}`: {v}"));
                    }
                    println!("{}", lines.join("\n"));
                }
            }
            Ok(())
        }
    }
}

pub fn run_lineage_backfill_plan(
    project_dir: &Path,
    table: &str,
    format: JsonMdFormat,
) -> CliResult {
    let edges = load_project_lineage_edges(project_dir);
    let plan = plan_backfill_dag(&edges, table);
    match format {
        JsonMdFormat::Json => {
            println!("{}", serde_json::to_string_pretty(&plan)?);
        }
        JsonMdFormat::Md => {
            let mut lines = vec![
                format!("# Backfill DAG Plan: `{}`", plan.root_table),
                String::new(),
            ];
            for (idx, wave) in plan.waves.iter().enumerate() {
                lines.push(format!("- Wave {}: {}", idx + 1, wave.join(", ")));
            }
            if !plan.cycle_nodes.is_empty() {
                lines.push(format!(
                    "- Cycles detected: {}",
                    plan.cycle_nodes.join(", ")
                ));
            }
            println!("{}", lines.join("\n"));
        }
    }
    Ok(())
}

pub fn run_standard_verify_sql(
    sql_file: &Path,
    project_dir: &Path,
    format: TextJsonFormat,
) -> CliResult {
    let sql = fs::read_to_string(sql_file)?;
    let bundle = load_standards_bundle(project_dir).unwrap_or_default();
    let findings = verify_sql_metric_alignment(&sql, &bundle.metrics);
    match format {
        TextJsonFormat::Json => {
            println!("{}", serde_json::to_string_pretty(&findings)?);
        }
        TextJsonFormat::Text => {
            if findings.is_empty() {
                println!("verify-sql: aligned (0 findings)");
            } else {
                println!("verify-sql: {} finding(s)", findings.len());
                for f in &findings {
                    println!("  [{}] {}: {}", f.severity, f.metric_id, f.message);
                }
            }
        }
    }
    Ok(())
}

pub fn run_standard_mine(project_dir: &Path, format: YamlJsonFormat) -> CliResult {
    let catalog = load_project_catalog(project_dir)?;
    let draft = mine_standards_from_catalog(&catalog);
    match format {
        YamlJsonFormat::Json => println!("{}", serde_json::to_string_pretty(&draft)?),
        YamlJsonFormat::Yaml => print!("{}", serde_yaml::to_string(&draft)?),
    }
    Ok(())
}

pub fn run_policy_split_per_table(project_dir: &Path, out_dir: &Path) -> CliResult {
    let gov = load_governance(&ProjectPaths::new(project_dir).governance_path())?;
    let files = split_governance_per_table(&gov);
    fs::create_dir_all(out_dir)?;
    for (name, content) in &files {
        fs::write(out_dir.join(name), content)?;
    }
    println!(
        "wrote {} per-table governance files to {}",
        files.len(),
        out_dir.display()
    );
    Ok(())
}
