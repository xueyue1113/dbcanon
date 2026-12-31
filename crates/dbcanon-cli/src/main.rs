mod active_cmd;
mod ai_kb_cmd;
mod assets_cmd;
mod connection_args;
mod contract_cmd;
mod diff_cmd;
mod doctor_cmd;
mod enterprise_cmd;
#[cfg(feature = "ai")]
mod eval;
mod eval_plugin_cmd;
mod gate_cmd;
mod kb_cmd;
mod lineage_cmd;
mod mcp;
mod patrol_cmd;
mod policy_cmd;
mod scan_cmd;
mod serve_cmd;
mod standards_cmd;
mod storage_cmd;
mod v0135_cmd;
mod workspace_cmd;

use clap::{Parser, Subcommand};

use active_cmd::{GitCommand, QualityCommand, SecurityCommand};
use ai_kb_cmd::AiKbArgs;
use assets_cmd::AssetsCommand;
use connection_args::{print_drivers, AskConnectionArgs, ScanConnectionArgs};
use contract_cmd::ContractArgs;
use diff_cmd::DiffArgs;
use doctor_cmd::DoctorArgs;
use enterprise_cmd::{
    ComplianceCommand, FederationCommand, PortalCommand, PrCommand, SnapshotCommand, TeamCommand,
};
use eval_plugin_cmd::{BenchmarkArgs, EvalSuiteCommand, MigrateArgs, PluginCommand};
use gate_cmd::GateArgs;
use kb_cmd::KbCommand;
use lineage_cmd::LineageCommand;
use mcp::McpArgs;
use patrol_cmd::PatrolCommand;
use policy_cmd::PolicyCommand;
use serve_cmd::ServeArgs;
use standards_cmd::{CiCommand, ModelCommand, OwnersCommand, StandardCommand, WarehouseCommand};
use storage_cmd::{DoctorBloatArgs, KbSourceCommand, StorageCommand};
use v0135_cmd::{DemoCommand, EvalSubcommand};
use workspace_cmd::{AiRequestsCommand, QueriesCommand};

pub type CliResult = Result<(), Box<dyn std::error::Error>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum OutputFormat {
    Json,
    Text,
}

#[derive(Debug, Parser)]
#[command(
    name = "dbcanon",
    version,
    about = "Read-only database governance and Git-native AI semantic context layer"
)]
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
        #[arg(long, value_name = "URL", help = "Database connection URL.")]
        url: Option<String>,
        #[arg(
            long,
            value_name = "DRIVER",
            help = "Explicit database type: sqlite, mysql, postgres, doris, clickhouse, starrocks or mssql. Required unless --url or a legacy positional SQLite path is given."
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
        #[arg(long, help = "Remote host; required for network database targets.")]
        host: Option<String>,
        #[arg(long, help = "Remote port.")]
        port: Option<u16>,
        #[arg(
            long,
            help = "Remote user name; password comes from --url or the driver environment variable."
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
        #[arg(
            long,
            value_name = "LANG",
            help = "Export language: en (default) or zh."
        )]
        lang: Option<String>,
        #[arg(
            long = "for",
            value_name = "TARGETS",
            help = "Generate AI coding agent integration files: claude,cursor,agents."
        )]
        for_targets: Option<String>,
        #[arg(
            long,
            help = "Compare the updated scan against the previous snapshot and print the diff."
        )]
        diff: bool,
    },
    #[command(
        about = "Evaluate governance gate thresholds: column comment coverage, conflicts, open issues and snapshot freshness. Exits non-zero when a rule fails."
    )]
    Gate(GateArgs),
    #[command(
        about = "Export governed catalog metadata as Open Data Contract Standard (ODCS v3.0.2) or dbt schema.yml."
    )]
    Contract(ContractArgs),
    #[command(
        about = "Export AI Knowledge Base 2.0: security-filtered NDJSON RAG chunks, L0 progressive map, golden Text-to-SQL eval pairs, and manifest."
    )]
    AiKb(AiKbArgs),
    #[command(
        about = "Manage table/column L1-L4 security levels, Data Owners, PII confirmations, and governance.yaml drift."
    )]
    Policy {
        #[command(subcommand)]
        command: PolicyCommand,
    },
    #[command(
        about = "Run read-only health diagnostics on compiled drivers, snapshot, governance.yaml, gate.json, and registry."
    )]
    Doctor(DoctorArgs),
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
        #[arg(
            long,
            value_name = "LANG",
            help = "Export language: en (default) or zh."
        )]
        lang: Option<String>,
        #[arg(
            long = "for",
            value_name = "TARGETS",
            help = "Generate AI coding agent integration files: claude,cursor,agents."
        )]
        for_targets: Option<String>,
        #[arg(
            long,
            value_name = "PREFIXES",
            help = "Comma-separated table name prefixes to include in the bundle (for example ods_,dwd_); omit to export every table."
        )]
        prefix: Option<String>,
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
            help = "Override the recorded database type: sqlite, mysql, postgres or doris."
        )]
        driver: Option<String>,
        #[arg(
            long,
            help = "Override the recorded database name or local SQLite path."
        )]
        database: Option<String>,
        #[arg(long, help = "Override the recorded remote host.")]
        host: Option<String>,
        #[arg(long, help = "Override the recorded remote port.")]
        port: Option<u16>,
        #[arg(
            long,
            help = "Override the recorded remote user; password comes from the driver environment variable."
        )]
        username: Option<String>,
    },
    #[command(
        args_conflicts_with_subcommands = true,
        about = "Run golden SQL recall evaluation or legacy evaluation case files."
    )]
    Eval {
        #[command(subcommand)]
        command: Option<EvalSubcommand>,
        #[arg(
            value_name = "PROJECT_DIR",
            help = "Project directory holding registry.yaml or registry.json."
        )]
        project: Option<String>,
        #[arg(
            value_name = "CASES_FILE",
            help = "JSON or YAML file with an evaluation case list."
        )]
        cases: Option<String>,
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
            help = "Concept id the field maps to; list ids with dbcanon concepts."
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
    #[command(
        about = "Ingest Markdown documents into kb/, search them and keep a per-document version trail."
    )]
    Kb {
        #[command(subcommand)]
        command: KbCommand,
    },
    #[command(about = "Run a stdio read-only MCP server over generated local context files.")]
    Mcp(McpArgs),
    #[command(
        about = "Compare a project's previous and current snapshots or two snapshot/registry files."
    )]
    Diff(DiffArgs),
    #[command(
        about = "Scan or reuse a snapshot, archive it under archives/<timestamp>, diff it against the previous entry, prune old entries, and optionally commit to git and notify."
    )]
    Patrol {
        #[command(subcommand)]
        command: PatrolCommand,
    },
    #[command(about = "Analyze, check, and export local evidence-first data lineage graphs.")]
    Lineage {
        #[command(subcommand)]
        command: LineageCommand,
    },
    #[command(about = "Initialize, lint, and render .dbcanon/*.yaml data standards.")]
    Standard {
        #[command(subcommand)]
        command: StandardCommand,
    },
    #[command(about = "Check dimensional modeling quality and export DBML/Mermaid ER diagrams.")]
    Model {
        #[command(subcommand)]
        command: ModelCommand,
    },
    #[command(about = "Audit warehouse layering, cycles, naming templates, and bus matrix.")]
    Warehouse {
        #[command(subcommand)]
        command: WarehouseCommand,
    },
    #[command(about = "Synchronize ownership contracts such as CODEOWNERS.")]
    Owners {
        #[command(subcommand)]
        command: OwnersCommand,
    },
    #[command(about = "Initialize governance CI templates for GitHub Actions or GitLab CI.")]
    Ci {
        #[command(subcommand)]
        command: CiCommand,
    },
    #[command(
        about = "Run active security audits, quasi-identifier detection, and masking checks."
    )]
    Security {
        #[command(subcommand)]
        command: SecurityCommand,
    },
    #[command(about = "Evaluate and export data quality rules.")]
    Quality {
        #[command(subcommand)]
        command: QualityCommand,
    },
    #[command(about = "Git governance helpers such as semantic 3-way YAML merge driver.")]
    Git {
        #[command(subcommand)]
        command: GitCommand,
    },
    #[command(about = "Evaluate regulatory compliance packs and generate evidence bundles.")]
    Compliance {
        #[command(subcommand)]
        command: ComplianceCommand,
    },
    #[command(about = "Build zero-backend static searchable catalog portal HTML.")]
    Portal {
        #[command(subcommand)]
        command: PortalCommand,
    },
    #[command(about = "Cross-database federation sync and parity checks.")]
    Federation {
        #[command(subcommand)]
        command: FederationCommand,
    },
    #[command(about = "Pull-request governance review automation.")]
    Pr {
        #[command(subcommand)]
        command: PrCommand,
    },
    #[command(about = "Team governance digests and readiness metrics.")]
    Team {
        #[command(subcommand)]
        command: TeamCommand,
    },
    #[command(about = "Snapshot comparison helpers.")]
    Snapshot {
        #[command(subcommand)]
        command: SnapshotCommand,
    },
    #[command(about = "Manage pluggable storage mounts, offline cache, and workspace manifests.")]
    Storage {
        #[command(subcommand)]
        command: StorageCommand,
    },
    #[command(about = "Scan, index, and diagnose external knowledge sources.")]
    KbSource {
        #[command(subcommand)]
        command: KbSourceCommand,
    },
    #[command(about = "Report cache, archive, and orphan temporary file disk usage.")]
    DoctorBloat(DoctorBloatArgs),
    #[command(about = "Run a zero-dependency read-only HTTP catalog server.")]
    Serve(ServeArgs),
    #[command(about = "Run baseline evaluation suites and enforce minimum composite scores.")]
    EvalSuite {
        #[command(subcommand)]
        command: EvalSuiteCommand,
    },
    #[command(about = "Manage declarative plugins and sha256 lock verification.")]
    Plugin {
        #[command(subcommand)]
        command: PluginCommand,
    },
    #[command(about = "Run synthetic catalog and inverted-index performance benchmark.")]
    Benchmark(BenchmarkArgs),
    #[command(about = "Validate or generate .dbcanon/schema-lock.json contract compatibility.")]
    Migrate(MigrateArgs),
    #[command(about = "Run automated security self-checks across SQL, plugins, KB, and storage.")]
    RedTeamCheck,
    #[command(about = "List, resolve, or dismiss AI-to-human governance review requests.")]
    AiRequests {
        #[command(subcommand)]
        command: AiRequestsCommand,
    },
    #[command(about = "List or save reusable SQL snippets under queries/.")]
    Queries {
        #[command(subcommand)]
        command: QueriesCommand,
    },
    #[command(about = "Initialize and inspect demo governance workspaces.")]
    Demo {
        #[command(subcommand)]
        command: DemoCommand,
    },
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("dbcanon: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

pub(crate) fn build_runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
}

fn run() -> CliResult {
    let cli = Cli::parse();
    match cli.command {
        None => println!("dbcanon: use --help to list commands"),
        Some(Command::Drivers) => print_drivers(),
        Some(Command::Scan {
            url,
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
            lang,
            for_targets,
            diff,
        }) => {
            let (target, password) = ScanConnectionArgs {
                url,
                driver,
                project,
                database,
                host,
                port,
                username,
                name,
            }
            .into_target_and_password()?;
            let runtime = build_runtime()?;
            scan_cmd::run_scan(
                &runtime,
                target,
                password,
                format,
                all_columns,
                with_profile,
                project_dir,
                sql_dir,
                lang,
                for_targets,
                diff,
            )?;
        }
        Some(Command::Report {
            project,
            lang,
            for_targets,
            prefix,
        }) => scan_cmd::report_command(&project, lang, for_targets, prefix.as_deref())?,
        Some(Command::Gate(args)) => gate_cmd::gate_command(&args)?,
        Some(Command::Contract(args)) => contract_cmd::contract_command(&args)?,
        Some(Command::AiKb(args)) => ai_kb_cmd::ai_kb_command(&args)?,
        Some(Command::Policy { command }) => policy_cmd::policy_command(command)?,
        Some(Command::Doctor(args)) => doctor_cmd::doctor_command(&args)?,
        Some(Command::Concepts { project }) => scan_cmd::concepts_command(&project)?,
        Some(Command::Issues { project }) => scan_cmd::issues_command(&project)?,
        Some(Command::Ask {
            driver,
            project,
            question,
            database,
            host,
            port,
            username,
        }) => {
            let runtime = build_runtime()?;
            scan_cmd::ask_entry(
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
            )?;
        }
        Some(Command::Eval {
            command: Some(EvalSubcommand::Golden { project_dir, json }),
            ..
        }) => v0135_cmd::run_eval_golden(&project_dir, json)?,
        Some(Command::Eval {
            command: None,
            project: Some(project),
            cases: Some(cases),
        }) => {
            let runtime = build_runtime()?;
            scan_cmd::eval_entry(&runtime, &project, &cases)?;
        }
        Some(Command::Eval { .. }) => {
            return Err("usage: dbcanon eval golden --project-dir <DIR> [--json] OR dbcanon eval <PROJECT_DIR> <CASES_FILE>".into());
        }
        Some(Command::Confirm {
            project,
            table,
            column,
            concept_id,
            note,
        }) => scan_cmd::confirm_command(&project, &table, &column, &concept_id, note.as_deref())?,
        Some(Command::Assets { command }) => {
            let runtime = build_runtime()?;
            assets_cmd::run_assets(&runtime, command)?;
        }
        Some(Command::Kb { command }) => kb_cmd::run_kb(command)?,
        Some(Command::Mcp(args)) => {
            let runtime = build_runtime()?;
            mcp::run_mcp(&runtime, args)?;
        }
        Some(Command::Diff(args)) => diff_cmd::run_diff(args)?,
        Some(Command::Patrol { command }) => {
            let runtime = build_runtime()?;
            patrol_cmd::run_patrol(&runtime, command)?;
        }
        Some(Command::Lineage { command }) => lineage_cmd::run_lineage(command)?,
        Some(Command::Standard { command }) => {
            let runtime = build_runtime()?;
            standards_cmd::run_standard(&runtime, command)?;
        }
        Some(Command::Model { command }) => standards_cmd::run_model(command)?,
        Some(Command::Warehouse { command }) => standards_cmd::run_warehouse(command)?,
        Some(Command::Owners { command }) => standards_cmd::run_owners(command)?,
        Some(Command::Ci { command }) => standards_cmd::run_ci(command)?,
        Some(Command::Security { command }) => active_cmd::run_security(command)?,
        Some(Command::Quality { command }) => active_cmd::run_quality(command)?,
        Some(Command::Git { command }) => active_cmd::run_git(command)?,
        Some(Command::Compliance { command }) => enterprise_cmd::run_compliance(command)?,
        Some(Command::Portal { command }) => enterprise_cmd::run_portal(command)?,
        Some(Command::Federation { command }) => enterprise_cmd::run_federation(command)?,
        Some(Command::Pr { command }) => enterprise_cmd::run_pr(command)?,
        Some(Command::Team { command }) => enterprise_cmd::run_team(command)?,
        Some(Command::Snapshot { command }) => enterprise_cmd::run_snapshot(command)?,
        Some(Command::Storage { command }) => {
            let runtime = build_runtime()?;
            storage_cmd::run_storage(&runtime, command)?;
        }
        Some(Command::KbSource { command }) => storage_cmd::run_kb_source(command)?,
        Some(Command::DoctorBloat(args)) => storage_cmd::run_doctor_bloat(args)?,
        Some(Command::Serve(args)) => serve_cmd::run_serve(args)?,
        Some(Command::EvalSuite { command }) => eval_plugin_cmd::run_eval_suite(command)?,
        Some(Command::Plugin { command }) => eval_plugin_cmd::run_plugin(command)?,
        Some(Command::Benchmark(args)) => eval_plugin_cmd::run_benchmark(args)?,
        Some(Command::Migrate(args)) => eval_plugin_cmd::run_migrate(args)?,
        Some(Command::RedTeamCheck) => eval_plugin_cmd::run_red_team_check()?,
        Some(Command::AiRequests { command }) => workspace_cmd::run_ai_requests(command)?,
        Some(Command::Queries { command }) => workspace_cmd::run_queries(command)?,
        Some(Command::Demo { command }) => v0135_cmd::run_demo(command)?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn cli_parses_pinned_flags_for_scan_report_assets_mcp_and_diff() {
        let scan = Cli::try_parse_from([
            "dbcanon",
            "scan",
            "--url",
            "sqlite:///tmp/demo.db",
            "--project-dir",
            "out",
            "--lang",
            "en",
            "--for",
            "claude,cursor",
            "--diff",
        ])
        .unwrap();
        assert!(matches!(
            scan.command,
            Some(Command::Scan { diff: true, .. })
        ));

        let mcp = Cli::try_parse_from([
            "dbcanon",
            "mcp",
            "ctx",
            "--allow-readonly-query",
            "--url",
            "postgres://u@localhost/db",
        ])
        .unwrap();
        assert!(matches!(mcp.command, Some(Command::Mcp(_))));

        let diff = Cli::try_parse_from([
            "dbcanon", "diff", "proj", "--format", "json", "--lang", "zh",
        ])
        .unwrap();
        assert!(matches!(diff.command, Some(Command::Diff(_))));

        let patrol = Cli::try_parse_from([
            "dbcanon",
            "patrol",
            "run",
            "--snapshot",
            "snapshot.json",
            "--archive-dir",
            "archives",
            "--retain",
            "7",
            "--git",
        ])
        .unwrap();
        match patrol.command {
            Some(Command::Patrol {
                command: PatrolCommand::Run(run),
            }) => {
                assert_eq!(run.retain, 7);
                assert!(run.git);
                assert_eq!(run.archive_dir.as_deref(), Some("archives"));
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn cli_parses_every_kb_subcommand() {
        let ingest = Cli::try_parse_from([
            "dbcanon",
            "kb",
            "ingest",
            "--dir",
            "docs",
            "--project",
            "proj",
        ])
        .unwrap();
        assert!(matches!(
            ingest.command,
            Some(Command::Kb {
                command: KbCommand::Ingest { .. }
            })
        ));

        let search = Cli::try_parse_from([
            "dbcanon",
            "kb",
            "search",
            "--q",
            "会员编码",
            "--project",
            "proj",
            "--limit",
            "5",
            "--format",
            "json",
        ])
        .unwrap();
        assert!(matches!(
            search.command,
            Some(Command::Kb {
                command: KbCommand::Search { limit: 5, .. }
            })
        ));

        let rollback = Cli::try_parse_from([
            "dbcanon",
            "kb",
            "rollback",
            "doc-1",
            "--to",
            "abc",
            "--project",
            "proj",
        ])
        .unwrap();
        assert!(matches!(
            rollback.command,
            Some(Command::Kb {
                command: KbCommand::Rollback { .. }
            })
        ));

        let reindex =
            Cli::try_parse_from(["dbcanon", "kb", "reindex", "--project", "proj"]).unwrap();
        assert!(matches!(
            reindex.command,
            Some(Command::Kb {
                command: KbCommand::Reindex { .. }
            })
        ));
    }

    #[test]
    fn cli_parses_policy_doctor_and_gate_sarif() {
        let policy =
            Cli::try_parse_from(["dbcanon", "policy", "audit", "proj", "--strict", "--json"])
                .unwrap();
        assert!(matches!(
            policy.command,
            Some(Command::Policy {
                command: PolicyCommand::Audit {
                    strict: true,
                    json: true,
                    ..
                }
            })
        ));

        let doctor = Cli::try_parse_from(["dbcanon", "doctor", "proj", "--json"]).unwrap();
        assert!(matches!(
            doctor.command,
            Some(Command::Doctor(DoctorArgs { json: true, .. }))
        ));

        let gate = Cli::try_parse_from([
            "dbcanon",
            "gate",
            "proj",
            "--sarif",
            "out.sarif",
            "--markdown",
        ])
        .unwrap();
        match gate.command {
            Some(Command::Gate(args)) => {
                assert_eq!(args.sarif.as_deref(), Some("out.sarif"));
                assert!(args.markdown);
            }
            other => panic!("unexpected command: {other:?}"),
        }

        let ai_kb = Cli::try_parse_from([
            "dbcanon",
            "ai-kb",
            "proj",
            "--max-level",
            "L2",
            "--lang",
            "zh",
            "--json",
        ])
        .unwrap();
        match ai_kb.command {
            Some(Command::AiKb(args)) => {
                assert_eq!(args.project, "proj");
                assert_eq!(args.max_level, "L2");
                assert_eq!(args.lang, "zh");
                assert!(args.json);
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn cli_parses_v0118_standards_model_warehouse_owners_ci_and_policy_diff() {
        assert!(matches!(
            Cli::try_parse_from(["dbcanon", "standard", "init", "--pack", "finance"])
                .unwrap()
                .command,
            Some(Command::Standard {
                command: StandardCommand::Init { .. }
            })
        ));
        assert!(matches!(
            Cli::try_parse_from(["dbcanon", "standard", "lint", "--format", "sarif"])
                .unwrap()
                .command,
            Some(Command::Standard {
                command: StandardCommand::Lint { .. }
            })
        ));
        assert!(matches!(
            Cli::try_parse_from(["dbcanon", "standard", "handbook", "--format", "html"])
                .unwrap()
                .command,
            Some(Command::Standard {
                command: StandardCommand::Handbook { .. }
            })
        ));
        assert!(matches!(
            Cli::try_parse_from(["dbcanon", "model", "check", "--format", "sarif"])
                .unwrap()
                .command,
            Some(Command::Model {
                command: ModelCommand::Check { .. }
            })
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "dbcanon", "model", "export", "--format", "mermaid", "--layer", "dwd", "--domain",
                "trade"
            ])
            .unwrap()
            .command,
            Some(Command::Model {
                command: ModelCommand::Export { .. }
            })
        ));
        assert!(matches!(
            Cli::try_parse_from(["dbcanon", "warehouse", "audit", "--format", "md"])
                .unwrap()
                .command,
            Some(Command::Warehouse {
                command: WarehouseCommand::Audit { .. }
            })
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "dbcanon",
                "owners",
                "sync-codeowners",
                "--split-mode",
                "table"
            ])
            .unwrap()
            .command,
            Some(Command::Owners {
                command: OwnersCommand::SyncCodeowners { .. }
            })
        ));
        assert!(matches!(
            Cli::try_parse_from(["dbcanon", "ci", "init", "--provider", "gitlab"])
                .unwrap()
                .command,
            Some(Command::Ci {
                command: CiCommand::Init { .. }
            })
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "dbcanon",
                "policy",
                "diff",
                "base.yaml",
                "head.yaml",
                "--format",
                "md"
            ])
            .unwrap()
            .command,
            Some(Command::Policy {
                command: PolicyCommand::Diff { .. }
            })
        ));
    }

    #[test]
    fn cli_parses_v0134_mcp_verify_pretty_ai_requests_and_queries() {
        let mcp = Cli::try_parse_from(["dbcanon", "mcp", "proj", "--verify", "--pretty"]).unwrap();
        match mcp.command {
            Some(Command::Mcp(args)) => {
                assert!(args.verify);
                assert!(args.pretty);
            }
            other => panic!("unexpected command: {other:?}"),
        }

        assert!(matches!(
            Cli::try_parse_from([
                "dbcanon",
                "ai-requests",
                "list",
                "--project-dir",
                "proj",
                "--status",
                "open",
                "--json"
            ])
            .unwrap()
            .command,
            Some(Command::AiRequests {
                command: AiRequestsCommand::List { json: true, .. }
            })
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "dbcanon",
                "ai-requests",
                "resolve",
                "--project-dir",
                "proj",
                "--id",
                "r1",
                "--answer",
                "ok",
                "--apply-note"
            ])
            .unwrap()
            .command,
            Some(Command::AiRequests {
                command: AiRequestsCommand::Resolve {
                    apply_note: true,
                    ..
                }
            })
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "dbcanon",
                "ai-requests",
                "dismiss",
                "--project-dir",
                "proj",
                "--id",
                "r1",
                "--reason",
                "dup"
            ])
            .unwrap()
            .command,
            Some(Command::AiRequests {
                command: AiRequestsCommand::Dismiss { .. }
            })
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "dbcanon",
                "queries",
                "list",
                "--project-dir",
                "proj",
                "--json"
            ])
            .unwrap()
            .command,
            Some(Command::Queries {
                command: QueriesCommand::List { json: true, .. }
            })
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "dbcanon",
                "queries",
                "save",
                "--project-dir",
                "proj",
                "--title",
                "Top Orders",
                "--sql",
                "SELECT 1",
                "--description",
                "demo"
            ])
            .unwrap()
            .command,
            Some(Command::Queries {
                command: QueriesCommand::Save { .. }
            })
        ));
    }

    #[test]
    fn cli_parses_v0135_commands_and_legacy_eval() {
        assert!(matches!(
            Cli::try_parse_from(["dbcanon", "demo", "init", "demo_ws"])
                .unwrap()
                .command,
            Some(Command::Demo {
                command: DemoCommand::Init { .. }
            })
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "dbcanon",
                "portal",
                "export",
                "--project-dir",
                "proj",
                "--out",
                "portal.html"
            ])
            .unwrap()
            .command,
            Some(Command::Portal {
                command: PortalCommand::Export { .. }
            })
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "dbcanon",
                "lineage",
                "import-query-log",
                "--project-dir",
                "proj",
                "--input",
                "queries.jsonl",
                "--format",
                "jsonl"
            ])
            .unwrap()
            .command,
            Some(Command::Lineage {
                command: LineageCommand::ImportQueryLog { .. }
            })
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "dbcanon",
                "standard",
                "compile-metric",
                "--project-dir",
                "proj",
                "--metric",
                "gmv",
                "--dimensions",
                "region,shop_name",
                "--date-from",
                "2026-01-01",
                "--date-to",
                "2026-01-31",
                "--limit",
                "50",
                "--dialect",
                "sqlite"
            ])
            .unwrap()
            .command,
            Some(Command::Standard {
                command: StandardCommand::CompileMetric { .. }
            })
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "dbcanon",
                "eval",
                "golden",
                "--project-dir",
                "proj",
                "--json"
            ])
            .unwrap()
            .command,
            Some(Command::Eval {
                command: Some(EvalSubcommand::Golden { json: true, .. }),
                ..
            })
        ));
        assert!(matches!(
            Cli::try_parse_from(["dbcanon", "eval", "proj", "cases.yaml"])
                .unwrap()
                .command,
            Some(Command::Eval {
                command: None,
                project: Some(_),
                cases: Some(_),
            })
        ));
    }
}
