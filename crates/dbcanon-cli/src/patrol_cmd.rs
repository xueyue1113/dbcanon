use std::fs;
use std::io::{self, BufRead};
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use dbcanon_core::ai_requests::request_counts;
use dbcanon_core::application::ApplicationService;
use dbcanon_core::assets::build_semantic_annotations;
use dbcanon_core::custom_rules::{evaluate_rulepacks, load_rulepack_path};
use dbcanon_core::field_standards::audit_field_standards;
use dbcanon_core::lineage::feedback::{compute_lineage_feedback, TableLineageRole};
use dbcanon_core::project::{fold_source_failures, ProjectPaths};
use dbcanon_export::registry::RegistryDocument;
use dbcanon_export::weekly_report::{
    render_weekly_report_html, render_weekly_report_markdown, WeeklyHealthInput, WeeklyTrendPoint,
};
use dbcanon_notify::{render, Dispatcher, MessageContext, NotificationDigest, NotifyConfig};
use dbcanon_patrol::{
    commit_archive, new_issue_count, structural_changes, ArchiveStore, CommitContext,
    GitCommitOptions, GitOutcome, RecordRequest, DEFAULT_ARCHIVE_DIR, DEFAULT_RETAIN,
};
use dbcanon_types::changeset::ChangeSet;
use dbcanon_types::governance::{
    effective_table_security_level, resolve_column_governance, PiiState, SecurityLevel,
};
use dbcanon_types::time::iso8601_utc;
use dbcanon_types::{ExportLang, ScanSnapshot};

use crate::connection_args::{
    registered_driver_factories, unknown_driver_message, ScanConnectionArgs,
};
use crate::lineage_cmd::{lineage_store_paths, load_project_lineage_graphs};
use crate::OutputFormat;

#[derive(Debug, Subcommand)]
pub enum PatrolCommand {
    #[command(
        about = "Scan a database (or reuse a snapshot), compare it with the previous archive entry, \
                 write archives/<timestamp>/{snapshot.json,diff.md,issues.md}, prune old entries, and \
                 optionally commit to git and notify."
    )]
    Run(PatrolRunArgs),
    #[command(about = "List patrol archive entries with counts and the starred flag.")]
    List(ArchiveDirArgs),
    #[command(about = "Compare the snapshots of any two archive entries.")]
    Diff(PatrolDiffArgs),
    #[command(about = "Mark an archive entry as starred so retention never deletes it.")]
    Star(EntryArgs),
    #[command(about = "Remove the star from an archive entry.")]
    Unstar(EntryArgs),
    #[command(about = "Delete the oldest unstarred entries beyond the retention count.")]
    Prune(PatrolPruneArgs),
    #[command(about = "Send one test message through the configured SMTP and webhook channels.")]
    NotifyTest(NotifyTestArgs),
    #[command(about = "Store an SMTP password in the system keyring without echoing it.")]
    SecretSet(SecretSetArgs),
    #[command(about = "Generate an offline governance health weekly report (Markdown or HTML).")]
    Report(PatrolReportArgs),
}

#[derive(Debug, Args)]
pub struct PatrolRunArgs {
    #[arg(
        long,
        value_name = "DIR",
        help = "Project directory read for SQL documents, annotations and the previous registry."
    )]
    pub project_dir: Option<String>,
    #[arg(
        long,
        value_name = "DIR",
        help = "Archive directory; defaults to <project-dir>/archives."
    )]
    pub archive_dir: Option<String>,
    #[arg(
        long,
        value_name = "FILE",
        help = "Compare this snapshot.json instead of scanning or reading <project-dir>/snapshot.json."
    )]
    pub snapshot: Option<String>,
    #[arg(
        long,
        default_value_t = DEFAULT_RETAIN,
        help = "How many entries to keep; starred entries are always kept."
    )]
    pub retain: usize,
    #[arg(
        long,
        value_name = "LANG",
        help = "Report language: en (default) or zh."
    )]
    pub lang: Option<String>,
    #[arg(
        long,
        help = "Commit the archive directory to git after writing the entry."
    )]
    pub git: bool,
    #[arg(
        long,
        value_name = "TEMPLATE",
        help = "Git commit message template; supports {entry} {timestamp} {tables} {columns} \
                {issues} {new_issues} {changes}."
    )]
    pub commit_template: Option<String>,
    #[arg(
        long,
        value_name = "FILE",
        help = "Notify config JSON; without it the patrol archives silently."
    )]
    pub notify_config: Option<String>,
    #[arg(long, help = "Print what would be archived without writing anything.")]
    pub dry_run: bool,
    #[arg(
        long,
        value_name = "URL",
        help = "Database connection URL for a live scan."
    )]
    pub url: Option<String>,
    #[arg(
        long,
        value_name = "DRIVER",
        help = "Database type for a live scan: sqlite, mysql, postgres or doris."
    )]
    pub driver: Option<String>,
    #[arg(
        long,
        value_name = "NAME",
        help = "Database name or local SQLite path."
    )]
    pub database: Option<String>,
    #[arg(long, help = "Remote host for a live scan.")]
    pub host: Option<String>,
    #[arg(long, help = "Remote port for a live scan.")]
    pub port: Option<u16>,
    #[arg(long, help = "Remote user name for a live scan.")]
    pub username: Option<String>,
    #[arg(long, help = "Connection name handed to the driver factory.")]
    pub name: Option<String>,
}

#[derive(Debug, Args)]
pub struct ArchiveDirArgs {
    #[arg(long, value_name = "DIR", help = "Archive directory.")]
    pub archive_dir: String,
    #[arg(long, value_enum, default_value_t = OutputFormat::Text, help = "Output format.")]
    pub format: OutputFormat,
}

#[derive(Debug, Args)]
pub struct PatrolDiffArgs {
    #[arg(long, value_name = "DIR", help = "Archive directory.")]
    pub archive_dir: String,
    #[arg(value_name = "FROM", help = "Older archive entry id.")]
    pub from: String,
    #[arg(value_name = "TO", help = "Newer archive entry id.")]
    pub to: String,
    #[arg(long, value_name = "DIR", help = "Write diff.md into this directory.")]
    pub out: Option<String>,
    #[arg(
        long,
        value_name = "LANG",
        help = "Report language: en (default) or zh."
    )]
    pub lang: Option<String>,
}

#[derive(Debug, Args)]
pub struct EntryArgs {
    #[arg(long, value_name = "DIR", help = "Archive directory.")]
    pub archive_dir: String,
    #[arg(
        value_name = "ENTRY",
        help = "Archive entry id, for example 20261211T141500Z."
    )]
    pub entry: String,
}

#[derive(Debug, Args)]
pub struct PatrolPruneArgs {
    #[arg(long, value_name = "DIR", help = "Archive directory.")]
    pub archive_dir: String,
    #[arg(long, default_value_t = DEFAULT_RETAIN, help = "How many entries to keep.")]
    pub retain: usize,
}

#[derive(Debug, Args)]
pub struct NotifyTestArgs {
    #[arg(long, value_name = "FILE", help = "Notify config JSON.")]
    pub config: String,
    #[arg(
        long,
        value_name = "LANG",
        help = "Message language: en (default) or zh."
    )]
    pub lang: Option<String>,
}

#[derive(Debug, Args)]
pub struct SecretSetArgs {
    #[arg(
        long,
        value_name = "SERVICE",
        default_value = dbcanon_notify::DEFAULT_SECRET_SERVICE,
        help = "Keyring service name."
    )]
    pub service: String,
    #[arg(
        long,
        value_name = "ACCOUNT",
        help = "Keyring account, usually the SMTP user name."
    )]
    pub account: String,
}

#[derive(Debug, Args)]
pub struct PatrolReportArgs {
    #[arg(value_name = "PROJECT_DIR", help = "Project directory to inspect.")]
    pub project: String,
    #[arg(
        long,
        default_value = "md",
        value_name = "FORMAT",
        help = "Output format: md or html."
    )]
    pub format: String,
    #[arg(
        long,
        default_value = "zh",
        value_name = "LANG",
        help = "Report language: zh (default) or en."
    )]
    pub lang: String,
    #[arg(
        long,
        value_name = "PATH",
        help = "Write the report to this file instead of stdout."
    )]
    pub out: Option<String>,
}

fn parse_lang(value: Option<&str>) -> Result<ExportLang, Box<dyn std::error::Error>> {
    match value {
        Some(text) => Ok(ExportLang::parse(text)?),
        None => Ok(ExportLang::En),
    }
}

type PatrolErrorBox = Box<dyn std::error::Error>;

pub fn run_patrol(
    runtime: &tokio::runtime::Runtime,
    command: PatrolCommand,
) -> Result<(), PatrolErrorBox> {
    match command {
        PatrolCommand::Run(args) => run_archive(runtime, args),
        PatrolCommand::List(args) => list_entries(args),
        PatrolCommand::Diff(args) => diff_entries(args),
        PatrolCommand::Star(args) => set_star(args, true),
        PatrolCommand::Unstar(args) => set_star(args, false),
        PatrolCommand::Prune(args) => prune_entries(args),
        PatrolCommand::NotifyTest(args) => notify_test(args),
        PatrolCommand::SecretSet(args) => secret_set(args),
        PatrolCommand::Report(args) => generate_report(args),
    }
}

fn resolve_archive_dir(args: &PatrolRunArgs) -> Result<PathBuf, PatrolErrorBox> {
    if let Some(directory) = &args.archive_dir {
        return Ok(PathBuf::from(directory));
    }
    if let Some(project) = &args.project_dir {
        return Ok(Path::new(project).join(DEFAULT_ARCHIVE_DIR));
    }
    Err(
        "patrol run requires --archive-dir or --project-dir so the archive location is explicit"
            .to_string()
            .into(),
    )
}

fn has_connection_args(args: &PatrolRunArgs) -> bool {
    args.url.is_some() || args.driver.is_some()
}

fn load_snapshot_file(path: &Path) -> Result<ScanSnapshot, PatrolErrorBox> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read the snapshot file {}: {error}", path.display()))?;
    serde_json::from_str(&text).map_err(|error| {
        format!(
            "snapshot file {} is not a dbcanon snapshot: {error}",
            path.display()
        )
        .into()
    })
}

fn acquire_snapshot(
    runtime: &tokio::runtime::Runtime,
    args: &PatrolRunArgs,
) -> Result<(ScanSnapshot, String), PatrolErrorBox> {
    if let Some(path) = &args.snapshot {
        let path = Path::new(path);
        let snapshot = load_snapshot_file(path)?;
        return Ok((snapshot, path.display().to_string()));
    }
    if has_connection_args(args) {
        let (target, password) = ScanConnectionArgs {
            url: args.url.clone(),
            driver: args.driver.clone(),
            project: None,
            database: args.database.clone(),
            host: args.host.clone(),
            port: args.port,
            username: args.username.clone(),
            name: args.name.clone(),
        }
        .into_target_and_password()?;
        if !dbcanon_drivers::has_driver(target.config.db_type) {
            return Err(unknown_driver_message(&target).into());
        }
        let factories = registered_driver_factories();
        let snapshot =
            runtime.block_on(dbcanon_core::scan::scan_metadata_snapshot_with_password(
                &target,
                password.as_deref(),
                &factories,
            ))?;
        return Ok((snapshot, "live scan".to_string()));
    }
    if let Some(project) = &args.project_dir {
        let paths = ProjectPaths::new(project);
        if paths.has_snapshot() {
            let snapshot = paths.load_snapshot()?;
            return Ok((snapshot, paths.snapshot_path().display().to_string()));
        }
    }
    Err(
        "patrol run needs one snapshot source: --snapshot <FILE>, a live connection, or a \
         --project-dir that already holds snapshot.json"
            .to_string()
            .into(),
    )
}

fn build_registry(
    snapshot: &ScanSnapshot,
    project_dir: Option<&str>,
) -> Result<RegistryDocument, PatrolErrorBox> {
    let service = ApplicationService::new();
    match project_dir {
        Some(directory) => {
            let paths = ProjectPaths::new(directory);
            let stored = paths.load_sql_documents()?;
            let annotations =
                build_semantic_annotations(&snapshot.catalog, &paths.load_project_annotations()?);
            let previous = if paths.has_registry() {
                Some(paths.load_registry()?)
            } else {
                None
            };
            let dialect = paths
                .load_meta()
                .map(|meta| meta.dialect_name().to_string())
                .unwrap_or_else(|_| "sqlite".to_string());
            let mut output = service.run_pipeline_preserving_registry(
                snapshot,
                &stored.documents,
                &annotations,
                previous.as_ref(),
                &dialect,
            )?;
            fold_source_failures(&mut output.registry, &stored.failures);
            Ok(output.registry)
        }
        None => {
            let annotations = build_semantic_annotations(&snapshot.catalog, &[]);
            let output = service.run_pipeline(snapshot, &[], &annotations, None)?;
            Ok(output.registry)
        }
    }
}

fn project_label(args: &PatrolRunArgs) -> String {
    args.project_dir
        .as_deref()
        .map(|directory| {
            Path::new(directory)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| directory.to_string())
        })
        .unwrap_or_else(|| "snapshot".to_string())
}

fn detail_lines(
    changes: Option<&ChangeSet>,
    registry: &RegistryDocument,
    previous_issue_ids: Option<&[String]>,
    lang: ExportLang,
) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(changes) = changes {
        for table in &changes.tables_added {
            lines.push(match lang {
                ExportLang::Zh => format!("新增表 {table}"),
                ExportLang::En => format!("table added {table}"),
            });
        }
        for table in &changes.tables_removed {
            lines.push(match lang {
                ExportLang::Zh => format!("删除表 {table}"),
                ExportLang::En => format!("table removed {table}"),
            });
        }
        for field in &changes.columns_added {
            lines.push(match lang {
                ExportLang::Zh => format!("新增字段 {}.{}", field.table, field.column),
                ExportLang::En => format!("column added {}.{}", field.table, field.column),
            });
        }
        for field in &changes.columns_removed {
            lines.push(match lang {
                ExportLang::Zh => format!("删除字段 {}.{}", field.table, field.column),
                ExportLang::En => format!("column removed {}.{}", field.table, field.column),
            });
        }
        for field in &changes.type_changes {
            lines.push(match lang {
                ExportLang::Zh => format!(
                    "类型变更 {}.{} {} -> {}",
                    field.table,
                    field.column,
                    field.before.clone().unwrap_or_default(),
                    field.after.clone().unwrap_or_default()
                ),
                ExportLang::En => format!(
                    "type changed {}.{} {} -> {}",
                    field.table,
                    field.column,
                    field.before.clone().unwrap_or_default(),
                    field.after.clone().unwrap_or_default()
                ),
            });
        }
    }
    for issue in &registry.issues {
        let known = previous_issue_ids
            .map(|ids| ids.iter().any(|id| id == &issue.id))
            .unwrap_or(false);
        if known {
            continue;
        }
        lines.push(match lang {
            ExportLang::Zh => format!("新问题 {} [{}]", issue.id, issue.kind),
            ExportLang::En => format!("new issue {} [{}]", issue.id, issue.kind),
        });
    }
    lines.truncate(60);
    lines
}

fn run_archive(
    runtime: &tokio::runtime::Runtime,
    args: PatrolRunArgs,
) -> Result<(), PatrolErrorBox> {
    let lang = parse_lang(args.lang.as_deref())?;
    let archive_dir = resolve_archive_dir(&args)?;
    let (snapshot, source) = acquire_snapshot(runtime, &args)?;
    let registry = build_registry(&snapshot, args.project_dir.as_deref())?;
    let mut store = ArchiveStore::open(&archive_dir)?;
    let previous = store.latest_snapshot()?;
    let changes = previous.as_ref().map(|(_, previous_snapshot)| {
        dbcanon_core::changeset::review_changes(
            previous_snapshot,
            &snapshot,
            &registry,
            "previous",
            "current",
        )
        .0
    });
    let structural = changes.as_ref().map(structural_changes).unwrap_or(0);
    let new_issues = new_issue_count(previous.as_ref().map(|(entry, _)| entry), &registry.issues);
    let previous_ids = previous
        .as_ref()
        .map(|(entry, _)| entry.issue_ids.clone())
        .unwrap_or_default();

    println!("snapshot source: {source}");
    println!("archive: {}", archive_dir.display());
    println!(
        "tables: {} columns: {}",
        snapshot.catalog.tables.len(),
        dbcanon_patrol::render::count_columns(&snapshot)
    );
    println!("issues: {} new: {new_issues}", registry.issues.len());
    println!(
        "changes: {} structural: {structural} first run: {}",
        changes.as_ref().map(|set| set.summary.total).unwrap_or(0),
        previous.is_none()
    );

    if args.dry_run {
        println!("dry run: nothing was written");
        return Ok(());
    }

    let entry = store.record(RecordRequest {
        snapshot: &snapshot,
        changes: changes.as_ref(),
        issues: &registry.issues,
        lang,
        now: std::time::SystemTime::now(),
        metrics: None,
        downstream_impact: &[],
    })?;
    println!("entry: {}", entry.id);
    println!("entry files: {}", store.entry_dir(&entry.id).display());
    let removed = store.prune(args.retain)?;
    if !removed.is_empty() {
        println!("pruned: {}", removed.join(", "));
    }

    let git_outcome = if args.git {
        let context = CommitContext {
            entry_id: entry.id.clone(),
            created_at: entry.created_at.clone(),
            table_count: entry.table_count,
            column_count: entry.column_count,
            issue_count: entry.issue_count,
            new_issues,
            change_total: entry.change_total,
        };
        commit_archive(
            &archive_dir,
            &context,
            &GitCommitOptions::enabled(args.commit_template.clone()),
        )
    } else {
        GitOutcome::Disabled
    };
    println!("{}", git_outcome.describe());

    if let Some(config_path) = &args.notify_config {
        let config = NotifyConfig::load(config_path)?;
        let digest = NotificationDigest {
            first_run: previous.is_none(),
            new_issues,
            total_issues: registry.issues.len(),
            structural_changes: structural,
        };
        let decision = config.policy.decide(&digest, lang);
        if decision.is_send() {
            let details = detail_lines(changes.as_ref(), &registry, Some(&previous_ids), lang);
            let (title, body) = render(
                &MessageContext {
                    project: &project_label(&args),
                    archive: &store.entry_dir(&entry.id).display().to_string(),
                    digest,
                    details: &details,
                    downstream_impact: &[],
                },
                lang,
            );
            let dispatcher = Dispatcher::from_config(&config)?;
            let report = dispatcher.send(&title, &body);
            println!("notify: {}", report.describe());
            if !report.all_ok() {
                return Err(
                    format!("notification failed: {}", report.failures().join("; ")).into(),
                );
            }
        } else {
            println!("notify: skipped ({})", decision.reason());
        }
    }

    Ok(())
}

fn list_entries(args: ArchiveDirArgs) -> Result<(), PatrolErrorBox> {
    let store = ArchiveStore::open(&args.archive_dir)?;
    match args.format {
        OutputFormat::Json => {
            println!("{}", serde_json::to_string_pretty(store.entries())?);
        }
        OutputFormat::Text => {
            println!("archive: {}", store.root().display());
            println!("entries: {}", store.entries().len());
            for entry in store.entries() {
                println!(
                    "{} star={} tables={} columns={} issues={} changes={} created_at={}",
                    entry.id,
                    entry.starred,
                    entry.table_count,
                    entry.column_count,
                    entry.issue_count,
                    entry.change_total,
                    entry.created_at
                );
            }
        }
    }
    Ok(())
}

fn diff_entries(args: PatrolDiffArgs) -> Result<(), PatrolErrorBox> {
    let lang = parse_lang(args.lang.as_deref())?;
    let store = ArchiveStore::open(&args.archive_dir)?;
    let markdown = store.diff(&args.from, &args.to, lang)?;
    if let Some(directory) = &args.out {
        let path = Path::new(directory);
        fs::create_dir_all(path)?;
        fs::write(path.join("diff.md"), &markdown)?;
        println!("diff written to {}", path.join("diff.md").display());
    } else {
        print!("{markdown}");
    }
    Ok(())
}

fn set_star(args: EntryArgs, starred: bool) -> Result<(), PatrolErrorBox> {
    let mut store = ArchiveStore::open(&args.archive_dir)?;
    if starred {
        store.star(&args.entry)?;
    } else {
        store.unstar(&args.entry)?;
    }
    println!(
        "{}: star={}",
        args.entry,
        store
            .get(&args.entry)
            .map(|entry| entry.starred)
            .unwrap_or(false)
    );
    Ok(())
}

fn prune_entries(args: PatrolPruneArgs) -> Result<(), PatrolErrorBox> {
    let mut store = ArchiveStore::open(&args.archive_dir)?;
    let removed = store.prune(args.retain)?;
    if removed.is_empty() {
        println!("pruned: none");
    } else {
        println!("pruned: {}", removed.join(", "));
    }
    println!("entries: {}", store.entries().len());
    Ok(())
}

fn notify_test(args: NotifyTestArgs) -> Result<(), PatrolErrorBox> {
    let lang = parse_lang(args.lang.as_deref())?;
    let config = NotifyConfig::load(&args.config)?;
    let report = dbcanon_notify::send_test(&config, lang)?;
    println!("notify: {}", report.describe());
    if report.all_ok() {
        Ok(())
    } else {
        Err(format!("notification test failed: {}", report.failures().join("; ")).into())
    }
}

fn secret_set(args: SecretSetArgs) -> Result<(), PatrolErrorBox> {
    println!("password for {}/{}:", args.service, args.account);
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;
    let password = line.trim_end_matches(['\r', '\n']).to_string();
    if password.is_empty() {
        return Err("no password was provided on stdin".to_string().into());
    }
    let reference = dbcanon_notify::SecretRef::new(args.service.clone(), args.account.clone());
    dbcanon_notify::KeyringSecretStore.store(&reference, &password)?;
    println!(
        "stored {}/{} in the system keyring",
        args.service, args.account
    );
    Ok(())
}

fn find_project_rules_dir(project_dir: &Path) -> Option<PathBuf> {
    let dot_rules = project_dir.join(".dbcanon").join("rules");
    if dot_rules.exists() {
        return Some(dot_rules);
    }
    let plain_rules = project_dir.join("rules");
    if plain_rules.exists() {
        return Some(plain_rules);
    }
    None
}

fn collect_weekly_health_input(project_dir: &Path) -> Result<WeeklyHealthInput, PatrolErrorBox> {
    let paths = ProjectPaths::new(project_dir);
    let snapshot = paths.annotated_snapshot()?;
    let registry = paths.load_registry().ok();
    let governance = paths.load_governance().ok();

    let total_tables = snapshot.catalog.tables.len();
    let mut total_columns = 0usize;
    let mut documented_columns = 0usize;
    let mut l1_tables = 0usize;
    let mut l2_tables = 0usize;
    let mut l3_tables = 0usize;
    let mut l4_tables = 0usize;
    let mut confirmed_pii = 0usize;
    let mut suspected_pii = 0usize;

    for table in &snapshot.catalog.tables {
        let column_names: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
        match effective_table_security_level(&table.name, &column_names, governance.as_ref()) {
            Some(SecurityLevel::L1) => l1_tables += 1,
            Some(SecurityLevel::L2) => l2_tables += 1,
            Some(SecurityLevel::L3) => l3_tables += 1,
            Some(SecurityLevel::L4) => l4_tables += 1,
            None => {}
        }
        for col in &table.columns {
            total_columns += 1;
            if col
                .comment
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty())
            {
                documented_columns += 1;
            }
            let effective = resolve_column_governance(&table.name, &col.name, governance.as_ref());
            match effective.pii_state {
                Some(PiiState::Confirmed) => confirmed_pii += 1,
                Some(PiiState::Suspected) => suspected_pii += 1,
                _ => {}
            }
        }
    }

    let coverage_pct = dbcanon_core::gate::round_pct_1dec(documented_columns, total_columns, 100.0);
    let open_issues = registry
        .as_ref()
        .map(|reg| {
            reg.issues
                .iter()
                .filter(|issue| {
                    !issue
                        .evidence
                        .iter()
                        .any(|entry| entry.kind == "issue_resolution")
                })
                .count()
        })
        .unwrap_or(0);

    let mut trend = Vec::new();
    let archive_dir = project_dir.join(DEFAULT_ARCHIVE_DIR);
    if archive_dir.is_dir() {
        if let Ok(store) = ArchiveStore::open(&archive_dir) {
            let entries = store.entries();
            let start = entries.len().saturating_sub(12);
            for entry in &entries[start..] {
                let date = if entry.created_at.len() >= 10 {
                    entry.created_at[..10].to_string()
                } else {
                    entry.id.clone()
                };
                let entry_cov = entry
                    .metrics
                    .as_ref()
                    .map(|m| m.comment_coverage_pct)
                    .unwrap_or(0.0);
                let entry_issues = entry
                    .metrics
                    .as_ref()
                    .map(|m| m.open_issues)
                    .unwrap_or(entry.issue_count);
                trend.push(WeeklyTrendPoint {
                    date,
                    coverage_pct: entry_cov,
                    open_issues: entry_issues,
                });
            }
        }
    }

    let open_ai_requests = request_counts(&paths.root)
        .map(|counts| counts.open)
        .unwrap_or(0);

    let field_standards_score_pct = audit_field_standards(&snapshot.catalog, None).score_pct;

    let (custom_rule_errors, custom_rule_warnings) = match find_project_rules_dir(project_dir) {
        Some(rules_dir) => match load_rulepack_path(&rules_dir) {
            Ok(rulepacks) if !rulepacks.is_empty() => {
                let report = evaluate_rulepacks(&rulepacks, &snapshot, governance.as_ref());
                (report.error_count, report.warning_count)
            }
            _ => (0, 0),
        },
        None => (0, 0),
    };

    let (top_hub_tables, orphan_tables_count) = if lineage_store_paths(project_dir).root().is_dir()
    {
        match load_project_lineage_graphs(project_dir) {
            Ok(graphs) if !graphs.is_empty() => {
                let annotations = paths.load_project_annotations().ok();
                let plan = compute_lineage_feedback(
                    &graphs,
                    &snapshot,
                    governance.as_ref(),
                    annotations.as_deref(),
                );
                let orphans = plan
                    .table_profiles
                    .iter()
                    .filter(|p| p.role == TableLineageRole::Orphan)
                    .count();
                let mut hubs: Vec<_> = plan
                    .table_profiles
                    .iter()
                    .filter(|p| p.role == TableLineageRole::Hub)
                    .collect();
                hubs.sort_by(|a, b| {
                    let deg_a = a.upstream_count.saturating_add(a.downstream_count);
                    let deg_b = b.upstream_count.saturating_add(b.downstream_count);
                    deg_b.cmp(&deg_a).then_with(|| a.table.cmp(&b.table))
                });
                let top_hubs = hubs.into_iter().take(10).map(|p| p.table.clone()).collect();
                (top_hubs, orphans)
            }
            _ => (Vec::new(), 0),
        }
    } else {
        (Vec::new(), 0)
    };

    let project_name = project_dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "dbcanon-project".to_string());

    Ok(WeeklyHealthInput {
        project_name,
        generated_at_utc: iso8601_utc(std::time::SystemTime::now()),
        total_tables,
        total_columns,
        documented_columns,
        coverage_pct,
        open_issues,
        l1_tables,
        l2_tables,
        l3_tables,
        l4_tables,
        confirmed_pii,
        suspected_pii,
        open_ai_requests,
        field_standards_score_pct,
        custom_rule_errors,
        custom_rule_warnings,
        trend,
        top_hub_tables,
        orphan_tables_count,
    })
}

fn generate_report(args: PatrolReportArgs) -> Result<(), PatrolErrorBox> {
    let lang = ExportLang::parse(&args.lang)?;
    let format = args.format.trim().to_ascii_lowercase();
    let project_dir = Path::new(args.project.trim());
    let input = collect_weekly_health_input(project_dir)?;
    let rendered = match format.as_str() {
        "md" | "markdown" => render_weekly_report_markdown(&input, lang),
        "html" => render_weekly_report_html(&input, lang),
        other => {
            return Err(format!("unsupported report format '{other}'; expected md or html").into());
        }
    };

    if let Some(out_path) = &args.out {
        let target = Path::new(out_path);
        if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        fs::write(target, &rendered)?;
        println!("report written to {}", target.display());
    } else {
        print!("{rendered}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_core::project::{ProjectMeta, StoredSqlDocuments};
    use dbcanon_types::{Catalog, ColumnMeta, DriverKind, TableMeta};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_project_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "dbcanon-patrol-report-{label}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn patrol_report_generates_markdown_and_offline_html() {
        let root = temp_project_dir("basic");
        let paths = ProjectPaths::new(&root);
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                foreign_keys: Default::default(),
                tables: vec![TableMeta {
                    name: "dwd_orders".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Orders fact".to_string()),
                    columns: vec![
                        ColumnMeta {
                            name: "order_id".to_string(),
                            data_type: "BIGINT".to_string(),
                            nullable: false,
                            comment: Some("Order ID".to_string()),
                            primary_key: true,
                            unique: true,
                            comment_source: Some("source_db".to_string()),
                        },
                        ColumnMeta {
                            name: "buyer_phone".to_string(),
                            data_type: "VARCHAR".to_string(),
                            nullable: true,
                            comment: None,
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                    ],
                }],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        paths
            .save_scan_inputs(
                &ProjectMeta::new(DriverKind::Sqlite),
                &snapshot,
                &StoredSqlDocuments::default(),
            )
            .unwrap();

        let md_path = root.join("out").join("weekly.md");
        generate_report(PatrolReportArgs {
            project: root.to_string_lossy().into_owned(),
            format: "md".to_string(),
            lang: "zh".to_string(),
            out: Some(md_path.to_string_lossy().into_owned()),
        })
        .unwrap();
        let md = fs::read_to_string(&md_path).unwrap();
        assert!(md.contains("数据治理健康度周报"));
        assert!(md.contains("50.0% (1/2)"));

        let html_path = root.join("out").join("weekly.html");
        generate_report(PatrolReportArgs {
            project: root.to_string_lossy().into_owned(),
            format: "html".to_string(),
            lang: "en".to_string(),
            out: Some(html_path.to_string_lossy().into_owned()),
        })
        .unwrap();
        let html = fs::read_to_string(&html_path).unwrap();
        assert!(html.contains("Governance Health Weekly Report"));
        assert!(html.contains("@media print"));
        assert!(!html.contains("http://"));
        assert!(!html.contains("https://"));
        assert!(!html.contains("//"));

        let _ = fs::remove_dir_all(&root);
    }
}
