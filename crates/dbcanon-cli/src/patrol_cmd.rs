use std::fs;
use std::io::{self, BufRead};
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use dbcanon_core::application::ApplicationService;
use dbcanon_core::assets::build_semantic_annotations;
use dbcanon_core::project::{fold_source_failures, ProjectPaths};
use dbcanon_export::registry::RegistryDocument;
use dbcanon_notify::{render, Dispatcher, MessageContext, NotificationDigest, NotifyConfig};
use dbcanon_patrol::{
    commit_archive, new_issue_count, structural_changes, ArchiveStore, CommitContext,
    GitCommitOptions, GitOutcome, RecordRequest, DEFAULT_ARCHIVE_DIR, DEFAULT_RETAIN,
};
use dbcanon_types::changeset::ChangeSet;
use dbcanon_types::{ExportLang, ScanSnapshot};

use crate::connection_args::{
    registered_driver_factories, unknown_driver_message, ScanConnectionArgs,
};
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
