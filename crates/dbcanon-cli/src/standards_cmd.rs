//! CLI commands for data standards, dimensional modeling, warehouse audit, code owners, and CI templates.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use clap::{Subcommand, ValueEnum};
use dbcanon_core::annotations::load_annotations_if_present;
use dbcanon_core::governance::load_governance;
use dbcanon_core::modeling::check_models_for_driver;
use dbcanon_core::project::{ProjectMeta, ProjectPaths};
use dbcanon_core::standards::{
    init_standards_pack, lint_standards, load_standards_bundle, validate_standards_cross_refs,
    CODESETS_FILE, DBCANON_DIR, GLOSSARY_FILE, LAYERS_FILE, METRICS_FILE, OWNERS_FILE,
    RELATIONS_FILE,
};
use dbcanon_core::warehouse::{audit_warehouse, default_layers_document, render_codeowners};
use dbcanon_export::model_export::{
    render_dbml, render_mermaid_er_diagram, render_standards_handbook_html,
    render_standards_handbook_markdown,
};
use dbcanon_types::governance::GovernanceDocument;
use dbcanon_types::standards::{
    ModelCheckReport, StandardLintFinding, StandardLintReport, StandardsBundle,
    WarehouseAuditReport,
};
use dbcanon_types::{Catalog, DriverKind, ScanSnapshot};
use serde_json::{json, Value};

use crate::connection_args::{registered_driver_factories, ScanConnectionArgs};
use crate::lineage_cmd::load_project_lineage_graphs;
use crate::CliResult;

pub const RULE_STANDARDS_CROSS_REF: &str = "standards_cross_ref";

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum LintOutputFormat {
    Table,
    Json,
    Sarif,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum HandbookFormat {
    Md,
    Html,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ModelExportFormat {
    Dbml,
    Mermaid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum WarehouseAuditFormat {
    Table,
    Json,
    Md,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CodeownersSplitMode {
    Domain,
    Layer,
    Table,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CiProvider {
    Github,
    Gitlab,
}

#[derive(Debug, Subcommand)]
pub enum StandardCommand {
    #[command(about = "Initialize starter .dbcanon/*.yaml standards contracts.")]
    Init {
        #[arg(
            long,
            value_name = "PACK",
            help = "Pack name: warehouse, finance, ecommerce, or saas."
        )]
        pack: String,
        #[arg(
            long,
            default_value = ".",
            value_name = "DIR",
            help = "Project directory."
        )]
        dir: PathBuf,
    },
    #[command(
        about = "Lint a catalog snapshot (or live read-only database) against .dbcanon/*.yaml standards."
    )]
    Lint {
        #[arg(
            long,
            default_value = ".",
            value_name = "DIR",
            help = "Project directory containing .dbcanon/ and optional snapshot.json."
        )]
        dir: PathBuf,
        #[arg(long, value_enum, default_value_t = LintOutputFormat::Table, help = "Output format.")]
        format: LintOutputFormat,
        #[arg(long, help = "Exit non-zero if error-level findings exist.")]
        strict: bool,
        #[arg(
            long,
            value_name = "URL",
            help = "Optional database connection URL for live read-only scan."
        )]
        url: Option<String>,
        #[arg(
            long,
            value_name = "DRIVER",
            help = "Optional database driver for live read-only scan."
        )]
        driver: Option<String>,
        #[arg(
            long,
            value_name = "DATABASE",
            help = "Optional database name or local SQLite path."
        )]
        database: Option<String>,
        #[arg(long, value_name = "HOST", help = "Optional remote database host.")]
        host: Option<String>,
        #[arg(long, value_name = "PORT", help = "Optional remote database port.")]
        port: Option<u16>,
        #[arg(long, value_name = "USER", help = "Optional remote database username.")]
        username: Option<String>,
        #[arg(long, value_name = "NAME", help = "Optional connection display name.")]
        name: Option<String>,
    },
    #[command(about = "Render a data standards handbook in Markdown or standalone HTML.")]
    Handbook {
        #[arg(
            long,
            default_value = ".",
            value_name = "DIR",
            help = "Project directory."
        )]
        dir: PathBuf,
        #[arg(long, value_enum, default_value_t = HandbookFormat::Md, help = "Output format.")]
        format: HandbookFormat,
        #[arg(long, value_name = "PATH", help = "Optional output file path.")]
        out: Option<PathBuf>,
    },
    #[command(about = "Verify a SQL file against governed metric definitions.")]
    VerifySql {
        #[arg(value_name = "SQL_FILE")]
        sql_file: PathBuf,
        #[arg(long, default_value = ".", value_name = "DIR")]
        project_dir: PathBuf,
        #[arg(long, value_enum, default_value_t = crate::enterprise_cmd::TextJsonFormat::Text)]
        format: crate::enterprise_cmd::TextJsonFormat,
    },
    #[command(about = "Mine draft word roots and enum standards from the catalog snapshot.")]
    Mine {
        #[arg(long, default_value = ".", value_name = "DIR")]
        project_dir: PathBuf,
        #[arg(long, value_enum, default_value_t = crate::enterprise_cmd::YamlJsonFormat::Yaml)]
        format: crate::enterprise_cmd::YamlJsonFormat,
    },
    #[command(about = "Compile a governed metric definition from .dbcanon/metrics.yaml into SQL.")]
    CompileMetric {
        #[arg(long, default_value = ".", value_name = "DIR")]
        project_dir: PathBuf,
        #[arg(long, value_name = "NAME")]
        metric: String,
        #[arg(long, value_name = "A,B")]
        dimensions: Option<String>,
        #[arg(long, value_name = "DATE")]
        date_from: Option<String>,
        #[arg(long, value_name = "DATE")]
        date_to: Option<String>,
        #[arg(long, value_name = "COL")]
        time_column: Option<String>,
        #[arg(long = "where", value_name = "EXPR")]
        where_clauses: Vec<String>,
        #[arg(long, value_name = "N")]
        limit: Option<usize>,
        #[arg(long, value_name = "DIALECT")]
        dialect: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum ModelCommand {
    #[command(
        about = "Check dimensional modeling roles, inferred relations, and engine-specific anti-patterns."
    )]
    Check {
        #[arg(
            long,
            default_value = ".",
            value_name = "DIR",
            help = "Project directory."
        )]
        dir: PathBuf,
        #[arg(long, value_enum, default_value_t = LintOutputFormat::Table, help = "Output format.")]
        format: LintOutputFormat,
        #[arg(long, help = "Exit non-zero if error-level findings exist.")]
        strict: bool,
    },
    #[command(about = "Export catalog and confirmed relations as DBML or Mermaid ER diagram.")]
    Export {
        #[arg(
            long,
            default_value = ".",
            value_name = "DIR",
            help = "Project directory."
        )]
        dir: PathBuf,
        #[arg(long, value_enum, help = "Export format: dbml or mermaid.")]
        format: ModelExportFormat,
        #[arg(
            long,
            value_name = "CODE",
            help = "Optional warehouse layer prefix/code filter."
        )]
        layer: Option<String>,
        #[arg(
            long,
            value_name = "CODE",
            help = "Optional subject domain prefix/code filter."
        )]
        domain: Option<String>,
        #[arg(long, value_name = "PATH", help = "Optional output file path.")]
        out: Option<PathBuf>,
    },
    #[command(about = "Lint a SQL DDL draft for security risks and column lineage.")]
    LintDdl {
        #[arg(value_name = "SQL_FILE")]
        sql_file: PathBuf,
        #[arg(long, value_name = "DIR")]
        project_dir: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = crate::active_cmd::ActiveTextJsonFormat::Text)]
        format: crate::active_cmd::ActiveTextJsonFormat,
    },
}

#[derive(Debug, Subcommand)]
pub enum WarehouseCommand {
    #[command(
        about = "Audit warehouse layering, reverse dependencies, cycles, orphans, naming templates, and bus matrix."
    )]
    Audit {
        #[arg(
            long,
            default_value = ".",
            value_name = "DIR",
            help = "Project directory."
        )]
        dir: PathBuf,
        #[arg(long, value_enum, default_value_t = WarehouseAuditFormat::Table, help = "Output format.")]
        format: WarehouseAuditFormat,
        #[arg(long, value_name = "PATH", help = "Optional output file path.")]
        out: Option<PathBuf>,
    },
    #[command(about = "Report bloat tables and shadow copy groups in the catalog.")]
    BloatReport {
        #[arg(long, default_value = ".", value_name = "DIR")]
        project_dir: PathBuf,
        #[arg(long, value_enum, default_value_t = crate::active_cmd::BloatOutputFormat::Md)]
        format: crate::active_cmd::BloatOutputFormat,
    },
}

#[derive(Debug, Subcommand)]
pub enum OwnersCommand {
    #[command(
        about = "Generate a CODEOWNERS file from .dbcanon/owners.yaml, layers.yaml, and governance.yaml."
    )]
    SyncCodeowners {
        #[arg(
            long,
            default_value = ".",
            value_name = "DIR",
            help = "Project directory."
        )]
        dir: PathBuf,
        #[arg(
            long,
            default_value = ".github/CODEOWNERS",
            value_name = "PATH",
            help = "Destination CODEOWNERS file."
        )]
        out: PathBuf,
        #[arg(long, value_enum, default_value_t = CodeownersSplitMode::Domain, help = "Ownership mapping granularity.")]
        split_mode: CodeownersSplitMode,
    },
    #[command(about = "Plan ownership handover from one owner to another.")]
    Handover {
        #[arg(long, default_value = ".", value_name = "DIR")]
        project_dir: PathBuf,
        #[arg(long, value_name = "OWNER")]
        from: String,
        #[arg(long, value_name = "OWNER")]
        to: String,
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum CiCommand {
    #[command(about = "Generate a GitHub Actions or GitLab CI governance pipeline template.")]
    Init {
        #[arg(long, value_enum, help = "CI provider: github or gitlab.")]
        provider: CiProvider,
        #[arg(long, value_name = "PATH", help = "Optional output YAML path.")]
        out: Option<PathBuf>,
        #[arg(long, help = "Overwrite existing output file.")]
        force: bool,
    },
}

pub fn has_standards_files(root: &Path) -> bool {
    let dir = root.join(DBCANON_DIR);
    if !dir.is_dir() {
        return false;
    }
    [
        GLOSSARY_FILE,
        CODESETS_FILE,
        METRICS_FILE,
        LAYERS_FILE,
        RELATIONS_FILE,
        OWNERS_FILE,
    ]
    .iter()
    .any(|file| dir.join(file).is_file())
}

pub fn load_annotations_map(root: &Path) -> BTreeMap<(String, String), String> {
    let paths = ProjectPaths::new(root);
    let mut map = BTreeMap::new();
    if let Ok(entries) = load_annotations_if_present(&paths.annotations_path()) {
        for entry in entries {
            if let (Some(col), Some(comment)) = (entry.column, entry.comment) {
                let trimmed = comment.trim();
                if !trimmed.is_empty() {
                    map.insert((entry.table, col), trimmed.to_string());
                }
            }
        }
    }
    map
}

pub fn collect_lineage_edges(root: &Path) -> Vec<(String, String)> {
    let graphs = match load_project_lineage_graphs(root) {
        Ok(graphs) => graphs,
        Err(_) => return Vec::new(),
    };
    let mut edges = BTreeSet::new();
    for graph in graphs {
        let node_names: BTreeMap<&str, &str> = graph
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.name.as_str()))
            .collect();
        for edge in &graph.edges {
            if let (Some(src), Some(dst)) = (
                node_names.get(edge.source_node_id.as_str()),
                node_names.get(edge.target_node_id.as_str()),
            ) {
                edges.insert(((*src).to_string(), (*dst).to_string()));
            }
        }
    }
    edges.into_iter().collect()
}

pub fn load_project_driver(root: &Path) -> Option<DriverKind> {
    let meta_path = ProjectPaths::new(root).meta_path();
    let raw = fs::read_to_string(meta_path).ok()?;
    let meta: ProjectMeta = serde_json::from_str(&raw).ok()?;
    Some(meta.db_type)
}

fn has_connection_args(
    url: &Option<String>,
    driver: &Option<String>,
    database: &Option<String>,
    host: &Option<String>,
) -> bool {
    url.as_deref().is_some_and(|s| !s.trim().is_empty())
        || driver.as_deref().is_some_and(|s| !s.trim().is_empty())
        || database.as_deref().is_some_and(|s| !s.trim().is_empty())
        || host.as_deref().is_some_and(|s| !s.trim().is_empty())
}

fn load_snapshot_for_dir(dir: &Path) -> Result<ScanSnapshot, Box<dyn std::error::Error>> {
    let paths = ProjectPaths::new(dir);
    if paths.has_snapshot() {
        return Ok(paths.annotated_snapshot()?);
    }
    Err(format!(
        "no snapshot found in {}; pass --url <URL> or run `dbcanon scan --project-dir {}`",
        dir.display(),
        dir.display()
    )
    .into())
}

fn load_catalog_optional(dir: &Path) -> Result<Catalog, Box<dyn std::error::Error>> {
    let paths = ProjectPaths::new(dir);
    if paths.has_snapshot() {
        Ok(paths.annotated_snapshot()?.catalog)
    } else {
        Ok(Catalog::default())
    }
}

fn write_or_print(out: Option<&Path>, content: &str) -> CliResult {
    if let Some(path) = out {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(path, content)?;
        println!("wrote {}", path.display());
    } else {
        print!("{content}");
        if !content.ends_with('\n') {
            println!();
        }
    }
    Ok(())
}

fn sarif_level(severity: &str) -> &'static str {
    match severity.trim().to_ascii_lowercase().as_str() {
        "error" | "high" | "critical" => "error",
        "warning" | "warn" | "medium" => "warning",
        _ => "note",
    }
}

pub fn render_findings_sarif(
    tool_name: &str,
    rule_prefix: &str,
    findings: &[(String, String, String, String, String)],
) -> Value {
    let mut rule_map: BTreeMap<String, &'static str> = BTreeMap::new();
    for (severity, rule_code, _, _, _) in findings {
        rule_map
            .entry(rule_code.clone())
            .or_insert_with(|| sarif_level(severity));
    }
    let rules: Vec<Value> = rule_map
        .into_iter()
        .map(|(rule_code, level)| {
            json!({
                "id": format!("dbcanon/{rule_prefix}/{rule_code}"),
                "name": rule_code,
                "shortDescription": {
                    "text": format!("dbcanon {rule_prefix} rule: {rule_code}")
                },
                "defaultConfiguration": {
                    "level": level
                }
            })
        })
        .collect();
    let results: Vec<Value> = findings
        .iter()
        .map(|(severity, rule_code, table, column, message)| {
            let target = if column.is_empty() {
                table.clone()
            } else {
                format!("{table}.{column}")
            };
            json!({
                "ruleId": format!("dbcanon/{rule_prefix}/{rule_code}"),
                "level": sarif_level(severity),
                "message": {
                    "text": if target.is_empty() {
                        message.clone()
                    } else {
                        format!("[{target}] {message}")
                    }
                },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": {
                            "uri": ".dbcanon/"
                        }
                    }
                }]
            })
        })
        .collect();
    json!({
        "$schema": "https://raw.githubusercontent.com/oasis-tcs/sarif-spec/master/Schemata/sarif-schema-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": tool_name,
                    "informationUri": "https://github.com/dbcanon/dbcanon",
                    "rules": rules
                }
            },
            "results": results
        }]
    })
}

pub fn render_lint_table(report: &StandardLintReport) -> String {
    let mut lines = vec![
        format!(
            "Standard lint: root_compliance={:.1}% codeset_match={:.1}% metric_valid={:.1}% field_score={:.1}% findings={}",
            report.root_compliance_pct,
            report.codeset_match_pct,
            report.metric_valid_pct,
            report.field_score_pct,
            report.findings.len()
        ),
    ];
    for finding in &report.findings {
        let target = if finding.column.is_empty() {
            finding.table.clone()
        } else {
            format!("{}.{}", finding.table, finding.column)
        };
        lines.push(format!(
            "  [{}] {} ({}) {}",
            finding.severity.to_ascii_uppercase(),
            finding.rule_code,
            target,
            finding.message
        ));
    }
    lines.push(String::new());
    lines.join("\n")
}

pub fn render_model_check_table(report: &ModelCheckReport) -> String {
    let mut lines = vec![format!(
        "Model check: health_score={:.1}% tables={} inferred_relations={} findings={}",
        report.health_score_pct,
        report.roles.len(),
        report.inferred_relations.len(),
        report.findings.len()
    )];
    for finding in &report.findings {
        let target = match &finding.column {
            Some(col) if !col.is_empty() => format!("{}.{}", finding.table, col),
            _ => finding.table.clone(),
        };
        lines.push(format!(
            "  [{}] {} ({}) {}",
            finding.severity.to_ascii_uppercase(),
            finding.rule_code,
            target,
            finding.message
        ));
    }
    lines.push(String::new());
    lines.join("\n")
}

pub fn render_warehouse_audit_table(report: &WarehouseAuditReport) -> String {
    let mut lines = vec![format!(
        "Warehouse audit: layers={} violations={} cycles={} orphans={} unlayered={} max_hop={} hop_risk={}",
        report.layer_health.len(),
        report.layer_violations.len(),
        report.cycle_paths.len(),
        report.orphan_tables.len(),
        report.unlayered_tables.len(),
        report.max_hop_depth,
        report.hop_depth_risk
    )];
    if !report.layer_health.is_empty() {
        lines.push("Layer health:".to_string());
        for row in &report.layer_health {
            lines.push(format!(
                "  {:<8} tables={} cols={} comment_rate={:.1}% violations={}",
                row.layer,
                row.table_count,
                row.column_count,
                row.comment_rate_pct,
                row.violation_count
            ));
        }
    }
    for v in &report.layer_violations {
        lines.push(format!("  [VIOLATION] {v}"));
    }
    for cycle in &report.cycle_paths {
        lines.push(format!("  [CYCLE] {}", cycle.join(" -> ")));
    }
    for issue in &report.naming_issues {
        lines.push(format!(
            "  [NAMING] {} ({}) {}",
            issue.rule_code, issue.table, issue.message
        ));
    }
    lines.push(String::new());
    lines.join("\n")
}

pub fn render_warehouse_audit_markdown(report: &WarehouseAuditReport) -> String {
    let mut lines = vec![
        "# Warehouse Architecture Audit".to_string(),
        String::new(),
        format!(
            "- **Layer violations**: {} | **Cycles**: {} | **Orphans**: {} | **Unlayered**: {} | **Max hop**: {}{}",
            report.layer_violations.len(),
            report.cycle_paths.len(),
            report.orphan_tables.len(),
            report.unlayered_tables.len(),
            report.max_hop_depth,
            if report.hop_depth_risk { " (risk)" } else { "" }
        ),
        String::new(),
    ];
    if !report.layer_health.is_empty() {
        lines.push("## Layer Health".to_string());
        lines.push(String::new());
        lines.push("| Layer | Tables | Columns | Comment Rate | Violations |".to_string());
        lines.push("| --- | ---: | ---: | ---: | ---: |".to_string());
        for row in &report.layer_health {
            lines.push(format!(
                "| {} | {} | {} | {:.1}% | {} |",
                row.layer,
                row.table_count,
                row.column_count,
                row.comment_rate_pct,
                row.violation_count
            ));
        }
        lines.push(String::new());
    }
    if !report.layer_violations.is_empty() {
        lines.push("## Layer Violations".to_string());
        lines.push(String::new());
        for v in &report.layer_violations {
            lines.push(format!("- {v}"));
        }
        lines.push(String::new());
    }
    if !report.cycle_paths.is_empty() {
        lines.push("## Cycles".to_string());
        lines.push(String::new());
        for cycle in &report.cycle_paths {
            lines.push(format!("- {}", cycle.join(" -> ")));
        }
        lines.push(String::new());
    }
    if !report.orphan_tables.is_empty() {
        lines.push("## Orphan Tables".to_string());
        lines.push(String::new());
        for t in &report.orphan_tables {
            lines.push(format!("- `{t}`"));
        }
        lines.push(String::new());
    }
    if !report.bus_matrix.is_empty() {
        lines.push("## Bus Matrix".to_string());
        lines.push(String::new());
        lines.push("| Fact / Process | Dimension | Linked | Via |".to_string());
        lines.push("| --- | --- | --- | --- |".to_string());
        for cell in &report.bus_matrix {
            lines.push(format!(
                "| {} | {} | {} | {} |",
                cell.process_or_fact,
                cell.dimension,
                if cell.linked { "yes" } else { "no" },
                cell.via_column.as_deref().unwrap_or("-")
            ));
        }
        lines.push(String::new());
    }
    lines.join("\n")
}

pub fn build_codeowners_content(
    bundle: &StandardsBundle,
    governance: &GovernanceDocument,
    split_mode: CodeownersSplitMode,
) -> String {
    let default_layers = default_layers_document();
    let layers = if bundle.layers.layers.is_empty() {
        &default_layers
    } else {
        &bundle.layers
    };
    let group_handles: BTreeMap<String, Vec<String>> = bundle
        .owners
        .groups
        .iter()
        .map(|g| (g.id.to_ascii_lowercase(), g.handles.clone()))
        .collect();
    match split_mode {
        CodeownersSplitMode::Domain => render_codeowners(&bundle.owners, layers, true),
        CodeownersSplitMode::Layer => {
            let mut out = vec![
                "# Generated by dbcanon (split-mode: layer)".to_string(),
                String::new(),
            ];
            let default_handles = bundle
                .owners
                .groups
                .first()
                .map(|g| g.handles.join(" "))
                .unwrap_or_default();
            if !default_handles.is_empty() {
                out.push(format!(".dbcanon/ {default_handles}"));
            }
            for layer in &layers.layers {
                let handles = if !default_handles.is_empty() {
                    default_handles.clone()
                } else {
                    continue;
                };
                for prefix in &layer.prefixes {
                    out.push(format!(".dbcanon/governance/{prefix}*.yaml {handles}"));
                }
            }
            out.push(String::new());
            out.join("\n")
        }
        CodeownersSplitMode::Table => {
            let mut out = vec![
                "# Generated by dbcanon (split-mode: table)".to_string(),
                String::new(),
            ];
            if let Some(first_group) = bundle.owners.groups.first() {
                if !first_group.handles.is_empty() {
                    out.push(format!(".dbcanon/ {}", first_group.handles.join(" ")));
                }
            }
            let mut wrote_table = false;
            for (table_name, table_gov) in &governance.tables {
                if let Some(owner) = table_gov
                    .owner
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    let handle = group_handles
                        .get(&owner.to_ascii_lowercase())
                        .filter(|h| !h.is_empty())
                        .map(|h| h.join(" "))
                        .unwrap_or_else(|| {
                            if owner.starts_with('@') {
                                owner.to_string()
                            } else {
                                format!("@{owner}")
                            }
                        });
                    out.push(format!(".dbcanon/governance/{table_name}.yaml {handle}"));
                    wrote_table = true;
                }
            }
            if !wrote_table {
                out.push(render_codeowners(&bundle.owners, layers, false));
            } else {
                out.push(String::new());
            }
            out.join("\n")
        }
    }
}

pub fn render_ci_template(provider: CiProvider) -> &'static str {
    match provider {
        CiProvider::Github => {
            "name: dbcanon governance\n\
on:\n\
  pull_request:\n\
  push:\n\
    branches:\n\
      - main\n\
permissions:\n\
  contents: read\n\
  security-events: write\n\
jobs:\n\
  governance:\n\
    runs-on: ubuntu-latest\n\
    steps:\n\
      - uses: actions/checkout@v4\n\
      - name: Policy audit\n\
        run: dbcanon policy audit . --strict\n\
      - name: Standards lint\n\
        run: dbcanon standard lint --dir . --format sarif --strict > dbcanon-standards.sarif\n\
      - name: Model check\n\
        run: dbcanon model check --dir . --format sarif --strict > dbcanon-models.sarif\n\
      - name: Governance gate\n\
        run: dbcanon gate . --sarif dbcanon-gate.sarif --markdown\n\
      - name: Upload SARIF report\n\
        if: always()\n\
        uses: github/codeql-action/upload-sarif@v3\n\
        with:\n\
          sarif_file: dbcanon-gate.sarif\n"
        }
        CiProvider::Gitlab => {
            "stages:\n\
  - governance\n\
dbcanon_governance:\n\
  stage: governance\n\
  script:\n\
    - dbcanon policy audit . --strict\n\
    - dbcanon standard lint --dir . --format sarif --strict > dbcanon-standards.sarif\n\
    - dbcanon model check --dir . --format sarif --strict > dbcanon-models.sarif\n\
    - dbcanon gate . --sarif dbcanon-gate.sarif --markdown\n\
  artifacts:\n\
    when: always\n\
    paths:\n\
      - dbcanon-standards.sarif\n\
      - dbcanon-models.sarif\n\
      - dbcanon-gate.sarif\n"
        }
    }
}

pub fn run_standard(runtime: &tokio::runtime::Runtime, command: StandardCommand) -> CliResult {
    match command {
        StandardCommand::Init { pack, dir } => {
            let paths = init_standards_pack(&dir, &pack)?;
            println!(
                "initialized '{}' standards pack ({} files) in {}",
                pack.trim(),
                paths.len(),
                dir.join(DBCANON_DIR).display()
            );
            for path in paths {
                println!("  {}", path.display());
            }
            Ok(())
        }
        StandardCommand::Lint {
            dir,
            format,
            strict,
            url,
            driver,
            database,
            host,
            port,
            username,
            name,
        } => {
            let (catalog, annotations) = if has_connection_args(&url, &driver, &database, &host) {
                let (target, password) = ScanConnectionArgs {
                    url,
                    driver,
                    project: None,
                    database,
                    host,
                    port,
                    username,
                    name,
                }
                .into_target_and_password()?;
                let factories = registered_driver_factories();
                let snapshot =
                    runtime.block_on(dbcanon_core::scan::scan_metadata_snapshot_with_password(
                        &target,
                        password.as_deref(),
                        &factories,
                    ))?;
                (snapshot.catalog, BTreeMap::new())
            } else {
                let snapshot = load_snapshot_for_dir(&dir)?;
                let annotations = load_annotations_map(&dir);
                (snapshot.catalog, annotations)
            };
            let bundle = load_standards_bundle(&dir)?;
            let ann_opt = if annotations.is_empty() {
                None
            } else {
                Some(&annotations)
            };
            let mut report = lint_standards(&catalog, ann_opt, &bundle);
            for issue in validate_standards_cross_refs(&bundle) {
                *report
                    .by_rule
                    .entry(RULE_STANDARDS_CROSS_REF.to_string())
                    .or_insert(0) += 1;
                report.findings.push(StandardLintFinding {
                    severity: "error".to_string(),
                    rule_code: RULE_STANDARDS_CROSS_REF.to_string(),
                    table: DBCANON_DIR.to_string(),
                    column: String::new(),
                    message: issue,
                    suggestion: None,
                });
            }
            let has_error = report
                .findings
                .iter()
                .any(|f| f.severity.eq_ignore_ascii_case("error"));
            match format {
                LintOutputFormat::Table => print!("{}", render_lint_table(&report)),
                LintOutputFormat::Json => println!("{}", serde_json::to_string_pretty(&report)?),
                LintOutputFormat::Sarif => {
                    let rows: Vec<(String, String, String, String, String)> = report
                        .findings
                        .iter()
                        .map(|f| {
                            (
                                f.severity.clone(),
                                f.rule_code.clone(),
                                f.table.clone(),
                                f.column.clone(),
                                f.message.clone(),
                            )
                        })
                        .collect();
                    let sarif = render_findings_sarif("dbcanon-standards", "standard", &rows);
                    println!("{}", serde_json::to_string_pretty(&sarif)?);
                }
            }
            if strict && has_error {
                return Err("standard lint failed with error-level findings".into());
            }
            Ok(())
        }
        StandardCommand::VerifySql {
            sql_file,
            project_dir,
            format,
        } => crate::enterprise_cmd::run_standard_verify_sql(&sql_file, &project_dir, format),
        StandardCommand::Mine {
            project_dir,
            format,
        } => crate::enterprise_cmd::run_standard_mine(&project_dir, format),
        StandardCommand::CompileMetric {
            project_dir,
            metric,
            dimensions,
            date_from,
            date_to,
            time_column,
            where_clauses,
            limit,
            dialect,
        } => crate::v0135_cmd::run_standard_compile_metric(
            &project_dir,
            metric,
            dimensions,
            date_from,
            date_to,
            time_column,
            where_clauses,
            limit,
            dialect,
        ),
        StandardCommand::Handbook { dir, format, out } => {
            let catalog = load_catalog_optional(&dir)?;
            let annotations = load_annotations_map(&dir);
            let bundle = load_standards_bundle(&dir)?;
            let ann_opt = if annotations.is_empty() {
                None
            } else {
                Some(&annotations)
            };
            let lint_report = lint_standards(&catalog, ann_opt, &bundle);
            let rendered = match format {
                HandbookFormat::Md => {
                    render_standards_handbook_markdown(&catalog, &bundle, &lint_report)
                }
                HandbookFormat::Html => {
                    render_standards_handbook_html(&catalog, &bundle, &lint_report)
                }
            };
            write_or_print(out.as_deref(), &rendered)
        }
    }
}

pub fn run_model(command: ModelCommand) -> CliResult {
    match command {
        ModelCommand::Check {
            dir,
            format,
            strict,
        } => {
            let snapshot = load_snapshot_for_dir(&dir)?;
            let bundle = load_standards_bundle(&dir)?;
            let driver = load_project_driver(&dir);
            let report = check_models_for_driver(&snapshot.catalog, &bundle, driver);
            let has_error = report
                .findings
                .iter()
                .any(|f| f.severity.eq_ignore_ascii_case("error"));
            match format {
                LintOutputFormat::Table => print!("{}", render_model_check_table(&report)),
                LintOutputFormat::Json => println!("{}", serde_json::to_string_pretty(&report)?),
                LintOutputFormat::Sarif => {
                    let rows: Vec<(String, String, String, String, String)> = report
                        .findings
                        .iter()
                        .map(|f| {
                            (
                                f.severity.clone(),
                                f.rule_code.clone(),
                                f.table.clone(),
                                f.column.clone().unwrap_or_default(),
                                f.message.clone(),
                            )
                        })
                        .collect();
                    let sarif = render_findings_sarif("dbcanon-model", "model", &rows);
                    println!("{}", serde_json::to_string_pretty(&sarif)?);
                }
            }
            if strict && has_error {
                return Err("model check failed with error-level findings".into());
            }
            Ok(())
        }
        ModelCommand::Export {
            dir,
            format,
            layer,
            domain,
            out,
        } => {
            let snapshot = load_snapshot_for_dir(&dir)?;
            let bundle = load_standards_bundle(&dir)?;
            let rendered = match format {
                ModelExportFormat::Dbml => render_dbml(
                    &snapshot.catalog,
                    &bundle.relations,
                    layer.as_deref(),
                    domain.as_deref(),
                ),
                ModelExportFormat::Mermaid => render_mermaid_er_diagram(
                    &snapshot.catalog,
                    &bundle.relations,
                    layer.as_deref(),
                    domain.as_deref(),
                ),
            };
            write_or_print(out.as_deref(), &rendered)
        }
        ModelCommand::LintDdl {
            sql_file,
            project_dir,
            format,
        } => crate::active_cmd::run_model_lint_ddl(&sql_file, project_dir.as_deref(), format),
    }
}

pub fn run_warehouse(command: WarehouseCommand) -> CliResult {
    match command {
        WarehouseCommand::Audit { dir, format, out } => {
            let snapshot = load_snapshot_for_dir(&dir)?;
            let lineage_edges = collect_lineage_edges(&dir);
            let bundle = load_standards_bundle(&dir)?;
            let paths = ProjectPaths::new(&dir);
            let governance = load_governance(&paths.governance_path())?;
            let annotations = load_annotations_map(&dir);
            let ann_opt = if annotations.is_empty() {
                None
            } else {
                Some(&annotations)
            };
            let report = audit_warehouse(
                &snapshot.catalog,
                &lineage_edges,
                &bundle,
                &governance,
                ann_opt,
            );
            let rendered = match format {
                WarehouseAuditFormat::Table => render_warehouse_audit_table(&report),
                WarehouseAuditFormat::Json => serde_json::to_string_pretty(&report)?,
                WarehouseAuditFormat::Md => render_warehouse_audit_markdown(&report),
            };
            write_or_print(out.as_deref(), &rendered)
        }
        WarehouseCommand::BloatReport {
            project_dir,
            format,
        } => crate::active_cmd::run_warehouse_bloat_report(&project_dir, format),
    }
}

pub fn run_owners(command: OwnersCommand) -> CliResult {
    match command {
        OwnersCommand::SyncCodeowners {
            dir,
            out,
            split_mode,
        } => {
            let bundle = load_standards_bundle(&dir)?;
            let paths = ProjectPaths::new(&dir);
            let governance = load_governance(&paths.governance_path()).unwrap_or_default();
            let content = build_codeowners_content(&bundle, &governance, split_mode);
            if let Some(parent) = out.parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent)?;
                }
            }
            fs::write(&out, &content)?;
            println!("wrote CODEOWNERS to {}", out.display());
            Ok(())
        }
        OwnersCommand::Handover {
            project_dir,
            from,
            to,
            dry_run,
        } => crate::active_cmd::run_owners_handover(&project_dir, &from, &to, dry_run),
    }
}

pub fn run_ci(command: CiCommand) -> CliResult {
    match command {
        CiCommand::Init {
            provider,
            out,
            force,
        } => {
            let dest = out.unwrap_or_else(|| match provider {
                CiProvider::Github => PathBuf::from(".github/workflows/dbcanon-governance.yml"),
                CiProvider::Gitlab => PathBuf::from(".gitlab-ci.dbcanon.yml"),
            });
            if dest.exists() && !force {
                return Err(format!(
                    "destination already exists: {} (pass --force to overwrite)",
                    dest.display()
                )
                .into());
            }
            if let Some(parent) = dest.parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent)?;
                }
            }
            fs::write(&dest, render_ci_template(provider))?;
            println!("wrote CI template to {}", dest.display());
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::governance::TableGovernance;
    use dbcanon_types::standards::OwnerGroup;
    use dbcanon_types::{ColumnMeta, ForeignKeys, TableMeta};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dbcanon-cli-standards-{label}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_snapshot() -> ScanSnapshot {
        ScanSnapshot {
            catalog: Catalog {
                tables: vec![
                    TableMeta {
                        name: "ods_ord_order_di".to_string(),
                        kind: "table".to_string(),
                        comment: Some("Orders".to_string()),
                        columns: vec![
                            ColumnMeta {
                                name: "order_id".to_string(),
                                data_type: "bigint".to_string(),
                                nullable: false,
                                comment: Some("Order ID".to_string()),
                                primary_key: true,
                                unique: true,
                                comment_source: None,
                            },
                            ColumnMeta {
                                name: "usr_amt".to_string(),
                                data_type: "decimal(10,2)".to_string(),
                                nullable: true,
                                comment: None,
                                primary_key: false,
                                unique: false,
                                comment_source: None,
                            },
                        ],
                    },
                    TableMeta {
                        name: "dim_user_df".to_string(),
                        kind: "table".to_string(),
                        comment: Some("User dim".to_string()),
                        columns: vec![ColumnMeta {
                            name: "user_id".to_string(),
                            data_type: "bigint".to_string(),
                            nullable: false,
                            comment: Some("User ID".to_string()),
                            primary_key: true,
                            unique: true,
                            comment_source: None,
                        }],
                    },
                ],
                foreign_keys: ForeignKeys::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        }
    }

    #[test]
    fn sarif_output_follows_2_1_0_schema() {
        let findings = vec![(
            "error".to_string(),
            "word_root_forbidden_abbr".to_string(),
            "dwd_orders".to_string(),
            "usr_id".to_string(),
            "use user instead of usr".to_string(),
        )];
        let sarif = render_findings_sarif("dbcanon-standards", "standard", &findings);
        assert_eq!(sarif["version"], "2.1.0");
        assert_eq!(
            sarif["runs"][0]["results"][0]["ruleId"],
            "dbcanon/standard/word_root_forbidden_abbr"
        );
        assert_eq!(sarif["runs"][0]["results"][0]["level"], "error");
    }

    #[test]
    fn codeowners_supports_domain_layer_and_table_modes() {
        let mut bundle = StandardsBundle::default();
        bundle.owners.groups.push(OwnerGroup {
            id: "data_team".to_string(),
            name: "Data Team".to_string(),
            handles: vec!["@org/data".to_string()],
            domains: vec!["trade".to_string()],
        });
        bundle.layers = default_layers_document();
        let mut gov = GovernanceDocument::default();
        gov.tables.insert(
            "dwd_trade_order_di".to_string(),
            TableGovernance {
                owner: Some("data_team".to_string()),
                ..TableGovernance::default()
            },
        );
        let by_domain = build_codeowners_content(&bundle, &gov, CodeownersSplitMode::Domain);
        assert!(by_domain.contains("@org/data"));
        let by_layer = build_codeowners_content(&bundle, &gov, CodeownersSplitMode::Layer);
        assert!(by_layer.contains("ods_"));
        let by_table = build_codeowners_content(&bundle, &gov, CodeownersSplitMode::Table);
        assert!(by_table.contains("dwd_trade_order_di.yaml @org/data"));
    }

    #[test]
    fn ci_templates_contain_all_governance_checks() {
        for provider in [CiProvider::Github, CiProvider::Gitlab] {
            let tpl = render_ci_template(provider);
            assert!(tpl.contains("policy audit"));
            assert!(tpl.contains("standard lint"));
            assert!(tpl.contains("model check"));
            assert!(tpl.contains("gate"));
            assert!(tpl.contains("--sarif"));
        }
    }

    #[test]
    fn standard_model_and_warehouse_commands_run_on_temp_project() {
        let dir = temp_dir("flow");
        let runtime = crate::build_runtime().unwrap();
        let paths = ProjectPaths::new(&dir);
        fs::write(
            paths.snapshot_path(),
            serde_json::to_string_pretty(&sample_snapshot()).unwrap(),
        )
        .unwrap();

        run_standard(
            &runtime,
            StandardCommand::Init {
                pack: "warehouse".to_string(),
                dir: dir.clone(),
            },
        )
        .unwrap();
        assert!(has_standards_files(&dir));

        run_standard(
            &runtime,
            StandardCommand::Lint {
                dir: dir.clone(),
                format: LintOutputFormat::Sarif,
                strict: false,
                url: None,
                driver: None,
                database: None,
                host: None,
                port: None,
                username: None,
                name: None,
            },
        )
        .unwrap();

        let handbook_out = dir.join("handbook.html");
        run_standard(
            &runtime,
            StandardCommand::Handbook {
                dir: dir.clone(),
                format: HandbookFormat::Html,
                out: Some(handbook_out.clone()),
            },
        )
        .unwrap();
        assert!(handbook_out.is_file());

        let dbml_out = dir.join("model.dbml");
        run_model(ModelCommand::Export {
            dir: dir.clone(),
            format: ModelExportFormat::Dbml,
            layer: None,
            domain: None,
            out: Some(dbml_out.clone()),
        })
        .unwrap();
        assert!(fs::read_to_string(&dbml_out).unwrap().contains("Table "));

        run_model(ModelCommand::Check {
            dir: dir.clone(),
            format: LintOutputFormat::Json,
            strict: false,
        })
        .unwrap();

        let audit_out = dir.join("audit.md");
        run_warehouse(WarehouseCommand::Audit {
            dir: dir.clone(),
            format: WarehouseAuditFormat::Md,
            out: Some(audit_out.clone()),
        })
        .unwrap();
        assert!(fs::read_to_string(&audit_out)
            .unwrap()
            .contains("# Warehouse Architecture Audit"));

        let co_out = dir.join("CODEOWNERS");
        run_owners(OwnersCommand::SyncCodeowners {
            dir: dir.clone(),
            out: co_out.clone(),
            split_mode: CodeownersSplitMode::Domain,
        })
        .unwrap();
        assert!(co_out.is_file());

        let ci_out = dir.join("ci.yml");
        run_ci(CiCommand::Init {
            provider: CiProvider::Github,
            out: Some(ci_out.clone()),
            force: true,
        })
        .unwrap();
        assert!(fs::read_to_string(&ci_out)
            .unwrap()
            .contains("upload-sarif"));

        let _ = fs::remove_dir_all(&dir);
    }
}
