use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

use clap::{Subcommand, ValueEnum};
use dbcanon_core::active_security::{
    detect_quasi_identifiers, detect_sensitive_column_extended, load_masking_spec, propagate_taint,
    ExtendedSensitiveHit, QuasiIdentifierRisk, TaintReport,
};
use dbcanon_core::governance::load_governance;
use dbcanon_core::project::ProjectPaths;
use dbcanon_core::quality_loop::{
    detect_bloat_tables, detect_shadow_copies, load_quality_spec, load_retention_spec,
    merge_governance_yaml, plan_owner_handover, recommend_quality_rules,
};
use dbcanon_core::standards::load_standards_bundle;
use dbcanon_export::quality_export::{
    export_bloat_report_md, export_great_expectations, export_sensitive_inventory_md,
    export_sodacl, BloatFinding as ExportBloatFinding, ShadowCopyGroup as ExportShadowCopyGroup,
};
use dbcanon_sql::column_lineage::{extract_column_lineage, lint_sql_security, ColumnEdge};
use dbcanon_sql::dialect::SqlDialect;
use dbcanon_types::active_gov::{QualitySpec, TableQualitySpec};
use dbcanon_types::governance::{GovernanceDocument, SecurityLevel};
use dbcanon_types::Catalog;
use serde::Serialize;
use serde_json::json;

use crate::standards_cmd::load_project_driver;
use crate::CliResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SecurityOutputFormat {
    Json,
    Text,
    Md,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ActiveTextJsonFormat {
    Json,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum BloatOutputFormat {
    Json,
    Md,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum TraceDirection {
    Up,
    Down,
    Both,
}

impl TraceDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
            Self::Both => "both",
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum SecurityCommand {
    #[command(
        about = "Run extended sensitive column scan, quasi-identifier detection, taint check, and masking coverage summary."
    )]
    Audit {
        #[arg(long, default_value = ".", value_name = "DIR")]
        project_dir: PathBuf,
        #[arg(long, value_enum, default_value_t = SecurityOutputFormat::Text)]
        format: SecurityOutputFormat,
    },
}

#[derive(Debug, Subcommand)]
pub enum QualityCommand {
    #[command(
        about = "Evaluate and export .dbcanon/quality.yaml rules and snapshot-based recommendations."
    )]
    Run {
        #[arg(long, default_value = ".", value_name = "DIR")]
        project_dir: PathBuf,
        #[arg(long, value_name = "FILE")]
        export_ge: Option<PathBuf>,
        #[arg(long, value_name = "FILE")]
        export_soda: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = ActiveTextJsonFormat::Text)]
        format: ActiveTextJsonFormat,
    },
}

#[derive(Debug, Subcommand)]
pub enum GitCommand {
    #[command(about = "Run semantic 3-way YAML merge driver for governance contracts.")]
    MergeDriver {
        #[arg(long, value_name = "FILE")]
        base: PathBuf,
        #[arg(long, value_name = "FILE")]
        ours: PathBuf,
        #[arg(long, value_name = "FILE")]
        theirs: PathBuf,
        #[arg(long, value_name = "FILE")]
        out: Option<PathBuf>,
    },
}

#[derive(Debug, Serialize)]
struct SecurityAuditSummary {
    total_tables: usize,
    total_sensitive_hits: usize,
    masked_hits: usize,
    whitelisted_hits: usize,
    uncovered_hits: usize,
    quasi_identifier_risks: Vec<QuasiIdentifierRisk>,
    hits: Vec<ExtendedSensitiveHit>,
    taint: TaintReport,
}

#[derive(Debug, Serialize)]
pub(crate) struct TraceStep {
    pub(crate) table: String,
    pub(crate) column: String,
    pub(crate) direction: String,
    pub(crate) hops: usize,
    pub(crate) sanitized: bool,
    pub(crate) sanitizer: Option<String>,
}

fn load_catalog_for_project(dir: &Path) -> Result<Catalog, Box<dyn std::error::Error>> {
    let paths = ProjectPaths::new(dir);
    if paths.has_snapshot() {
        Ok(paths.annotated_snapshot()?.catalog)
    } else {
        Ok(Catalog::default())
    }
}

fn dialect_for_project(dir: &Path) -> SqlDialect {
    match load_project_driver(dir) {
        Some(driver) => match driver {
            dbcanon_types::DriverKind::Mysql => SqlDialect::Mysql,
            dbcanon_types::DriverKind::Postgres => SqlDialect::PostgreSql,
            dbcanon_types::DriverKind::Doris => SqlDialect::Doris,
            dbcanon_types::DriverKind::ClickHouse => SqlDialect::ClickHouse,
            dbcanon_types::DriverKind::StarRocks => SqlDialect::StarRocks,
            dbcanon_types::DriverKind::Mssql => SqlDialect::Mssql,
            dbcanon_types::DriverKind::Sqlite => SqlDialect::Sqlite,
        },
        None => SqlDialect::Generic,
    }
}

fn write_file_creating_parent(path: &Path, content: &str) -> CliResult {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    fs::write(path, content)?;
    Ok(())
}

pub(crate) type SensitiveSeeds = (
    Vec<String>,
    Vec<(String, String)>,
    BTreeMap<(String, String), SecurityLevel>,
);

pub(crate) fn collect_sensitive_seeds(
    catalog: &Catalog,
    gov: &GovernanceDocument,
) -> SensitiveSeeds {
    let mut sensitive_tables = BTreeSet::new();
    let mut sensitive_columns = BTreeSet::new();
    let mut seed_levels: BTreeMap<(String, String), SecurityLevel> = BTreeMap::new();

    for (tname, tgov) in &gov.tables {
        if matches!(
            tgov.security_level,
            Some(SecurityLevel::L3 | SecurityLevel::L4)
        ) {
            sensitive_tables.insert(tname.clone());
        }
        for (cname, cgov) in &tgov.columns {
            if let Some(lvl) = cgov.security_level {
                if matches!(lvl, SecurityLevel::L3 | SecurityLevel::L4) {
                    sensitive_columns.insert((tname.clone(), cname.clone()));
                    seed_levels.insert((tname.clone(), cname.clone()), lvl);
                }
            }
        }
    }

    for table in &catalog.tables {
        for col in &table.columns {
            if let Some(hit) =
                detect_sensitive_column_extended(&table.name, &col.name, col.comment.as_deref())
            {
                if matches!(hit.suggested_level, SecurityLevel::L3 | SecurityLevel::L4) {
                    sensitive_columns.insert((table.name.clone(), col.name.clone()));
                    seed_levels
                        .entry((table.name.clone(), col.name.clone()))
                        .or_insert(hit.suggested_level);
                }
            }
        }
    }

    (
        sensitive_tables.into_iter().collect(),
        sensitive_columns.into_iter().collect(),
        seed_levels,
    )
}

pub fn run_security(command: SecurityCommand) -> CliResult {
    match command {
        SecurityCommand::Audit {
            project_dir,
            format,
        } => {
            let catalog = load_catalog_for_project(&project_dir)?;
            let paths = ProjectPaths::new(&project_dir);
            let gov = load_governance(&paths.governance_path()).unwrap_or_default();
            let masking = load_masking_spec(&project_dir).unwrap_or_default();

            let mut hits = Vec::new();
            let mut quasi_risks = Vec::new();

            for table in &catalog.tables {
                let col_refs: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
                for mut q in detect_quasi_identifiers(&col_refs) {
                    q.reason = format!("[{}] {}", table.name, q.reason);
                    quasi_risks.push(q);
                }
                for col in &table.columns {
                    if let Some(hit) = detect_sensitive_column_extended(
                        &table.name,
                        &col.name,
                        col.comment.as_deref(),
                    ) {
                        hits.push(hit);
                    }
                }
            }

            let masked_set: BTreeSet<(String, String)> = masking
                .bindings
                .iter()
                .filter(|b| b.enabled)
                .map(|b| (b.table.to_ascii_lowercase(), b.column.to_ascii_lowercase()))
                .collect();
            let whitelist_set: BTreeSet<(String, String)> = masking
                .whitelist
                .iter()
                .map(|w| (w.table.to_ascii_lowercase(), w.column.to_ascii_lowercase()))
                .collect();

            let mut masked_hits = 0usize;
            let mut whitelisted_hits = 0usize;
            let mut uncovered_hits = 0usize;
            for hit in &hits {
                let key = (
                    hit.table.to_ascii_lowercase(),
                    hit.column.to_ascii_lowercase(),
                );
                if masked_set.contains(&key) {
                    masked_hits += 1;
                } else if whitelist_set.contains(&key)
                    || gov.is_pii_ignored(&hit.table, &hit.column)
                {
                    whitelisted_hits += 1;
                } else {
                    uncovered_hits += 1;
                }
            }

            let (_, _, seed_levels) = collect_sensitive_seeds(&catalog, &gov);
            let taint = propagate_taint(&[], &seed_levels);

            let summary = SecurityAuditSummary {
                total_tables: catalog.tables.len(),
                total_sensitive_hits: hits.len(),
                masked_hits,
                whitelisted_hits,
                uncovered_hits,
                quasi_identifier_risks: quasi_risks,
                hits,
                taint,
            };

            match format {
                SecurityOutputFormat::Json => {
                    println!("{}", serde_json::to_string_pretty(&summary)?);
                }
                SecurityOutputFormat::Md => {
                    let mut out = export_sensitive_inventory_md(&catalog, &gov, Some(&masking));
                    if !summary.quasi_identifier_risks.is_empty() {
                        out.push_str("\n## Quasi-Identifier Risks\n\n");
                        for q in &summary.quasi_identifier_risks {
                            out.push_str(&format!(
                                "- [{}] {} ({}): {}\n",
                                q.severity,
                                q.rule_id,
                                q.columns.join(", "),
                                q.reason
                            ));
                        }
                    }
                    print!("{out}");
                }
                SecurityOutputFormat::Text => {
                    println!(
                        "Security audit: tables={} sensitive_hits={} masked={} whitelisted={} uncovered={} quasi_risks={} taint_leaks={}",
                        summary.total_tables,
                        summary.total_sensitive_hits,
                        summary.masked_hits,
                        summary.whitelisted_hits,
                        summary.uncovered_hits,
                        summary.quasi_identifier_risks.len(),
                        summary.taint.unsanitized_leaks.len()
                    );
                    for hit in &summary.hits {
                        println!(
                            "  [{}] {}.{} category={} mask={}",
                            hit.suggested_level.as_str(),
                            hit.table,
                            hit.column,
                            hit.category,
                            hit.suggested_algorithm.as_str()
                        );
                    }
                    for q in &summary.quasi_identifier_risks {
                        println!(
                            "  [QUASI:{}] {} ({}) {}",
                            q.severity.to_ascii_uppercase(),
                            q.rule_id,
                            q.columns.join(","),
                            q.reason
                        );
                    }
                }
            }
            Ok(())
        }
    }
}

pub fn run_quality(command: QualityCommand) -> CliResult {
    match command {
        QualityCommand::Run {
            project_dir,
            export_ge,
            export_soda,
            format,
        } => {
            let catalog = load_catalog_for_project(&project_dir)?;
            let bundle = load_standards_bundle(&project_dir).unwrap_or_default();
            let existing = load_quality_spec(&project_dir).unwrap_or_default();

            let mut merged: QualitySpec = existing.clone();
            let mut recommended_count = 0usize;
            for table in &catalog.tables {
                let recs = recommend_quality_rules(table, Some(&bundle.codesets));
                recommended_count += recs.len();
                let entry =
                    merged
                        .tables
                        .entry(table.name.clone())
                        .or_insert_with(|| TableQualitySpec {
                            table: table.name.clone(),
                            rules: Vec::new(),
                        });
                let existing_ids: BTreeSet<String> =
                    entry.rules.iter().map(|r| r.id.clone()).collect();
                for rec in recs {
                    if !existing_ids.contains(&rec.id) {
                        entry.rules.push(rec);
                    }
                }
            }
            merged.normalize_sorted();

            let total_configured: usize = existing.tables.values().map(|t| t.rules.len()).sum();
            let total_effective: usize = merged.tables.values().map(|t| t.rules.len()).sum();

            if let Some(ge_path) = &export_ge {
                let ge = export_great_expectations(&merged);
                write_file_creating_parent(ge_path, &ge)?;
            }
            if let Some(soda_path) = &export_soda {
                let soda = export_sodacl(&merged);
                write_file_creating_parent(soda_path, &soda)?;
            }

            let payload = json!({
                "tables": merged.tables.len(),
                "configured_rules": total_configured,
                "recommended_rules": recommended_count,
                "effective_rules": total_effective,
                "exported_ge": export_ge.as_ref().map(|p| p.display().to_string()),
                "exported_soda": export_soda.as_ref().map(|p| p.display().to_string()),
                "spec": merged
            });

            match format {
                ActiveTextJsonFormat::Json => {
                    println!("{}", serde_json::to_string_pretty(&payload)?);
                }
                ActiveTextJsonFormat::Text => {
                    println!(
                        "Quality run: tables={} configured={} recommended={} effective={}",
                        merged.tables.len(),
                        total_configured,
                        recommended_count,
                        total_effective
                    );
                    if let Some(ge_path) = &export_ge {
                        println!("  exported Great Expectations -> {}", ge_path.display());
                    }
                    if let Some(soda_path) = &export_soda {
                        println!("  exported SodaCL -> {}", soda_path.display());
                    }
                }
            }
            Ok(())
        }
    }
}

pub fn trace_edges_for_column(
    edges: &[ColumnEdge],
    target_table: &str,
    target_column: &str,
    direction: TraceDirection,
) -> Vec<TraceStep> {
    let mut down_adj: BTreeMap<(String, String), Vec<&ColumnEdge>> = BTreeMap::new();
    let mut up_adj: BTreeMap<(String, String), Vec<&ColumnEdge>> = BTreeMap::new();
    for edge in edges {
        down_adj
            .entry((
                edge.source_table.to_ascii_lowercase(),
                edge.source_column.to_ascii_lowercase(),
            ))
            .or_default()
            .push(edge);
        up_adj
            .entry((
                edge.target_table.to_ascii_lowercase(),
                edge.target_column.to_ascii_lowercase(),
            ))
            .or_default()
            .push(edge);
    }

    let start = (
        target_table.to_ascii_lowercase(),
        target_column.to_ascii_lowercase(),
    );
    let mut steps = Vec::new();

    if matches!(direction, TraceDirection::Up | TraceDirection::Both) {
        let mut queue = VecDeque::new();
        let mut visited = BTreeSet::new();
        queue.push_back((start.clone(), 0usize));
        visited.insert(start.clone());
        while let Some((node, hops)) = queue.pop_front() {
            if let Some(incoming) = up_adj.get(&node) {
                for edge in incoming {
                    let next = (
                        edge.source_table.to_ascii_lowercase(),
                        edge.source_column.to_ascii_lowercase(),
                    );
                    if visited.insert(next.clone()) {
                        steps.push(TraceStep {
                            table: edge.source_table.clone(),
                            column: edge.source_column.clone(),
                            direction: "up".to_string(),
                            hops: hops + 1,
                            sanitized: edge.is_sanitized,
                            sanitizer: edge.sanitizer.clone(),
                        });
                        queue.push_back((next, hops + 1));
                    }
                }
            }
        }
    }

    if matches!(direction, TraceDirection::Down | TraceDirection::Both) {
        let mut queue = VecDeque::new();
        let mut visited = BTreeSet::new();
        queue.push_back((start.clone(), 0usize));
        visited.insert(start.clone());
        while let Some((node, hops)) = queue.pop_front() {
            if let Some(outgoing) = down_adj.get(&node) {
                for edge in outgoing {
                    let next = (
                        edge.target_table.to_ascii_lowercase(),
                        edge.target_column.to_ascii_lowercase(),
                    );
                    if visited.insert(next.clone()) {
                        steps.push(TraceStep {
                            table: edge.target_table.clone(),
                            column: edge.target_column.clone(),
                            direction: "down".to_string(),
                            hops: hops + 1,
                            sanitized: edge.is_sanitized,
                            sanitizer: edge.sanitizer.clone(),
                        });
                        queue.push_back((next, hops + 1));
                    }
                }
            }
        }
    }

    steps
}

pub fn run_lineage_trace(
    project_dir: &Path,
    sql_path: &Path,
    column_spec: &str,
    direction: TraceDirection,
) -> CliResult {
    let (table, column) = column_spec
        .split_once('.')
        .ok_or("column must be in TABLE.COL format")?;
    let sql = fs::read_to_string(sql_path)?;
    let dialect = dialect_for_project(project_dir);
    let result = extract_column_lineage(&sql, dialect, None);
    let steps = trace_edges_for_column(&result.edges, table.trim(), column.trim(), direction);

    let payload = json!({
        "table": table.trim(),
        "column": column.trim(),
        "direction": direction.as_str(),
        "edge_count": result.edges.len(),
        "warnings": result.warnings,
        "trace": steps
    });
    println!("{}", serde_json::to_string_pretty(&payload)?);
    Ok(())
}

pub fn run_warehouse_bloat_report(project_dir: &Path, format: BloatOutputFormat) -> CliResult {
    let catalog = load_catalog_for_project(project_dir)?;
    let retention = load_retention_spec(project_dir).ok();
    let findings = detect_bloat_tables(&catalog, retention.as_ref());
    let shadows = detect_shadow_copies(&catalog);

    match format {
        BloatOutputFormat::Json => {
            let payload = json!({
                "bloat_findings": findings,
                "shadow_copy_groups": shadows
            });
            println!("{}", serde_json::to_string_pretty(&payload)?);
        }
        BloatOutputFormat::Md => {
            let exp_findings: Vec<ExportBloatFinding> = findings
                .into_iter()
                .map(|f| ExportBloatFinding {
                    table: f.table,
                    reason: f.reason,
                    column_count: f.column_count,
                    severity: f.severity,
                })
                .collect();
            let exp_shadows: Vec<ExportShadowCopyGroup> = shadows
                .into_iter()
                .map(|g| ExportShadowCopyGroup {
                    primary_table: g.primary_table,
                    copies: g.copies,
                    max_similarity: g.max_similarity,
                    reason: g.reason,
                })
                .collect();
            print!("{}", export_bloat_report_md(&exp_findings, &exp_shadows));
        }
    }
    Ok(())
}

pub fn run_model_lint_ddl(
    sql_file: &Path,
    project_dir: Option<&Path>,
    format: ActiveTextJsonFormat,
) -> CliResult {
    let sql = fs::read_to_string(sql_file)?;
    let (catalog, gov, dialect) = match project_dir {
        Some(dir) => {
            let c = load_catalog_for_project(dir).unwrap_or_default();
            let paths = ProjectPaths::new(dir);
            let g = load_governance(&paths.governance_path()).unwrap_or_default();
            let d = dialect_for_project(dir);
            (c, g, d)
        }
        None => (
            Catalog::default(),
            GovernanceDocument::default(),
            SqlDialect::Generic,
        ),
    };

    let (sensitive_tables, sensitive_columns, _) = collect_sensitive_seeds(&catalog, &gov);
    let security_findings = lint_sql_security(&sql, dialect, &sensitive_tables, &sensitive_columns);
    let lineage = extract_column_lineage(&sql, dialect, None);

    match format {
        ActiveTextJsonFormat::Json => {
            let payload = json!({
                "file": sql_file.display().to_string(),
                "security_findings": security_findings,
                "lineage_edges": lineage.edges,
                "tables_read": lineage.tables_read,
                "warnings": lineage.warnings
            });
            println!("{}", serde_json::to_string_pretty(&payload)?);
        }
        ActiveTextJsonFormat::Text => {
            println!(
                "DDL lint: file={} security_findings={} lineage_edges={} warnings={}",
                sql_file.display(),
                security_findings.len(),
                lineage.edges.len(),
                lineage.warnings.len()
            );
            for f in &security_findings {
                println!(
                    "  [{}] {} {}",
                    f.severity.to_ascii_uppercase(),
                    f.rule_id,
                    f.message
                );
            }
            for w in &lineage.warnings {
                println!("  [WARN] {w}");
            }
        }
    }
    Ok(())
}

pub fn run_git(command: GitCommand) -> CliResult {
    match command {
        GitCommand::MergeDriver {
            base,
            ours,
            theirs,
            out,
        } => {
            let base_yaml = fs::read_to_string(&base)?;
            let ours_yaml = fs::read_to_string(&ours)?;
            let theirs_yaml = fs::read_to_string(&theirs)?;
            let result = merge_governance_yaml(&base_yaml, &ours_yaml, &theirs_yaml);

            if let Some(out_path) = &out {
                write_file_creating_parent(out_path, &result.merged_yaml)?;
            } else {
                print!("{}", result.merged_yaml);
            }

            if !result.conflicts.is_empty() {
                eprintln!(
                    "merge-driver: {} conflict(s) remain (auto_merged_keys={})",
                    result.conflicts.len(),
                    result.auto_merged_keys
                );
                for c in &result.conflicts {
                    eprintln!("  conflict at {}", c.path);
                }
                return Err(format!(
                    "semantic YAML merge failed with {} conflict(s)",
                    result.conflicts.len()
                )
                .into());
            }
            Ok(())
        }
    }
}

pub fn run_owners_handover(project_dir: &Path, from: &str, to: &str, dry_run: bool) -> CliResult {
    let catalog = load_catalog_for_project(project_dir)?;
    let bundle = load_standards_bundle(project_dir)?;
    let plan = plan_owner_handover(&catalog, &bundle.owners, from, to);
    let payload = json!({
        "dry_run": dry_run,
        "plan": plan
    });
    println!("{}", serde_json::to_string_pretty(&payload)?);
    Ok(())
}
