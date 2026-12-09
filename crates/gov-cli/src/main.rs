use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::sync::Arc;

use clap::{Parser, Subcommand};
use gov_core::application::{ApplicationService, PipelineOutput};
use gov_core::assets::{
    build_semantic_annotations, generate_assets, import_knowledge, AssetGeneration, AssetRequest,
};
use gov_core::concept::{ConceptAnalysisReport, ManualConfirmation};
use gov_core::project::{
    fold_source_failures, ProjectConnection, ProjectMeta, ProjectPaths, SqlSourceFailure,
    StoredSqlDocuments,
};
use gov_drivers::dialect_name;
use gov_export::fixes::FixDialect;
use gov_core::annotations::{load_annotations, load_annotations_if_present};
use gov_core::changeset::{compare_registries, compare_snapshots, render_changeset_markdown};
use gov_export::registry::{parse_registry_json, parse_registry_yaml, RegistryDocument};
use gov_export::BundleOptions;
use gov_types::assets::{SOURCE_CONNECTION, SOURCE_SNAPSHOT_FILE};
use gov_types::{
    AssetStatus, ColumnRef, ConnectionConfig, ConnectionTarget, DriverKind, Evidence, FieldMapping,
    GovError, ScanSnapshot, SourceKind, SqlDocument,
};

#[cfg(feature = "ai")]
mod eval;
#[cfg(feature = "ai")]
use gov_core::ask::AskResult;
#[cfg(feature = "ai")]
use gov_types::QueryLimits;

const DEFAULT_CONNECTION_NAME: &str = "cli-scan";
#[cfg(any(feature = "ai", test))]
const DEFAULT_ASK_CONNECTION_NAME: &str = "cli-ask";

#[derive(Debug, Parser)]
#[command(name = "gov", version, about = "Local semantic governance workbench")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    #[command(about = "List drivers with real implementations available in this binary.")]
    Drivers,
    #[command(about = "Read a database and print a raw metadata snapshot.")]
    Scan {
        #[arg(
            long,
            value_name = "DRIVER",
            help = "Explicit database type: sqlite or doris. Required unless only a legacy \
                    positional SQLite path is given."
        )]
        driver: Option<String>,
        #[arg(
            value_name = "PROJECT",
            help = "Local SQLite file path (legacy positional project argument)."
        )]
        project: Option<String>,
        #[arg(
            long,
            help = "Database name or local database path; defaults to the positional argument."
        )]
        database: Option<String>,
        #[arg(long, value_enum, default_value_t = OutputFormat::Json, help = "Output format.")]
        format: OutputFormat,
        #[arg(
            long,
            requires = "with_profile",
            help = "Include every column in aggregate profiles; requires --with-profile."
        )]
        all_columns: bool,
        #[arg(
            long,
            help = "Run per-table aggregate profiles (count, distinct, min, max); off by default so a scan reads catalog metadata only and never business rows."
        )]
        with_profile: bool,
        #[arg(long, help = "Remote host; required for the Doris target.")]
        host: Option<String>,
        #[arg(
            long,
            help = "Remote port; Doris uses the FE MySQL protocol port, usually 9030."
        )]
        port: Option<u16>,
        #[arg(
            long,
            help = "Remote user name; required for the Doris target. The password comes from \
                    the GOV_DORIS_PASSWORD environment variable."
        )]
        username: Option<String>,
        #[arg(
            long,
            help = "Connection name handed to the driver factory; defaults to cli-scan."
        )]
        name: Option<String>,
        #[arg(
            long,
            value_name = "DIR",
            help = "Project directory that receives the real scan snapshot, the SQL documents \
                    and the driver dialect, then the registry built by the application service."
        )]
        project_dir: Option<String>,
        #[arg(
            long,
            value_name = "DIR",
            requires = "project_dir",
            help = "Read every .sql file in this directory as a SQL file source; \
                    requires --project-dir."
        )]
        sql_dir: Option<String>,
    },
    #[command(
        about = "Rebuild the delivery bundle of a saved project: registry, issues, dict.html, \
                 fixes and coverage."
    )]
    Report {
        #[arg(
            value_name = "PROJECT_DIR",
            help = "Project directory written by scan --project-dir."
        )]
        project: String,
    },
    #[command(
        about = "List the concepts of the project registry with status, evidence and source."
    )]
    Concepts {
        #[arg(
            value_name = "PROJECT_DIR",
            help = "Project directory holding registry.yaml or registry.json."
        )]
        project: String,
    },
    #[command(
        about = "List the issues of the project registry with severity, evidence and source."
    )]
    Issues {
        #[arg(
            value_name = "PROJECT_DIR",
            help = "Project directory holding registry.yaml or registry.json."
        )]
        project: String,
    },
    #[command(
        about = "Ask one read-only question against the project registry and print the SQL, the \
                 concepts, metrics, sources and the execution result."
    )]
    Ask {
        #[arg(
            value_name = "PROJECT_DIR",
            help = "Project directory written by scan --project-dir."
        )]
        project: String,
        #[arg(
            value_name = "QUESTION",
            help = "Business question translated into one read-only query."
        )]
        question: String,
        #[arg(
            long,
            value_name = "DRIVER",
            help = "Override the recorded database type: sqlite or doris."
        )]
        driver: Option<String>,
        #[arg(
            long,
            help = "Override the recorded database name or local SQLite path."
        )]
        database: Option<String>,
        #[arg(
            long,
            help = "Override the recorded remote host; required for the Doris target."
        )]
        host: Option<String>,
        #[arg(
            long,
            help = "Override the recorded remote port; Doris usually uses 9030."
        )]
        port: Option<u16>,
        #[arg(
            long,
            help = "Override the recorded remote user; the password comes from \
                    the GOV_DORIS_PASSWORD environment variable."
        )]
        username: Option<String>,
    },
    #[command(
        about = "Run an evaluation case file and report valid cases, passes, failures and accuracy."
    )]
    Eval {
        #[arg(
            value_name = "PROJECT_DIR",
            help = "Project directory holding registry.yaml or registry.json."
        )]
        project: String,
        #[arg(
            value_name = "CASES_FILE",
            help = "JSON or YAML file with an evaluation case list."
        )]
        cases: String,
    },
    #[command(
        about = "Confirm a field-to-concept mapping by hand and save it in the project registry."
    )]
    Confirm {
        #[arg(
            value_name = "PROJECT_DIR",
            help = "Project directory holding registry.yaml or registry.json."
        )]
        project: String,
        #[arg(
            long,
            value_name = "TABLE",
            help = "Table name of the field to confirm."
        )]
        table: String,
        #[arg(
            long,
            value_name = "COLUMN",
            help = "Column name of the field to confirm."
        )]
        column: String,
        #[arg(
            long = "concept-id",
            value_name = "CONCEPT_ID",
            help = "Concept id the field maps to; list ids with gov concepts."
        )]
        concept_id: String,
        #[arg(
            long,
            value_name = "NOTE",
            help = "Optional note stored as manual confirmation evidence."
        )]
        note: Option<String>,
    },
    #[command(
        about = "Generate the digital asset package: registry, field inventory, gaps, manifest and the Markdown knowledge base."
    )]
    Assets {
        #[command(subcommand)]
        command: AssetsCommand,
    },
}

#[derive(Debug, Subcommand)]
enum AssetsCommand {
    #[command(
        about = "One call: scan or load metadata, build the semantic registry, the field inventory, the gap analysis, the manifest and the Markdown knowledge base."
    )]
    Generate {
        #[arg(
            long,
            value_name = "FILE",
            conflicts_with_all = ["driver", "database", "host", "port", "username", "connection", "connection_profile", "sql_dir", "all_columns", "with_profile"],
            help = "Scan snapshot JSON written by gov scan; use it when no database connection is available."
        )]
        snapshot: Option<String>,
        #[arg(
            long,
            value_name = "DIR",
            help = "Output directory; it must not exist or be empty."
        )]
        out: String,
        #[arg(
            long,
            value_name = "DRIVER",
            help = "Database type for a live scan: sqlite or doris."
        )]
        driver: Option<String>,
        #[arg(
            long,
            value_name = "DATABASE",
            help = "Database name or local SQLite path for a live scan."
        )]
        database: Option<String>,
        #[arg(long, help = "Remote host for a live scan.")]
        host: Option<String>,
        #[arg(long, help = "Remote port for a live scan.")]
        port: Option<u16>,
        #[arg(long, help = "Remote user name for a live scan.")]
        username: Option<String>,
        #[arg(
            long,
            value_name = "NAME",
            help = "Connection name recorded in the manifest."
        )]
        connection: Option<String>,
        #[arg(
            long,
            value_name = "FILE",
            conflicts_with_all = ["snapshot", "driver", "database", "host", "port", "username", "connection", "sql_dir"],
            help = "Connection profile JSON file (driver/db_type, host, port, database, username, display name); the password comes from the driver environment variable."
        )]
        connection_profile: Option<String>,
        #[arg(
            long,
            value_name = "DIR",
            help = "Read every .sql file in this directory as a SQL file source."
        )]
        sql_dir: Option<String>,
        #[arg(
            long,
            requires = "with_profile",
            help = "Include every column in aggregate profiles during a live scan; requires --with-profile."
        )]
        all_columns: bool,
        #[arg(
            long,
            help = "Run per-table aggregate profiles; off by default so one-click generation reads only catalog metadata, not business rows."
        )]
        with_profile: bool,
        #[arg(
            long,
            help = "Put tmp/test/TASHER style temporary objects into the priority gap list."
        )]
        include_temporary: bool,
        #[arg(
            long,
            value_name = "FILE",
            help = "External annotations YAML merged by priority: source comment > human confirmation > AI suggestion; never overrides source facts, only fills display and dictionary."
        )]
        annotations: Option<String>,
    },
    #[command(
        about = "Import a Markdown knowledge base directory and rebuild a gov registry, manifest and asset package from it."
    )]
    ImportKb {
        #[arg(
            long = "kb",
            value_name = "DIR",
            help = "Knowledge base directory holding README.md, NAVIGATION.md, dictionary.md, gaps.md and tables/."
        )]
        kb: String,
        #[arg(
            long,
            value_name = "DIR",
            help = "Output directory; it must not exist or be empty."
        )]
        out: String,
    },
    #[command(
        about = "Compare two scan snapshots or two registries and write a review-only change set; nothing is applied automatically."
    )]
    Compare {
        #[arg(long, value_name = "FILE", help = "Base snapshot.json or registry.yaml/json.")]
        from: String,
        #[arg(long, value_name = "FILE", help = "Target snapshot.json or registry.yaml/json.")]
        to: String,
        #[arg(long, value_name = "DIR", help = "Output directory for changeset.json and changeset.md; when omitted the change set is printed.")]
        out: Option<String>,
    },
    #[command(
        about = "Resolve external annotations against a scan snapshot and write an annotation report with source, confidence and confirmation state."
    )]
    Annotations {
        #[arg(long, value_name = "FILE", help = "Scan snapshot.json produced by gov scan or assets generate.")]
        snapshot: String,
        #[arg(long, value_name = "FILE", help = "Annotations YAML with human and AI comments.")]
        annotations: String,
        #[arg(long, value_name = "DIR", help = "Output directory for annotation-report.json and .md; when omitted the report is printed.")]
        out: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum OutputFormat {
    Json,
    Text,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionProfile {
    #[serde(alias = "db_type", alias = "db-type")]
    pub driver: Option<String>,
    pub database: Option<String>,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub username: Option<String>,
    #[serde(alias = "display_name", alias = "display-name")]
    pub name: Option<String>,
}

impl ConnectionProfile {
    fn into_config(self) -> Result<ConnectionConfig, String> {
        let driver = match self.driver.as_deref() {
            Some(value) => DriverKind::parse(value).map_err(|error| error.to_string())?,
            None => return Err("connection profile is missing driver/db_type".to_string()),
        };
        let database = match self.database {
            Some(value) if !value.trim().is_empty() => value,
            _ => return Err("connection profile is missing database".to_string()),
        };
        let name = self
            .name
            .unwrap_or_else(|| DEFAULT_CONNECTION_NAME.to_string());
        Ok(ConnectionConfig {
            name,
            db_type: driver,
            database: Some(database),
            host: self.host,
            port: self.port,
            username: self.username,
        })
    }
}

fn load_connection_profile(path: &str) -> Result<ConnectionProfile, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("connection profile not found: {path}: {error}"))?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| format!("connection profile is not valid JSON: {path}: {error}"))?;
    if let serde_json::Value::Object(fields) = &value {
        for field in fields.keys() {
            let lowered = field.to_ascii_lowercase();
            if matches!(lowered.as_str(), "password" | "passwd" | "pwd" | "secret") {
                return Err(format!(
                    "connection profile must not contain a {field} field: {path}; supply the password through the driver environment variable instead"
                ));
            }
        }
    }
    serde_json::from_value(value)
        .map_err(|error| format!("connection profile has invalid fields: {path}: {error}"))
}

#[derive(Debug, Clone, Default)]
struct ScanConnectionArgs {
    driver: Option<String>,
    project: Option<String>,
    database: Option<String>,
    host: Option<String>,
    port: Option<u16>,
    username: Option<String>,
    name: Option<String>,
}

impl ScanConnectionArgs {
    fn into_config(self) -> Result<ConnectionConfig, String> {
        let database = self.database.clone().or(self.project.clone()).ok_or_else(|| {
            "scan requires a database: pass a positional path or database name, or use --database"
                .to_string()
        })?;
        let db_type = self.resolve_db_type()?;
        Ok(ConnectionConfig {
            name: self
                .name
                .unwrap_or_else(|| DEFAULT_CONNECTION_NAME.to_string()),
            db_type,
            database: Some(database),
            host: self.host,
            port: self.port,
            username: self.username,
        })
    }

    fn resolve_db_type(&self) -> Result<DriverKind, String> {
        match self.driver.as_deref() {
            Some(value) => DriverKind::parse(value).map_err(|error| error.to_string()),
            None => {
                let legacy_local_path = self.project.is_some()
                    && self.database.is_none()
                    && self.host.is_none()
                    && self.port.is_none()
                    && self.username.is_none();
                if legacy_local_path {
                    Ok(DriverKind::Sqlite)
                } else {
                    Err(
                        "scan requires an explicit database type: pass --driver sqlite or --driver doris; only a legacy positional SQLite path implies sqlite"
                            .to_string(),
                    )
                }
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
struct AskConnectionArgs {
    #[cfg_attr(not(any(feature = "ai", test)), allow(dead_code))]
    driver: Option<String>,
    database: Option<String>,
    host: Option<String>,
    port: Option<u16>,
    username: Option<String>,
}

#[cfg(any(feature = "ai", test))]
impl AskConnectionArgs {
    fn resolve(
        self,
        recorded: Option<ProjectConnection>,
        project_db_type: DriverKind,
    ) -> Result<ConnectionConfig, String> {
        let driver = match self.driver.as_deref() {
            Some(value) => Some(DriverKind::parse(value).map_err(|error| error.to_string())?),
            None => None,
        };
        let mut config = match recorded {
            Some(recorded) => recorded.config,
            None => ConnectionConfig {
                name: DEFAULT_ASK_CONNECTION_NAME.to_string(),
                db_type: driver.unwrap_or(project_db_type),
                database: None,
                host: None,
                port: None,
                username: None,
            },
        };
        if let Some(driver) = driver {
            config.db_type = driver;
        }
        if let Some(database) = self.database {
            config.database = Some(database);
        }
        if let Some(host) = self.host {
            config.host = Some(host);
        }
        if self.port.is_some() {
            config.port = self.port;
        }
        if let Some(username) = self.username {
            config.username = Some(username);
        }
        if config
            .database
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .is_empty()
        {
            return Err(
                "no database connection recorded for this project: rerun gov scan with --project-dir <project-dir> to record it, or pass --database to ask".to_string(),
            );
        }
        if config.name.trim().is_empty() {
            config.name = DEFAULT_ASK_CONNECTION_NAME.to_string();
        }
        Ok(config)
    }
}

#[cfg(any(not(feature = "ai"), test))]
fn ai_disabled_message(command: &str) -> String {
    format!(
        "{command} requires the ai feature: rebuild with cargo run -p gov-cli --features ai and set GOV_MODEL_BASE_URL, GOV_MODEL_API_KEY and GOV_MODEL_NAME; scan, report, concepts, issues and confirm work without a model"
    )
}

type CliResult = Result<(), Box<dyn std::error::Error>>;

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("gov: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn build_runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
}

fn run() -> CliResult {
    let cli = Cli::parse();
    let runtime = build_runtime()?;
    match cli.command {
        None => println!("gov: use --help to list commands"),
        Some(Command::Drivers) => print_drivers(),
        Some(Command::Scan {
            driver,
            project,
            database,
            format,
            all_columns,
            with_profile,
            host,
            port,
            username,
            name,
            project_dir,
            sql_dir,
        }) => {
            let target = ConnectionTarget {
                config: ScanConnectionArgs {
                    driver,
                    project,
                    database,
                    host,
                    port,
                    username,
                    name,
                }
                .into_config()?,
            };
            run_scan(
                &runtime,
                target,
                format,
                all_columns,
                with_profile,
                project_dir,
                sql_dir,
            )?;
        }
        Some(Command::Report { project }) => report_command(&project)?,
        Some(Command::Concepts { project }) => concepts_command(&project)?,
        Some(Command::Issues { project }) => issues_command(&project)?,
        Some(Command::Ask {
            driver,
            project,
            question,
            database,
            host,
            port,
            username,
        }) => ask_entry(
            &runtime,
            &project,
            &question,
            AskConnectionArgs {
                driver,
                database,
                host,
                port,
                username,
            },
        )?,
        Some(Command::Eval { project, cases }) => eval_entry(&runtime, &project, &cases)?,
        Some(Command::Confirm {
            project,
            table,
            column,
            concept_id,
            note,
        }) => confirm_command(&project, &table, &column, &concept_id, note.as_deref())?,
        Some(Command::Assets { command }) => match command {
            AssetsCommand::Generate {
                snapshot,
                out,
                connection_profile,
                driver,
                database,
                host,
                port,
                username,
                connection,
                sql_dir,
                all_columns,
                with_profile,
                include_temporary,
                annotations,
            } => assets_generate_command(
                &runtime,
                snapshot,
                &out,
                connection_profile,
                ScanConnectionArgs {
                    driver,
                    project: None,
                    database,
                    host,
                    port,
                    username,
                    name: connection,
                },
                sql_dir,
                all_columns,
                with_profile,
                include_temporary,
                annotations,
            )?,
            AssetsCommand::ImportKb { kb, out } => assets_import_command(&kb, &out)?,
            AssetsCommand::Compare { from, to, out } => {
                assets_compare_command(&from, &to, out.as_deref())?
            }
            AssetsCommand::Annotations {
                snapshot,
                annotations,
                out,
            } => assets_annotations_command(&snapshot, &annotations, out.as_deref())?,
        },
    }
    Ok(())
}

fn run_scan(
    runtime: &tokio::runtime::Runtime,
    target: ConnectionTarget,
    format: OutputFormat,
    all_columns: bool,
    with_profile: bool,
    project_dir: Option<String>,
    sql_dir: Option<String>,
) -> CliResult {
    validate_scan_scope(project_dir.as_deref(), sql_dir.as_deref())?;
    let driver = target.config.db_type;
    if !gov_drivers::has_driver(driver) {
        return Err(unknown_driver_message(&target).into());
    }
    let factories = registered_driver_factories();
    let snapshot = if with_profile {
        runtime.block_on(gov_core::scan::scan_snapshot(
            &target,
            &factories,
            all_columns,
        ))?
    } else {
        runtime.block_on(gov_core::scan::scan_metadata_snapshot(&target, &factories))?
    };
    match format {
        OutputFormat::Json => println!("{}", serde_json::to_string_pretty(&snapshot)?),
        OutputFormat::Text => print_text(&snapshot),
    }
    if let Some(directory) = project_dir {
        persist_project_scan(
            &directory,
            driver,
            &snapshot,
            sql_dir.as_deref(),
            &target.config,
        )?;
    }
    Ok(())
}

fn validate_scan_scope(project_dir: Option<&str>, sql_dir: Option<&str>) -> Result<(), String> {
    if sql_dir.is_some() && project_dir.is_none() {
        return Err(
            "scan --sql-dir requires --project-dir: SQL documents are stored and scanned inside a \
             project directory"
                .to_string(),
        );
    }
    Ok(())
}

fn unknown_driver_message(target: &ConnectionTarget) -> String {
    format!(
        "db_type={} has no registered driver in this binary; rebuild with --features doris for a Doris target or --features sqlite for a local file",
        target.config.db_type.as_str()
    )
}
fn persist_project_scan(
    directory: &str,
    driver: DriverKind,
    snapshot: &ScanSnapshot,
    sql_dir: Option<&str>,
    config: &ConnectionConfig,
) -> CliResult {
    let dialect = dialect_name(driver).to_string();
    let documents = match sql_dir {
        Some(path) => read_sql_documents(Path::new(path), &dialect)?,
        None => StoredSqlDocuments::default(),
    };
    let paths = ProjectPaths::new(directory);
    let service = ApplicationService::new();
    let previous = previous_report(&paths, &service)?;
    let project_annotations = paths.load_project_annotations()?;
    let semantic_annotations =
        build_semantic_annotations(&snapshot.catalog, &project_annotations);
    let mut output = service.run_pipeline_with_routine_dialect(
        snapshot,
        &documents.documents,
        &semantic_annotations,
        previous.as_ref(),
        &dialect,
    )?;
    fold_source_failures(&mut output.registry, &documents.failures);
    let meta = ProjectMeta::new(driver);
    paths.save_scan_inputs(&meta, snapshot, &documents)?;
    paths.save_connection(&ProjectConnection::new(config.clone()))?;
    paths.save_registry_replace(&output.registry)?;
    print_project_summary(&paths, &output, &documents, sql_dir);
    Ok(())
}

fn read_sql_documents(directory: &Path, dialect: &str) -> Result<StoredSqlDocuments, GovError> {
    if !directory.is_dir() {
        return Err(GovError::InvalidInput(format!(
            "sql dir not found or not a directory: {}",
            directory.display()
        )));
    }
    let entries = fs::read_dir(directory).map_err(|error| {
        GovError::Io(format!(
            "cannot read sql dir {}: {error}",
            directory.display()
        ))
    })?;
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| {
            GovError::Io(format!(
                "cannot read sql dir {}: {error}",
                directory.display()
            ))
        })?;
        let path = entry.path();
        if path.is_file() && has_sql_extension(&path) {
            files.push(path);
        }
    }
    files.sort();
    let mut stored = StoredSqlDocuments::default();
    for path in files {
        let source_name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let relative_path = path
            .strip_prefix(directory)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        match fs::read_to_string(&path) {
            Ok(text) => stored.documents.push(SqlDocument {
                source_kind: SourceKind::SqlFile,
                source_name,
                relative_path: Some(relative_path),
                dialect: dialect.to_string(),
                text,
            }),
            Err(error) => stored.failures.push(SqlSourceFailure {
                source_name,
                relative_path: Some(relative_path),
                reason: format!("sql file read failed: {error}"),
            }),
        }
    }
    Ok(stored)
}

fn has_sql_extension(path: &Path) -> bool {
    path.extension()
        .map(|extension| extension.eq_ignore_ascii_case("sql"))
        .unwrap_or(false)
}

fn previous_report(
    paths: &ProjectPaths,
    service: &ApplicationService,
) -> Result<Option<ConceptAnalysisReport>, Box<dyn std::error::Error>> {
    if !paths.has_registry() {
        return Ok(None);
    }
    Ok(Some(
        service.confirmed_report_from_registry(&paths.load_registry()?),
    ))
}

fn print_project_summary(
    paths: &ProjectPaths,
    output: &PipelineOutput,
    documents: &StoredSqlDocuments,
    sql_dir: Option<&str>,
) {
    println!("project: {}", paths.root.display());
    println!("registry: {}", paths.registry_yaml_path().display());
    println!("snapshot: {}", paths.snapshot_path().display());
    println!("connection: {}", paths.connection_path().display());
    println!(
        "sql documents: {} from {}",
        documents.documents.len(),
        sql_dir.unwrap_or("no --sql-dir")
    );
    println!("sql read failures: {}", documents.failures.len());
    for failure in &documents.failures {
        println!(
            "  {} ({}): {}",
            failure.source_name,
            failure
                .relative_path
                .as_deref()
                .unwrap_or("no relative path"),
            failure.reason
        );
    }
    println!(
        "concepts: {} metrics: {} issues: {} sources: {} failed documents: {}",
        output.registry.concepts.len(),
        output.registry.metrics.len(),
        output.registry.issues.len(),
        output.registry.sources.len(),
        output.failed_documents.len()
    );
}

#[allow(clippy::too_many_arguments)]
fn assets_generate_command(
    runtime: &tokio::runtime::Runtime,
    snapshot_path: Option<String>,
    out: &str,
    connection_profile: Option<String>,
    connection: ScanConnectionArgs,
    sql_dir: Option<String>,
    all_columns: bool,
    with_profile: bool,
    include_temporary: bool,
    annotations: Option<String>,
) -> CliResult {
    if out.trim().is_empty() {
        return Err("assets generate requires --out <dir>".to_string().into());
    }
    let profile_mode = if snapshot_path.is_some() {
        "snapshot_file"
    } else if with_profile {
        "with_profile"
    } else {
        "metadata_only"
    };
    let (snapshot, documents, dialect, source_kind, source_label) = match snapshot_path {
        Some(path) => {
            let snapshot = read_snapshot_file(Path::new(&path))?;
            (
                snapshot,
                Vec::new(),
                "sqlite".to_string(),
                SOURCE_SNAPSHOT_FILE,
                path,
            )
        }
        None => {
            let config = match connection_profile.as_deref() {
                Some(path) => load_connection_profile(path)?.into_config()?,
                None => connection.into_config()?,
            };
            let target = ConnectionTarget { config };
            if !gov_drivers::has_driver(target.config.db_type) {
                return Err(unknown_driver_message(&target).into());
            }
            let factories = registered_driver_factories();
            let snapshot = if with_profile {
                runtime.block_on(gov_core::scan::scan_snapshot(
                    &target,
                    &factories,
                    all_columns,
                ))?
            } else {
                runtime.block_on(gov_core::scan::scan_metadata_snapshot(&target, &factories))?
            };
            let dialect = dialect_name(target.config.db_type).to_string();
            let documents = match sql_dir.as_deref() {
                Some(directory) => read_sql_documents(Path::new(directory), &dialect)?.documents,
                None => Vec::new(),
            };
            (
                snapshot,
                documents,
                dialect,
                SOURCE_CONNECTION,
                target.config.name.clone(),
            )
        }
    };
    let annotation_entries = match annotations.as_deref() {
        Some(path) => load_annotations(Path::new(path))?,
        None => load_annotations_if_present(Path::new("annotations.yaml"))?,
    };
    let request = AssetRequest {
        snapshot: &snapshot,
        documents: &documents,
        routine_dialect: &dialect,
        source_kind,
        source_label: &source_label,
        notes: vec![format!("scan profile mode: {profile_mode}")],
        include_temporary,
        annotations: &annotation_entries,
    };
    let generation = generate_assets(&request, Path::new(out))?;
    print_asset_summary(&generation);
    Ok(())
}

fn assets_import_command(kb: &str, out: &str) -> CliResult {
    if kb.trim().is_empty() {
        return Err("assets import-kb requires --kb <dir>".to_string().into());
    }
    if out.trim().is_empty() {
        return Err("assets import-kb requires --out <dir>".to_string().into());
    }
    let directory = Path::new(kb);
    if !directory.is_dir() {
        return Err(format!("knowledge base directory not found: {kb}").into());
    }
    let generation = import_knowledge(directory, Path::new(out))?;
    print_asset_summary(&generation);
    Ok(())
}

fn assets_compare_command(from: &str, to: &str, out: Option<&str>) -> CliResult {
    if from.trim().is_empty() || to.trim().is_empty() {
        return Err("assets compare requires --from and --to".to_string().into());
    }
    let changes = if let (Some(from_snapshot), Some(to_snapshot)) =
        (try_snapshot(Path::new(from)), try_snapshot(Path::new(to)))
    {
        compare_snapshots(&from_snapshot, &to_snapshot, from, to)
    } else if let (Some(from_registry), Some(to_registry)) =
        (try_registry(Path::new(from)), try_registry(Path::new(to)))
    {
        compare_registries(&from_registry, &to_registry, from, to)
    } else {
        return Err("compare expects two scan snapshots (snapshot.json) or two registries (registry.yaml/json)"
            .to_string()
            .into());
    };
    let markdown = render_changeset_markdown(&changes);
    let json = serde_json::to_string_pretty(&changes)?;
    match out {
        Some(directory) => {
            let files = [
                ("changeset.json".to_string(), json),
                ("changeset.md".to_string(), markdown),
            ];
            let borrowed: Vec<(&str, &str)> = files
                .iter()
                .map(|(name, body)| (name.as_str(), body.as_str()))
                .collect();
            gov_export::write_directory_atomically(Path::new(directory), &borrowed)?;
            println!("changeset written to {directory}");
        }
        None => {
            println!("{markdown}");
            println!("{json}");
        }
    }
    println!(
        "total: {} added_tables: {} removed_tables: {} type_changes: {} comment_changes: {} review: {}",
        changes.summary.total,
        changes.summary.tables_added,
        changes.summary.tables_removed,
        changes.summary.type_changes,
        changes.summary.comment_changes,
        changes.review.len()
    );
    Ok(())
}

fn assets_annotations_command(
    snapshot_path: &str,
    annotations_path: &str,
    out: Option<&str>,
) -> CliResult {
    let snapshot = read_snapshot_file(Path::new(snapshot_path))?;
    let entries = load_annotations(Path::new(annotations_path))?;
    let rows = gov_core::annotations::annotation_report(&snapshot.catalog, &entries);
    let markdown = gov_core::annotations::render_annotation_report_markdown(&rows);
    let json = serde_json::to_string_pretty(&rows)?;
    match out {
        Some(directory) => {
            let files = [
                ("annotation-report.json".to_string(), json),
                ("annotation-report.md".to_string(), markdown),
            ];
            let borrowed: Vec<(&str, &str)> = files
                .iter()
                .map(|(name, body)| (name.as_str(), body.as_str()))
                .collect();
            gov_export::write_directory_atomically(Path::new(directory), &borrowed)?;
            println!("annotation report written to {directory}");
        }
        None => {
            println!("{markdown}");
            println!("{json}");
        }
    }
    println!(
        "annotations resolved: {} pending_confirmation: {}",
        rows.len(),
        rows.iter().filter(|row| !row.confirmed).count()
    );
    Ok(())
}

fn try_snapshot(path: &Path) -> Option<ScanSnapshot> {
    if !path.is_file() {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str::<ScanSnapshot>(&text).ok()
}

fn try_registry(path: &Path) -> Option<RegistryDocument> {
    if !path.is_file() {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    parse_registry_yaml(&text)
        .or_else(|_| parse_registry_json(&text))
        .ok()
}

fn read_snapshot_file(path: &Path) -> Result<ScanSnapshot, Box<dyn std::error::Error>> {
    if !path.is_file() {
        return Err(format!("scan snapshot not found: {}", path.display()).into());
    }
    let text = fs::read_to_string(path)?;
    let snapshot: ScanSnapshot = serde_json::from_str(&text).map_err(|error| {
        format!(
            "scan snapshot is not valid JSON: {}: {error}",
            path.display()
        )
    })?;
    Ok(snapshot)
}

fn print_asset_summary(generation: &AssetGeneration) {
    let counts = &generation.manifest.counts;
    println!("out: {}", generation.directory.display());
    println!(
        "tables: {} views: {} fields: {}",
        counts.tables, counts.views, counts.fields
    );
    println!(
        "missing table comments: {} missing field comments: {}",
        counts.missing_table_comments, counts.missing_field_comments
    );
    println!(
        "concepts: {} metrics: {} issues: {}",
        counts.concepts, counts.metrics, counts.issues
    );
    println!(
        "actionable gaps: {} review candidates: {} (listed {})",
        counts.gaps, counts.review_candidates, counts.review_candidates_listed
    );
    println!("temporary objects: {}", counts.temporary_objects);
    println!("files: {}", generation.files.len());
    println!(
        "unrepresentable: {} (see manifest.json)",
        generation.manifest.unrepresentable.len()
    );
    println!(
        "registry: {}",
        generation.directory.join("registry.yaml").display()
    );
    println!(
        "manifest: {}",
        generation.directory.join("manifest.json").display()
    );
    println!(
        "knowledge: {}",
        generation.directory.join("knowledge").display()
    );
}

fn report_command(project: &str) -> CliResult {
    let paths = ProjectPaths::new(project);
    if !paths.has_snapshot() {
        return Err(missing_snapshot_message(&paths).into());
    }
    let snapshot = paths.load_snapshot()?;
    let meta = paths.load_meta()?;
    let documents = paths.load_sql_documents()?;
    let service = ApplicationService::new();
    let previous = previous_report(&paths, &service)?;
    let project_annotations = paths.load_project_annotations()?;
    let semantic_annotations =
        build_semantic_annotations(&snapshot.catalog, &project_annotations);
    let mut output = service.run_pipeline_with_routine_dialect(
        &snapshot,
        &documents.documents,
        &semantic_annotations,
        previous.as_ref(),
        meta.dialect_name(),
    )?;
    fold_source_failures(&mut output.registry, &documents.failures);
    paths.save_registry_replace(&output.registry)?;
    let bundle = service
        .export_report_bundle(
            paths.report_dir(),
            &output,
            BundleOptions {
                fix_dialect: FixDialect::for_driver(meta.db_type),
                ..BundleOptions::default()
            },
        )
        .map_err(|error| {
            format!(
                "{error}; remove the existing report directory {} to regenerate it",
                paths.report_dir().display()
            )
        })?;
    println!("report: {}", bundle.directory.display());
    println!("files: {}", bundle.files.len());
    for file in &bundle.files {
        println!(
            "  {}",
            file.file_name().unwrap_or_default().to_string_lossy()
        );
    }
    Ok(())
}

fn concepts_command(project: &str) -> CliResult {
    let paths = ProjectPaths::new(project);
    let registry = load_project_registry(&paths)?;
    print!("{}", concepts_report(&registry));
    Ok(())
}

fn issues_command(project: &str) -> CliResult {
    let paths = ProjectPaths::new(project);
    let registry = load_project_registry(&paths)?;
    print!("{}", issues_report(&registry));
    Ok(())
}

#[cfg(feature = "ai")]
fn ask_entry(
    runtime: &tokio::runtime::Runtime,
    project: &str,
    question: &str,
    connection: AskConnectionArgs,
) -> CliResult {
    if question.trim().is_empty() {
        return Err("ask requires a non-empty question".to_string().into());
    }
    let paths = ProjectPaths::new(project);
    let registry = load_project_registry(&paths)?;
    let meta = paths.load_meta()?;
    let recorded = if paths.has_connection() {
        Some(paths.load_connection()?)
    } else {
        None
    };
    let target = ConnectionTarget {
        config: connection.resolve(recorded, meta.db_type)?,
    };
    if !gov_drivers::has_driver(target.config.db_type) {
        return Err(unknown_driver_message(&target).into());
    }
    let driver = gov_drivers::create_driver(&target)?;
    let service = gov_core::ask::AskService::from_env()
        .map_err(|error| format!("{error}; no model request was sent"))?;
    let answer = runtime.block_on(service.ask(
        &registry,
        question,
        &meta,
        &driver,
        QueryLimits::default(),
    ))?;
    print!("{}", ask_report(&answer));
    Ok(())
}

#[cfg(not(feature = "ai"))]
fn ask_entry(
    _runtime: &tokio::runtime::Runtime,
    _project: &str,
    _question: &str,
    connection: AskConnectionArgs,
) -> CliResult {
    let _ = (
        connection.database,
        connection.host,
        connection.port,
        connection.username,
    );
    Err(ai_disabled_message("ask").into())
}

#[cfg(feature = "ai")]
fn ask_report(answer: &AskResult) -> String {
    let mut out = String::new();
    out.push_str(&format!("question: {}\n", answer.question));
    out.push_str(&format!("dialect: {}\n", answer.dialect));
    out.push_str(&format!("sql: {}\n", answer.sql));
    out.push_str(&format!("concepts: {}\n", answer.concepts.len()));
    for concept in &answer.concepts {
        out.push_str(&format!("  - {} [{}]\n", concept.name, concept.id));
        for evidence in &concept.evidence {
            out.push_str(&format!("    evidence: {evidence}\n"));
        }
    }
    out.push_str(&format!("metrics: {}\n", answer.metrics.len()));
    for metric in &answer.metrics {
        out.push_str(&format!("  - {} = {}\n", metric.name, metric.expression));
        for source in &metric.sources {
            out.push_str(&format!("    source: {source}\n"));
        }
    }
    out.push_str(&format!("sources: {}\n", answer.sources.len()));
    for source in &answer.sources {
        out.push_str(&format!("  - {source}\n"));
    }
    out.push_str(&format!(
        "result: {} row(s) truncated={}\n",
        answer.result.rows.len(),
        answer.result.truncated
    ));
    if !answer.result.columns.is_empty() {
        out.push_str(&format!("columns: {}\n", answer.result.columns.join(", ")));
    }
    for (index, row) in answer.result.rows.iter().enumerate() {
        out.push_str(&format!("  row {}: {}\n", index + 1, row.join(" | ")));
    }
    out
}

#[cfg(feature = "ai")]
fn eval_entry(runtime: &tokio::runtime::Runtime, project: &str, cases_file: &str) -> CliResult {
    let paths = ProjectPaths::new(project);
    let registry = load_project_registry(&paths)?;
    let meta = paths.load_meta()?;
    let cases = eval::load_cases_file(Path::new(cases_file), &registry, meta.dialect_name())?;
    let mut outcome = eval::EvalOutcome::new(&cases);
    if outcome.valid == 0 {
        print!("{}", eval::format_eval_report(&outcome));
        return Err(format!(
            "no valid evaluation cases in {cases_file}; every case needs a non-empty id and question plus expected_sql or expected_result"
        )
        .into());
    }
    let recorded = if paths.has_connection() {
        Some(paths.load_connection()?)
    } else {
        None
    };
    let target = ConnectionTarget {
        config: AskConnectionArgs::default().resolve(recorded, meta.db_type)?,
    };
    if !gov_drivers::has_driver(target.config.db_type) {
        return Err(unknown_driver_message(&target).into());
    }
    let driver = gov_drivers::create_driver(&target)?;
    let service = gov_core::ask::AskService::from_env()
        .map_err(|error| format!("{error}; no model request was sent"))?;
    runtime.block_on(async {
        for case in &cases {
            if eval::invalid_reason(case).is_some() {
                continue;
            }
            let result = match service.execute_case(case, &driver).await {
                Ok(result) => result,
                Err(error) => eval::failed_result(case, error.to_string()),
            };
            outcome.record(result);
        }
    });
    print!("{}", eval::format_eval_report(&outcome));
    Ok(())
}

#[cfg(not(feature = "ai"))]
fn eval_entry(_runtime: &tokio::runtime::Runtime, _project: &str, _cases_file: &str) -> CliResult {
    Err(ai_disabled_message("eval").into())
}

fn confirm_command(
    project: &str,
    table: &str,
    column: &str,
    concept_id: &str,
    note: Option<&str>,
) -> CliResult {
    let paths = ProjectPaths::new(project);
    let mut registry = load_project_registry(&paths)?;
    confirm_registry(&mut registry, table, column, concept_id, note)?;
    paths.save_registry_replace(&registry)?;
    println!(
        "confirmed: {}.{} => {concept_id}",
        table.trim(),
        column.trim()
    );
    println!("registry: {}", paths.registry_yaml_path().display());
    Ok(())
}

fn confirm_registry(
    registry: &mut RegistryDocument,
    table: &str,
    column: &str,
    concept_id: &str,
    note: Option<&str>,
) -> Result<(), String> {
    let table = table.trim();
    let column = column.trim();
    let concept_id = concept_id.trim();
    if table.is_empty() {
        return Err("confirm requires a non-empty --table".to_string());
    }
    if column.is_empty() {
        return Err("confirm requires a non-empty --column".to_string());
    }
    if concept_id.is_empty() {
        return Err("confirm requires a non-empty --concept-id".to_string());
    }
    if !registry
        .concepts
        .iter()
        .any(|concept| concept.id == concept_id)
    {
        return Err(format!(
            "concept not found in registry: {concept_id}; run gov concepts <project-dir> to list concept ids"
        ));
    }
    if !registry
        .field_mappings
        .iter()
        .any(|mapping| mapping.field.table == table && mapping.field.column == column)
    {
        return Err(format!(
            "field not found in registry: {table}.{column}; rescan the project or check the table and column names"
        ));
    }
    let service = ApplicationService::new();
    let mut report = service.confirmed_report_from_registry(registry);
    let confirmation = ManualConfirmation {
        field: ColumnRef {
            table: table.to_string(),
            column: column.to_string(),
        },
        concept_id: concept_id.to_string(),
        note: note.map(str::to_string),
    };
    let applied = service.apply_manual_confirmations(&mut report, &[confirmation]);
    if let Some(failure) = applied
        .iter()
        .find(|item| item.starts_with("field_not_found:"))
    {
        let field = failure
            .trim_start_matches("field_not_found:")
            .replace(':', ".");
        return Err(format!("field not found: {field}"));
    }
    if !applied.iter().any(|item| item.starts_with("confirmed:")) {
        return Err(format!(
            "manual confirmation was not applied for {table}.{column}"
        ));
    }
    registry.concepts = report.concepts;
    registry.field_mappings = report.field_mappings;
    Ok(())
}

fn load_project_registry(
    paths: &ProjectPaths,
) -> Result<RegistryDocument, Box<dyn std::error::Error>> {
    if !paths.has_registry() {
        return Err(missing_registry_message(paths).into());
    }
    Ok(paths.load_registry()?)
}

fn missing_snapshot_message(paths: &ProjectPaths) -> String {
    format!(
        "no scan snapshot in project {}; run: gov scan <database> --project-dir {} \
         [--sql-dir <dir>] and then gov report {}",
        paths.root.display(),
        paths.root.display(),
        paths.root.display()
    )
}

fn missing_registry_message(paths: &ProjectPaths) -> String {
    format!(
        "no registry in project {}; run: gov scan <database> --project-dir {} to build one",
        paths.root.display(),
        paths.root.display()
    )
}

fn concepts_report(registry: &RegistryDocument) -> String {
    let mut out = format!("concepts: {}\n", registry.concepts.len());
    for concept in &registry.concepts {
        out.push_str(&format!(
            "{} [{}] status={} confidence={}\n",
            concept.name,
            concept.id,
            status_label(concept.status),
            confidence_label(concept.confidence)
        ));
        if !concept.aliases.is_empty() {
            out.push_str(&format!("  aliases: {}\n", concept.aliases.join(", ")));
        }
        let mappings: Vec<&FieldMapping> = registry
            .field_mappings
            .iter()
            .filter(|mapping| mapping.concept_id.as_deref() == Some(concept.id.as_str()))
            .collect();
        if mappings.is_empty() {
            out.push_str("  fields: none\n  evidence: none recorded\n");
        } else {
            let fields: Vec<String> = mappings
                .iter()
                .map(|mapping| format!("{}.{}", mapping.field.table, mapping.field.column))
                .collect();
            out.push_str(&format!("  fields: {}\n", fields.join(", ")));
            for mapping in &mappings {
                if mapping.evidence.is_empty() {
                    out.push_str(&format!(
                        "  evidence: none recorded for {}.{}\n",
                        mapping.field.table, mapping.field.column
                    ));
                }
                for evidence in &mapping.evidence {
                    out.push_str(&format!("  evidence: {}\n", evidence_line(evidence)));
                }
            }
        }
    }
    out.push_str(&sources_section(registry));
    out
}

fn issues_report(registry: &RegistryDocument) -> String {
    let mut out = format!("issues: {}\n", registry.issues.len());
    for issue in &registry.issues {
        out.push_str(&format!(
            "{} [{}] severity={} status={} source={}\n",
            issue.id,
            issue.kind,
            issue.severity,
            status_label(issue.status),
            issue.source.as_deref().unwrap_or("none")
        ));
        if issue.evidence.is_empty() {
            out.push_str("  evidence: none recorded\n");
        }
        for evidence in &issue.evidence {
            out.push_str(&format!("  evidence: {}\n", evidence_line(evidence)));
        }
    }
    out.push_str(&sources_section(registry));
    out
}

fn sources_section(registry: &RegistryDocument) -> String {
    let mut out = format!("sources: {}\n", registry.sources.len());
    for source in &registry.sources {
        out.push_str(&format!(
            "  {} [{}] status={} dialect={} path={}\n",
            source.name,
            source_kind_label(source.kind),
            source.status,
            source.dialect.as_deref().unwrap_or("unknown"),
            source.relative_path.as_deref().unwrap_or("none")
        ));
        if let Some(note) = &source.note {
            out.push_str(&format!("    note: {note}\n"));
        }
    }
    out
}

fn source_kind_label(kind: SourceKind) -> &'static str {
    match kind {
        SourceKind::SqlFile => "sql_file",
        SourceKind::DatabaseRoutine => "database_routine",
        SourceKind::FutureAdapter => "future_adapter",
    }
}

fn evidence_line(evidence: &Evidence) -> String {
    format!(
        "[{}] {} score={} source={} data_verified={}",
        evidence.kind,
        evidence.summary,
        evidence
            .score
            .map(|score| format!("{score:.2}"))
            .unwrap_or_else(|| "none".to_string()),
        evidence.source.as_deref().unwrap_or("none"),
        evidence.data_verified
    )
}

fn status_label(status: AssetStatus) -> &'static str {
    match status {
        AssetStatus::Confirmed => "confirmed",
        AssetStatus::Inferred => "inferred",
        AssetStatus::Conflict => "conflict",
        AssetStatus::Pending => "pending",
    }
}

fn confidence_label(confidence: Option<f32>) -> String {
    confidence
        .map(|value| format!("{value:.2}"))
        .unwrap_or_else(|| "none".to_string())
}

fn print_drivers() {
    for info in gov_drivers::driver_infos() {
        println!("{}: {}", info.kind.as_str(), info.description);
    }
}

fn print_text(snapshot: &gov_types::ScanSnapshot) {
    println!("tables/views: {}", snapshot.catalog.tables.len());
    for table in &snapshot.catalog.tables {
        println!(
            "  {} [{}] columns={}",
            table.name,
            table.kind,
            table.columns.len()
        );
    }
    println!("routines: {}", snapshot.routines.len());
    for routine in &snapshot.routines {
        println!(
            "  {} [{}] sql={}",
            routine.name,
            routine.kind,
            if routine.sql.is_some() {
                "yes"
            } else {
                "unavailable"
            }
        );
    }
    println!("profiles: {}", snapshot.profiles.len());
    for profile in &snapshot.profiles {
        println!(
            "  {} columns={} {}",
            profile.table,
            profile.columns.len(),
            profile.unavailable_reason.as_deref().unwrap_or("")
        );
    }
}

fn registered_driver_factories() -> Vec<Arc<dyn gov_driver::DriverFactory>> {
    gov_drivers::factories()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use gov_export::registry::{CoverageInfo, RegistrySource, SCHEMA_VERSION, SOURCE_COVERED};

    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!("gov-cli-{label}-{}-{nanos}", std::process::id()))
    }

    fn sample_snapshot() -> ScanSnapshot {
        ScanSnapshot {
            catalog: gov_types::Catalog {
                tables: vec![gov_types::TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![gov_types::ColumnMeta {
                        name: "amount".to_string(),
                        data_type: "DECIMAL".to_string(),
                        nullable: true,
                        comment: Some("金额".to_string()),
                        primary_key: false,
                        unique: false,
                        comment_source: None,
                    }],
                }],
            },
            routines: Vec::new(),
            profiles: vec![gov_types::TableProfile {
                table: "orders".to_string(),
                columns: Vec::new(),
                unavailable_reason: None,
            }],
        }
    }

    fn sql_document(name: &str, text: &str) -> SqlDocument {
        SqlDocument {
            source_kind: SourceKind::SqlFile,
            source_name: name.to_string(),
            relative_path: Some(format!("{name}.sql")),
            dialect: "sqlite".to_string(),
            text: text.to_string(),
        }
    }

    fn sample_registry() -> RegistryDocument {
        RegistryDocument {
            schema_version: SCHEMA_VERSION.to_string(),
            concepts: vec![gov_types::Concept {
                id: "c1".to_string(),
                name: "客户编号".to_string(),
                kind: "concept".to_string(),
                entity: None,
                definition: None,
                aliases: vec!["会员编号".to_string()],
                status: AssetStatus::Confirmed,
                confidence: Some(0.81),
            }],
            field_mappings: vec![FieldMapping {
                field: gov_types::ColumnRef {
                    table: "orders".to_string(),
                    column: "customer_no".to_string(),
                },
                concept_id: Some("c1".to_string()),
                status: AssetStatus::Inferred,
                confidence: Some(0.7),
                evidence: vec![Evidence {
                    kind: "comment".to_string(),
                    summary: "客户ID".to_string(),
                    source: Some("orders.customer_no".to_string()),
                    score: Some(0.9),
                    data_verified: false,
                }],
            }],
            metrics: Vec::new(),
            issues: vec![gov_types::Issue {
                id: "issue_1".to_string(),
                kind: "sql_parse_failure".to_string(),
                severity: "high".to_string(),
                evidence: vec![Evidence {
                    kind: "parse".to_string(),
                    summary: "unexpected token".to_string(),
                    source: Some("broken_report".to_string()),
                    score: None,
                    data_verified: false,
                }],
                status: AssetStatus::Pending,
                source: Some("broken_report".to_string()),
            }],
            sources: vec![RegistrySource::from_document(
                &sql_document("monthly_report", "SELECT 1;"),
                SOURCE_COVERED,
                None,
            )],
            coverage: CoverageInfo::default(),
        }
    }

    #[test]
    fn sql_dir_reads_sql_files_with_relative_paths_and_dialect() {
        let root = temp_dir("sql-dir");
        let directory = root.join("queries");
        fs::create_dir_all(&directory).unwrap();
        fs::write(
            directory.join("a_report.sql"),
            "SELECT SUM(amount) AS sales_amount FROM orders;",
        )
        .unwrap();
        fs::write(
            directory.join("b_report.SQL"),
            "SELECT COUNT(*) AS order_count FROM orders;",
        )
        .unwrap();
        fs::write(directory.join("notes.txt"), "not sql").unwrap();
        fs::write(directory.join("broken.sql"), [0xffu8, 0xfe, 0x00]).unwrap();

        let stored = read_sql_documents(&directory, "sqlite").unwrap();
        assert_eq!(stored.documents.len(), 2);
        let names: Vec<&str> = stored
            .documents
            .iter()
            .map(|document| document.source_name.as_str())
            .collect();
        assert_eq!(names, vec!["a_report", "b_report"]);
        assert!(stored
            .documents
            .iter()
            .all(|document| document.source_kind == SourceKind::SqlFile));
        assert!(stored
            .documents
            .iter()
            .all(|document| document.dialect == "sqlite"));
        assert_eq!(
            stored.documents[0].relative_path.as_deref(),
            Some("a_report.sql")
        );
        assert_eq!(
            stored.documents[1].relative_path.as_deref(),
            Some("b_report.SQL")
        );
        assert_eq!(stored.failures.len(), 1);
        assert_eq!(stored.failures[0].source_name, "broken");
        assert_eq!(
            stored.failures[0].relative_path.as_deref(),
            Some("broken.sql")
        );
        assert!(stored.failures[0].reason.contains("read failed"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn missing_sql_dir_is_an_explicit_error() {
        let root = temp_dir("sql-dir-missing");
        let error = read_sql_documents(&root.join("absent"), "sqlite").unwrap_err();
        let message = error.to_string();
        assert!(message.contains("sql dir not found"), "{message}");
        assert!(message.contains("absent"), "{message}");
    }

    #[test]
    fn sql_dir_pointing_at_a_file_is_rejected() {
        let root = temp_dir("sql-dir-file");
        fs::create_dir_all(&root).unwrap();
        let file = root.join("only.sql");
        fs::write(&file, "SELECT 1;").unwrap();
        let error = read_sql_documents(&file, "sqlite").unwrap_err();
        assert!(error.to_string().contains("sql dir not found"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn sql_dir_without_project_dir_is_rejected() {
        let error = validate_scan_scope(None, Some("queries")).unwrap_err();
        assert!(error.contains("--project-dir"), "{error}");
        assert!(error.contains("--sql-dir"), "{error}");
        assert!(validate_scan_scope(Some("project"), Some("queries")).is_ok());
        assert!(validate_scan_scope(Some("project"), None).is_ok());
        assert!(validate_scan_scope(None, None).is_ok());
    }

    #[test]
    fn saved_project_inputs_land_in_the_project_directory() {
        let root = temp_dir("project-store");
        let paths = ProjectPaths::new(&root);
        let snapshot = sample_snapshot();
        let documents = StoredSqlDocuments {
            documents: vec![sql_document("monthly_report", "SELECT 1;")],
            failures: vec![SqlSourceFailure {
                source_name: "broken_report".to_string(),
                relative_path: Some("broken_report.sql".to_string()),
                reason: "sql file read failed".to_string(),
            }],
        };
        let meta = ProjectMeta::new(DriverKind::Doris);
        assert!(!paths.has_snapshot());
        paths
            .save_scan_inputs(&meta, &snapshot, &documents)
            .unwrap();
        assert!(paths.has_snapshot());
        assert!(root.join("snapshot.json").is_file());
        assert!(root.join("sql_documents.json").is_file());
        assert!(root.join("project.json").is_file());
        assert_eq!(paths.load_snapshot().unwrap(), snapshot);
        assert_eq!(paths.load_meta().unwrap(), meta);
        assert_eq!(paths.load_sql_documents().unwrap(), documents);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn persisted_scan_records_the_read_only_connection_without_a_password() {
        let root = temp_dir("scan-connection");
        let paths = ProjectPaths::new(&root);
        let config = ConnectionConfig {
            name: "cli-scan".to_string(),
            db_type: DriverKind::Sqlite,
            database: Some("fixtures/messy-demo/messy.db".to_string()),
            host: None,
            port: None,
            username: None,
        };
        persist_project_scan(
            &root.to_string_lossy(),
            DriverKind::Sqlite,
            &sample_snapshot(),
            None,
            &config,
        )
        .unwrap();
        let connection = paths.load_connection().unwrap();
        assert_eq!(connection.db_type, DriverKind::Sqlite);
        assert_eq!(connection.config, config);
        let text = fs::read_to_string(paths.connection_path()).unwrap();
        assert!(!text.contains("password"), "{text}");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn report_without_a_snapshot_points_at_the_scan_command() {
        let root = temp_dir("report-missing");
        fs::create_dir_all(&root).unwrap();
        let error = report_command(&root.to_string_lossy()).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("no scan snapshot"), "{message}");
        assert!(message.contains("gov scan"), "{message}");
        assert!(message.contains("--project-dir"), "{message}");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn concepts_and_issues_without_a_registry_do_not_fake_results() {
        let root = temp_dir("registry-missing");
        fs::create_dir_all(&root).unwrap();
        let project = root.to_string_lossy().to_string();
        let concepts = concepts_command(&project).unwrap_err().to_string();
        let issues = issues_command(&project).unwrap_err().to_string();
        assert!(concepts.contains("no registry"), "{concepts}");
        assert!(concepts.contains("gov scan"), "{concepts}");
        assert!(issues.contains("no registry"), "{issues}");
        assert!(issues.contains("gov scan"), "{issues}");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn report_builds_the_full_bundle_from_a_saved_snapshot() {
        let root = temp_dir("report-bundle");
        let paths = ProjectPaths::new(&root);
        let snapshot = sample_snapshot();
        let documents = StoredSqlDocuments {
            documents: vec![sql_document(
                "monthly_report",
                "SELECT SUM(amount) AS sales_amount FROM orders;",
            )],
            failures: vec![SqlSourceFailure {
                source_name: "broken_report".to_string(),
                relative_path: Some("broken_report.sql".to_string()),
                reason: "sql file read failed".to_string(),
            }],
        };
        let meta = ProjectMeta::new(DriverKind::Sqlite);
        paths
            .save_scan_inputs(&meta, &snapshot, &documents)
            .unwrap();

        report_command(&root.to_string_lossy()).unwrap();

        for name in [
            "registry.yaml",
            "registry.json",
            "issues.json",
            "issues.html",
            "dict.html",
            "fixes.md",
            "coverage.json",
            "coverage.html",
        ] {
            let path = paths.report_dir().join(name);
            assert!(path.is_file(), "missing {}", path.display());
        }
        assert!(paths.has_registry());
        let registry = paths.load_registry().unwrap();
        assert!(registry
            .metrics
            .iter()
            .any(|metric| metric.name == "sales_amount"));
        assert!(registry
            .sources
            .iter()
            .any(|source| source.name == "monthly_report" && source.status == SOURCE_COVERED));
        let broken = registry
            .sources
            .iter()
            .find(|source| source.name == "broken_report")
            .expect("read failures must be kept in the registry");
        assert_eq!(broken.status, gov_export::registry::SOURCE_FAILED);
        assert!(registry
            .coverage
            .failures
            .iter()
            .any(|failure| failure.subject == "broken_report"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn concepts_report_shows_name_status_evidence_and_source() {
        let report = concepts_report(&sample_registry());
        assert!(report.contains("concepts: 1"), "{report}");
        assert!(report.contains("客户编号 [c1]"), "{report}");
        assert!(report.contains("status=confirmed"), "{report}");
        assert!(report.contains("confidence=0.81"), "{report}");
        assert!(report.contains("aliases: 会员编号"), "{report}");
        assert!(report.contains("fields: orders.customer_no"), "{report}");
        assert!(report.contains("evidence: [comment] 客户ID"), "{report}");
        assert!(report.contains("source=orders.customer_no"), "{report}");
        assert!(report.contains("monthly_report [sql_file]"), "{report}");
        assert!(report.contains("path=monthly_report.sql"), "{report}");
    }

    #[test]
    fn issues_report_shows_severity_status_and_evidence() {
        let report = issues_report(&sample_registry());
        assert!(report.contains("issues: 1"), "{report}");
        assert!(report.contains("issue_1 [sql_parse_failure]"), "{report}");
        assert!(report.contains("severity=high"), "{report}");
        assert!(report.contains("status=pending"), "{report}");
        assert!(report.contains("source=broken_report"), "{report}");
        assert!(
            report.contains("evidence: [parse] unexpected token"),
            "{report}"
        );
        assert!(report.contains("sources: 1"), "{report}");
    }

    #[test]
    fn fix_dialect_follows_the_project_driver() {
        assert_eq!(
            FixDialect::for_driver(DriverKind::Sqlite),
            FixDialect::Sqlite
        );
        assert_eq!(FixDialect::for_driver(DriverKind::Mysql), FixDialect::Mysql);
        assert_eq!(FixDialect::for_driver(DriverKind::Doris), FixDialect::Mysql);
    }

    #[test]
    fn registered_drivers_match_enabled_features() {
        let kinds: Vec<DriverKind> = registered_driver_factories()
            .iter()
            .map(|factory| factory.kind())
            .collect();
        #[allow(unused_mut)]
        let mut expected = Vec::new();
        #[cfg(feature = "sqlite")]
        expected.push(DriverKind::Sqlite);
        #[cfg(feature = "doris")]
        expected.push(DriverKind::Doris);
        assert_eq!(kinds, expected);
        for info in registered_driver_factories()
            .iter()
            .map(|factory| factory.info())
        {
            assert_eq!(info.name, info.kind.as_str());
            assert!(
                info.description.contains("read-only"),
                "{}",
                info.description
            );
        }
    }

    #[cfg(feature = "doris")]
    #[test]
    fn doris_driver_is_registered_with_the_doris_feature() {
        assert!(registered_driver_factories()
            .iter()
            .map(|factory| factory.kind())
            .any(|kind| kind == DriverKind::Doris));
    }

    #[cfg(not(feature = "doris"))]
    #[test]
    fn doris_driver_is_absent_without_the_doris_feature() {
        assert!(registered_driver_factories()
            .iter()
            .map(|factory| factory.kind())
            .all(|kind| kind != DriverKind::Doris));
    }

    #[test]
    fn the_empty_mysql_shell_is_never_registered() {
        assert!(!gov_drivers::has_driver(DriverKind::Mysql));
        let target = ConnectionTarget {
            config: ConnectionConfig {
                name: "mysql-mirror".to_string(),
                db_type: DriverKind::Mysql,
                database: Some("sales".to_string()),
                host: Some("db.internal".to_string()),
                port: Some(3306),
                username: Some("reader".to_string()),
            },
        };
        let error = gov_drivers::create_driver(&target)
            .err()
            .expect("a mysql target must not reach any registered driver");
        assert!(error.to_string().contains("db_type=mysql"), "{error}");
    }

    #[test]
    fn sqlite_positional_argument_still_builds_a_local_target() {
        let config = ScanConnectionArgs {
            project: Some("fixtures/messy-demo/messy.db".to_string()),
            ..Default::default()
        }
        .into_config()
        .unwrap();
        assert_eq!(config.name, DEFAULT_CONNECTION_NAME);
        assert_eq!(
            config.database.as_deref(),
            Some("fixtures/messy-demo/messy.db")
        );
        assert_eq!(config.host, None);
        assert_eq!(config.port, None);
        assert_eq!(config.username, None);
    }

    #[test]
    fn scan_forwards_doris_fields_to_the_connection_config() {
        let config = ScanConnectionArgs {
            driver: Some("doris".to_string()),
            database: Some("sales".to_string()),
            host: Some("fe.internal".to_string()),
            port: Some(9030),
            username: Some("reader".to_string()),
            name: Some("doris-warehouse".to_string()),
            project: None,
        }
        .into_config()
        .unwrap();
        assert_eq!(config.name, "doris-warehouse");
        assert_eq!(config.database.as_deref(), Some("sales"));
        assert_eq!(config.host.as_deref(), Some("fe.internal"));
        assert_eq!(config.port, Some(9030));
        assert_eq!(config.username.as_deref(), Some("reader"));
    }

    #[test]
    fn explicit_database_wins_over_the_positional_argument() {
        let config = ScanConnectionArgs {
            driver: Some("sqlite".to_string()),
            database: Some("sales".to_string()),
            project: Some("legacy.db".to_string()),
            ..Default::default()
        }
        .into_config()
        .unwrap();
        assert_eq!(config.database.as_deref(), Some("sales"));
    }

    #[test]
    fn scan_requires_a_database() {
        assert!(ScanConnectionArgs::default().into_config().is_err());
    }

    #[cfg(all(feature = "sqlite", feature = "doris"))]
    #[test]
    fn local_path_target_is_claimed_by_sqlite() {
        let target = ConnectionTarget {
            config: ScanConnectionArgs {
                project: Some("fixtures/messy-demo/messy.db".to_string()),
                ..Default::default()
            }
            .into_config()
            .unwrap(),
        };
        assert_eq!(
            gov_drivers::factory_for_target(&target).unwrap().kind(),
            DriverKind::Sqlite
        );
    }

    #[cfg(feature = "doris")]
    #[test]
    fn doris_target_is_claimed_by_the_doris_factory() {
        let target = ConnectionTarget {
            config: ScanConnectionArgs {
                driver: Some("doris".to_string()),
                database: Some("sales".to_string()),
                host: Some("fe.internal".to_string()),
                port: Some(3306),
                username: Some("reader".to_string()),
                name: Some("mysql-mirror".to_string()),
                project: None,
            }
            .into_config()
            .unwrap(),
        };
        assert_eq!(
            gov_drivers::factory_for_target(&target).unwrap().kind(),
            DriverKind::Doris
        );
    }

    #[cfg(feature = "doris")]
    #[test]
    fn doris_target_without_host_or_username_is_rejected() {
        for args in [
            ScanConnectionArgs {
                host: None,
                ..doris_scan_args()
            },
            ScanConnectionArgs {
                username: None,
                ..doris_scan_args()
            },
        ] {
            let target = ConnectionTarget {
                config: args.into_config().unwrap(),
            };
            let factory = gov_drivers::factory_for(DriverKind::Doris).unwrap();
            assert!(factory.create(&target).is_err());
        }
    }

    #[cfg(feature = "doris")]
    fn doris_scan_args() -> ScanConnectionArgs {
        ScanConnectionArgs {
            driver: Some("doris".to_string()),
            database: Some("sales".to_string()),
            host: Some("fe.internal".to_string()),
            port: Some(9030),
            username: Some("reader".to_string()),
            name: Some("doris-warehouse".to_string()),
            project: None,
        }
    }
    #[test]
    fn confirm_persists_a_confirmed_mapping_and_concept() {
        let root = temp_dir("confirm-ok");
        let paths = ProjectPaths::new(&root);
        let mut registry = sample_registry();
        registry.concepts[0].status = AssetStatus::Inferred;
        registry.field_mappings[0].concept_id = None;
        paths.save_registry(&registry).unwrap();

        confirm_command(
            &root.to_string_lossy(),
            "orders",
            "customer_no",
            "c1",
            Some("人工确认"),
        )
        .unwrap();

        let loaded = paths.load_registry().unwrap();
        assert_eq!(loaded.concepts[0].status, AssetStatus::Confirmed);
        let mapping = loaded
            .field_mappings
            .iter()
            .find(|mapping| {
                mapping.field.table == "orders" && mapping.field.column == "customer_no"
            })
            .unwrap();
        assert_eq!(mapping.status, AssetStatus::Confirmed);
        assert_eq!(mapping.concept_id.as_deref(), Some("c1"));
        assert!(mapping.evidence.iter().any(|evidence| {
            evidence.kind == "manual_confirmation" && evidence.summary == "人工确认"
        }));
        let report = concepts_report(&loaded);
        assert!(report.contains("status=confirmed"), "{report}");
        assert!(report.contains("人工确认"), "{report}");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn confirm_rejects_missing_concept_field_and_arguments() {
        let mut registry = sample_registry();
        let concept =
            confirm_registry(&mut registry, "orders", "customer_no", "missing", None).unwrap_err();
        assert!(concept.contains("concept not found"), "{concept}");
        let field = confirm_registry(&mut registry, "orders", "absent", "c1", None).unwrap_err();
        assert!(field.contains("field not found"), "{field}");
        let table = confirm_registry(&mut registry, " ", "customer_no", "c1", None).unwrap_err();
        assert!(table.contains("--table"), "{table}");
        let column = confirm_registry(&mut registry, "orders", "", "c1", None).unwrap_err();
        assert!(column.contains("--column"), "{column}");
        let concept_id =
            confirm_registry(&mut registry, "orders", "customer_no", " ", None).unwrap_err();
        assert!(concept_id.contains("--concept-id"), "{concept_id}");
        assert_eq!(registry.field_mappings[0].status, AssetStatus::Inferred);
    }

    #[test]
    fn ask_connection_uses_recorded_target_and_explicit_overrides() {
        let recorded = ProjectConnection {
            db_type: DriverKind::Doris,
            config: ConnectionConfig {
                name: "recorded".to_string(),
                db_type: DriverKind::Doris,
                database: Some("sales".to_string()),
                host: Some("fe.internal".to_string()),
                port: Some(9030),
                username: Some("reader".to_string()),
            },
        };
        let config = AskConnectionArgs {
            username: Some("other".to_string()),
            port: Some(9031),
            ..Default::default()
        }
        .resolve(Some(recorded), DriverKind::Sqlite)
        .unwrap();
        assert_eq!(config.name, "recorded");
        assert_eq!(config.database.as_deref(), Some("sales"));
        assert_eq!(config.host.as_deref(), Some("fe.internal"));
        assert_eq!(config.port, Some(9031));
        assert_eq!(config.username.as_deref(), Some("other"));
        let fresh = AskConnectionArgs {
            database: Some("local.db".to_string()),
            ..Default::default()
        }
        .resolve(None, DriverKind::Sqlite)
        .unwrap();
        assert_eq!(fresh.name, "cli-ask");
        assert_eq!(fresh.database.as_deref(), Some("local.db"));
    }

    #[test]
    fn ask_without_a_recorded_or_explicit_database_is_rejected() {
        let error = AskConnectionArgs::default()
            .resolve(None, DriverKind::Sqlite)
            .unwrap_err();
        assert!(error.contains("--database"), "{error}");
        assert!(error.contains("gov scan"), "{error}");
        let blank = AskConnectionArgs {
            database: Some("   ".to_string()),
            ..Default::default()
        }
        .resolve(None, DriverKind::Sqlite)
        .unwrap_err();
        assert!(blank.contains("--database"), "{blank}");
    }

    #[test]
    fn ai_feature_hint_names_the_build_flag_and_model_environment() {
        let message = ai_disabled_message("ask");
        assert!(message.contains("--features ai"), "{message}");
        assert!(message.contains("GOV_MODEL_BASE_URL"), "{message}");
        assert!(message.contains("GOV_MODEL_API_KEY"), "{message}");
        assert!(message.contains("GOV_MODEL_NAME"), "{message}");
        assert!(message.contains("confirm"), "{message}");
    }

    #[cfg(feature = "ai")]
    #[test]
    fn ask_report_shows_question_sql_usage_sources_and_result() {
        let answer = AskResult {
            question: "销售额是多少".to_string(),
            sql: "SELECT SUM(amount) FROM orders".to_string(),
            result: gov_types::QueryResult {
                columns: vec!["total".to_string()],
                rows: vec![vec!["42".to_string()]],
                truncated: false,
            },
            concepts: vec![gov_core::ask::ConceptUsage {
                id: "c1".to_string(),
                name: "成交金额".to_string(),
                evidence: vec!["客户支付的金额".to_string()],
            }],
            metrics: vec![gov_core::ask::MetricUsage {
                id: "m1".to_string(),
                name: "销售额".to_string(),
                expression: "SUM(amount)".to_string(),
                sources: vec!["monthly_report".to_string()],
            }],
            sources: vec!["orders.amount => 成交金额".to_string()],
            dialect: "sqlite".to_string(),
        };
        let report = ask_report(&answer);
        assert!(report.contains("question: 销售额是多少"), "{report}");
        assert!(
            report.contains("sql: SELECT SUM(amount) FROM orders"),
            "{report}"
        );
        assert!(report.contains("成交金额 [c1]"), "{report}");
        assert!(report.contains("销售额 = SUM(amount)"), "{report}");
        assert!(report.contains("monthly_report"), "{report}");
        assert!(report.contains("result: 1 row(s)"), "{report}");
        assert!(report.contains("row 1: 42"), "{report}");
    }

    #[cfg(feature = "ai")]
    #[test]
    fn ask_without_model_environment_is_an_explicit_error() {
        static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = ENV_LOCK.lock().unwrap();
        let names = ["GOV_MODEL_BASE_URL", "GOV_MODEL_API_KEY", "GOV_MODEL_NAME"];
        let saved: Vec<Option<String>> =
            names.iter().map(|name| std::env::var(name).ok()).collect();
        for name in names {
            std::env::remove_var(name);
        }
        let error = gov_core::ask::AskService::from_env()
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        for (name, value) in names.iter().zip(saved) {
            if let Some(value) = value {
                std::env::set_var(name, value);
            }
        }
        assert!(error.contains("model not configured"), "{error}");
        for name in names {
            assert!(error.contains(name), "{error}");
        }
    }

    #[cfg(feature = "ai")]
    #[test]
    fn eval_without_a_verifiable_case_fails_instead_of_reporting_accuracy() {
        let root = temp_dir("eval-invalid");
        let paths = ProjectPaths::new(&root);
        paths.save_registry(&sample_registry()).unwrap();
        paths
            .save_scan_inputs(
                &ProjectMeta::new(DriverKind::Sqlite),
                &sample_snapshot(),
                &StoredSqlDocuments::default(),
            )
            .unwrap();
        let cases = root.join("cases.yaml");
        fs::write(&cases, "- id: c1\n  question: 订单数\n").unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let error = eval_entry(&runtime, &root.to_string_lossy(), &cases.to_string_lossy())
            .unwrap_err()
            .to_string();
        assert!(error.contains("no valid evaluation cases"), "{error}");
        assert!(!error.contains("100"), "{error}");
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(not(feature = "ai"))]
    #[test]
    fn ask_and_eval_without_the_ai_feature_are_explicit_errors() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let ask = ask_entry(
            &runtime,
            "project",
            "question",
            AskConnectionArgs::default(),
        )
        .unwrap_err()
        .to_string();
        let eval = eval_entry(&runtime, "project", "cases.yaml")
            .unwrap_err()
            .to_string();
        assert!(ask.contains("--features ai"), "{ask}");
        assert!(ask.contains("GOV_MODEL_BASE_URL"), "{ask}");
        assert!(eval.contains("--features ai"), "{eval}");
    }

    #[test]
    fn connection_profile_parses_a_local_sqlite_target() {
        let profile = ConnectionProfile {
            driver: Some("sqlite".to_string()),
            database: Some("fixtures/messy-demo/messy.db".to_string()),
            host: None,
            port: None,
            username: None,
            name: Some("local-profile".to_string()),
        };
        let config = profile.into_config().unwrap();
        assert_eq!(config.db_type, DriverKind::Sqlite);
        assert_eq!(config.name, "local-profile");
        assert_eq!(
            config.database.as_deref(),
            Some("fixtures/messy-demo/messy.db")
        );
    }

    #[test]
    fn connection_profile_doris_keeps_explicit_port_and_display_name() {
        let profile = ConnectionProfile {
            driver: Some("doris".to_string()),
            database: Some("sales".to_string()),
            host: Some("fe.internal".to_string()),
            port: Some(3306),
            username: Some("reader".to_string()),
            name: Some("doris-profile".to_string()),
        };
        let config = profile.into_config().unwrap();
        assert_eq!(config.db_type, DriverKind::Doris);
        assert_eq!(config.name, "doris-profile");
        assert_eq!(config.database.as_deref(), Some("sales"));
        assert_eq!(config.host.as_deref(), Some("fe.internal"));
        assert_eq!(config.port, Some(3306));
        assert_eq!(config.username.as_deref(), Some("reader"));
        let target = ConnectionTarget { config };
        if gov_drivers::has_driver(DriverKind::Doris) {
            assert_eq!(
                gov_drivers::factory_for_target(&target).unwrap().kind(),
                DriverKind::Doris
            );
        }
    }

    #[test]
    fn connection_profile_rejects_missing_or_unsupported_fields() {
        let no_driver = ConnectionProfile {
            driver: None,
            database: Some("sales".to_string()),
            host: None,
            port: None,
            username: None,
            name: None,
        }
        .into_config()
        .unwrap_err();
        assert!(no_driver.contains("driver"), "{no_driver}");
        let no_database = ConnectionProfile {
            driver: Some("sqlite".to_string()),
            database: Some("   ".to_string()),
            host: None,
            port: None,
            username: None,
            name: None,
        }
        .into_config()
        .unwrap_err();
        assert!(no_database.contains("database"), "{no_database}");
        let unsupported = ConnectionProfile {
            driver: Some("oracle".to_string()),
            database: Some("sales".to_string()),
            host: None,
            port: None,
            username: None,
            name: None,
        }
        .into_config()
        .unwrap_err();
        assert!(
            unsupported.contains("unsupported database type"),
            "{unsupported}"
        );
    }

    #[test]
    fn connection_profile_file_rejects_password_and_reports_missing_file() {
        let root = temp_dir("profile-validation");
        fs::create_dir_all(&root).unwrap();
        let missing = load_connection_profile(&root.join("absent.json").to_string_lossy());
        assert!(missing.unwrap_err().contains("not found"));
        let profile = root.join("profile.json");
        fs::write(
            &profile,
            r#"{"driver":"doris","database":"sales","host":"fe","username":"reader","password":"s3cr3t"}"#,
        )
        .unwrap();
        let secret = load_connection_profile(&profile.to_string_lossy()).unwrap_err();
        assert!(secret.contains("password"), "{secret}");
        assert!(secret.contains("environment variable"), "{secret}");
        let broken = root.join("broken.json");
        fs::write(&broken, "{not json").unwrap();
        let invalid = load_connection_profile(&broken.to_string_lossy()).unwrap_err();
        assert!(invalid.contains("not valid JSON"), "{invalid}");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn doris_profile_without_password_environment_reports_the_variable() {
        static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = ENV_LOCK.lock().unwrap();
        let saved = std::env::var(gov_driver_doris::PASSWORD_ENV).ok();
        std::env::remove_var(gov_driver_doris::PASSWORD_ENV);
        let config = ConnectionProfile {
            driver: Some("doris".to_string()),
            database: Some("sales".to_string()),
            host: Some("fe.internal".to_string()),
            port: Some(9030),
            username: Some("reader".to_string()),
            name: Some("doris-profile".to_string()),
        }
        .into_config()
        .unwrap();
        let target = ConnectionTarget { config };
        let error = gov_driver_doris::DorisConnectSettings::from_target(&target)
            .unwrap_err()
            .to_string();
        if let Some(value) = saved {
            std::env::set_var(gov_driver_doris::PASSWORD_ENV, value);
        }
        assert!(error.contains(gov_driver_doris::PASSWORD_ENV), "{error}");
        assert!(error.contains("never from source code"), "{error}");
    }

    #[test]
    fn assets_generate_with_connection_profile_runs_a_live_sqlite_scan() {
        let root = temp_dir("profile-sqlite");
        let out = root.join("out");
        fs::create_dir_all(&root).unwrap();
        let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let schema = fs::read_to_string(fixtures.join("fixtures/messy-demo/schema.sql")).unwrap();
        let seed = fs::read_to_string(fixtures.join("fixtures/messy-demo/seed.sql")).unwrap();
        let (database, _database_guard) =
            gov_driver_sqlite::build_test_database("cli-profile", &schema, &seed);
        let profile = root.join("profile.json");
        let document = serde_json::json!({
            "driver": "sqlite",
            "database": database.to_string_lossy(),
            "name": "profile-sqlite"
        });
        fs::write(&profile, serde_json::to_string(&document).unwrap()).unwrap();

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        assets_generate_command(
            &runtime,
            None,
            &out.to_string_lossy(),
            Some(profile.to_string_lossy().to_string()),
            ScanConnectionArgs::default(),
            None,
            false,
            false,
            false,
            None,
        )
        .unwrap();

        let manifest_text = fs::read_to_string(out.join("manifest.json")).unwrap();
        let manifest: gov_types::assets::AssetManifest =
            serde_json::from_str(&manifest_text).unwrap();
        assert_eq!(manifest.source.kind, SOURCE_CONNECTION);
        assert_eq!(manifest.source.label, "profile-sqlite");
        assert_eq!(manifest.source.dialect, "sqlite");
        assert!(manifest.counts.tables >= 1, "{manifest:?}");
        assert!(manifest.counts.fields >= 1, "{manifest:?}");
        assert!(!manifest_text.to_ascii_lowercase().contains("password"));
        let snapshot_text = fs::read_to_string(out.join("snapshot.json")).unwrap();
        let stored: ScanSnapshot = serde_json::from_str(&snapshot_text).unwrap();
        assert!(
            stored.profiles.is_empty(),
            "default mode must not profile business rows"
        );
        assert!(
            manifest
                .notes
                .iter()
                .any(|note| note.contains("metadata_only")),
            "{:?}",
            manifest.notes
        );
        assert!(out.join("registry.yaml").is_file());
        assert!(out.join("field-inventory.csv").is_file());
        assert!(out.join("knowledge").is_dir());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn assets_generate_failure_leaves_no_output_directory() {
        let root = temp_dir("profile-failure");
        let out = root.join("out");
        fs::create_dir_all(&root).unwrap();
        let profile = root.join("profile.json");
        fs::write(
            &profile,
            r#"{"driver":"sqlite","database":"does/not/exist.db","name":"missing-db"}"#,
        )
        .unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let error = assets_generate_command(
            &runtime,
            None,
            &out.to_string_lossy(),
            Some(profile.to_string_lossy().to_string()),
            ScanConnectionArgs::default(),
            None,
            false,
            false,
            false,
            None,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("does not exist"), "{error}");
        assert!(
            !out.exists(),
            "failed generation must not leave an output directory"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn runtime_enables_the_io_driver_for_network_drivers() {
        let runtime = build_runtime().unwrap();
        let reachable = runtime.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            tokio::net::TcpStream::connect(address).await.is_ok()
        });
        assert!(reachable);
    }
}
