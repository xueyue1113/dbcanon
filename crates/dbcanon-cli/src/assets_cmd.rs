use std::fs;
use std::path::Path;

use clap::Subcommand;
use dbcanon_core::annotations::{load_annotations, load_annotations_if_present};
use dbcanon_core::assets::{
    generate_assets, import_knowledge_with_lang, view_inventory, AssetGeneration, AssetRequest,
};
use dbcanon_core::changeset::{compare_registries, compare_snapshots, render_changeset_markdown};
use dbcanon_core::project::{ProjectPaths, SqlSourceFailure, StoredSqlDocuments};
use dbcanon_core::publish::{build_semantics, publish_knowledge_with_lang};
use dbcanon_drivers::dialect_name;
use dbcanon_export::context::{
    build_schema_document, render_agent_integration_files, render_llms_txt, render_traps_markdown,
    split_confirmed_schema, upsert_delimited_markdown, ContextExportInput, LlmsTxtOptions,
    AGENTS_MD_FILE, CLAUDE_MD_FILE, INFERRED_CONCEPTS_FILE, LLMS_TXT_FILE, SCHEMA_JSON_FILE,
    TRAPS_MD_FILE,
};
use dbcanon_export::registry::{
    parse_registry_json, parse_registry_yaml, to_json, RegistryDocument,
};
use dbcanon_export::write_text_atomic;
use dbcanon_sql::dialect::SqlDialect;
use dbcanon_types::assets::{
    AssetSource, SOURCE_CONNECTION, SOURCE_SNAPSHOT_FILE, VIEW_DEFINITION_UNPARSEABLE,
};
use dbcanon_types::time::now_iso8601;
use dbcanon_types::{
    AgentTarget, ConnectionTarget, DbCanonError, DriverKind, ExportLang, ScanSnapshot, SourceKind,
    SqlDocument,
};

use crate::connection_args::{
    load_connection_profile, registered_driver_factories, unknown_driver_message,
    ScanConnectionArgs,
};
use crate::{CliResult, OutputFormat};

#[derive(Debug, Subcommand)]
#[allow(clippy::large_enum_variant)]
pub enum AssetsCommand {
    #[command(
        about = "One call: scan or load metadata, build the semantic registry, the field inventory, the gap analysis, the manifest and the Markdown knowledge base."
    )]
    Generate {
        #[arg(
            long,
            value_name = "FILE",
            conflicts_with_all = ["url", "database", "host", "port", "username", "connection", "connection_profile", "sql_dir", "all_columns", "with_profile"],
            help = "Scan snapshot JSON written by dbcanon scan; use it when no database connection is available."
        )]
        snapshot: Option<String>,
        #[arg(
            long,
            value_name = "DIR",
            help = "Output directory; it must not exist or be empty."
        )]
        out: String,
        #[arg(long, value_name = "URL", help = "Database connection URL.")]
        url: Option<String>,
        #[arg(
            long,
            value_name = "DRIVER",
            help = "Database type for a live scan, or the SQL dialect of the routine statements inside --snapshot: sqlite, mysql, postgres, doris, clickhouse, starrocks or mssql."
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
            conflicts_with_all = ["snapshot", "url", "driver", "database", "host", "port", "username", "connection", "sql_dir"],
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
    },
    #[command(
        about = "Import a Markdown knowledge base directory and rebuild a dbcanon registry, manifest and asset package from it."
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
        #[arg(
            long,
            value_name = "LANG",
            help = "Export language: en (default) or zh."
        )]
        lang: Option<String>,
    },
    #[command(
        about = "Compare two scan snapshots or two registries and write a review-only change set; nothing is applied automatically."
    )]
    Compare {
        #[arg(
            long,
            value_name = "FILE",
            help = "Base snapshot.json or registry.yaml/json."
        )]
        from: String,
        #[arg(
            long,
            value_name = "FILE",
            help = "Target snapshot.json or registry.yaml/json."
        )]
        to: String,
        #[arg(
            long,
            value_name = "DIR",
            help = "Output directory for changeset.json and changeset.md; when omitted the change set is printed."
        )]
        out: Option<String>,
    },
    #[command(
        about = "Resolve external annotations against a scan snapshot and write an annotation report with source, confidence and confirmation state."
    )]
    Annotations {
        #[arg(
            long,
            value_name = "FILE",
            help = "Scan snapshot.json produced by dbcanon scan or assets generate."
        )]
        snapshot: String,
        #[arg(
            long,
            value_name = "FILE",
            help = "Annotations YAML with human and AI comments."
        )]
        annotations: String,
        #[arg(
            long,
            value_name = "DIR",
            help = "Output directory for annotation-report.json and .md; when omitted the report is printed."
        )]
        out: Option<String>,
    },
    #[command(
        about = "Ingest the editable 已确认口径.md back into the project registry as human confirmations (with a change diff; nothing is silently dropped)."
    )]
    Confirm {
        #[arg(
            value_name = "PROJECT_DIR",
            help = "Project or asset directory holding registry.yaml/json."
        )]
        project: String,
        #[arg(
            long,
            value_name = "FILE",
            help = "Contract Markdown path; defaults to <project>/报告/05-口径确认/05-1-已确认口径.md."
        )]
        contract: Option<String>,
    },
    #[command(
        about = "Turn the confirmed fields into a COMMENT/ALTER SQL draft plus a copyable AI prompt under 报告/05-口径确认/SQL草稿/. The draft is never executed."
    )]
    SqlDraft {
        #[arg(
            value_name = "PROJECT_DIR",
            help = "Project or asset directory holding registry.yaml/json."
        )]
        project: String,
        #[arg(
            long,
            value_name = "DIR",
            help = "Output directory; defaults to <project>/报告/05-口径确认/SQL草稿."
        )]
        out: Option<String>,
        #[arg(
            long,
            value_name = "DIALECT",
            help = "Target SQL dialect: mysql, postgres, doris, clickhouse, starrocks or mssql."
        )]
        dialect: Option<String>,
    },
    #[command(
        about = "Publish the confirmed registry into the double projection: knowledge/ (for AI) and 报告/ (for humans), including 05-1-已确认口径.md and 03-1-字段字典.csv."
    )]
    Publish {
        #[arg(
            value_name = "PROJECT_DIR",
            help = "Project or asset directory holding registry.yaml/json and snapshot.json."
        )]
        project: String,
        #[arg(
            long,
            value_name = "LANG",
            help = "Export language: en (default) or zh."
        )]
        lang: Option<String>,
    },
    #[command(
        about = "Derive field comment drafts from source comments, the abbreviation glossary and same-name propagation; writes JSON rows with rule, prefill and translation state."
    )]
    Drafts {
        #[arg(
            long,
            value_name = "FILE",
            help = "Scan snapshot.json produced by dbcanon scan or assets generate."
        )]
        snapshot: String,
        #[arg(
            long,
            value_name = "FILE",
            help = "Output JSON file for the derived draft rows."
        )]
        out: String,
    },
    #[command(
        about = "Scan a project directory and print a unified inventory of all Desktop and CLI assets."
    )]
    Inventory {
        #[arg(long, value_name = "DIR", help = "Project directory to inspect.")]
        project_dir: String,
        #[arg(
            long,
            value_enum,
            default_value_t = OutputFormat::Json,
            help = "Output format."
        )]
        format: OutputFormat,
    },
}

pub fn run_assets(runtime: &tokio::runtime::Runtime, command: AssetsCommand) -> CliResult {
    match command {
        AssetsCommand::Generate {
            snapshot,
            out,
            url,
            driver,
            database,
            host,
            port,
            username,
            connection,
            connection_profile,
            sql_dir,
            all_columns,
            with_profile,
            include_temporary,
            annotations,
            lang,
            for_targets,
        } => assets_generate_command(
            runtime,
            snapshot,
            &out,
            connection_profile,
            ScanConnectionArgs {
                url,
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
            lang,
            for_targets,
        ),
        AssetsCommand::ImportKb { kb, out, lang } => assets_import_command(&kb, &out, lang),
        AssetsCommand::Compare { from, to, out } => {
            assets_compare_command(&from, &to, out.as_deref())
        }
        AssetsCommand::Annotations {
            snapshot,
            annotations,
            out,
        } => assets_annotations_command(&snapshot, &annotations, out.as_deref()),
        AssetsCommand::Confirm { project, contract } => {
            assets_confirm_command(&project, contract.as_deref())
        }
        AssetsCommand::SqlDraft {
            project,
            out,
            dialect,
        } => assets_sql_draft_command(&project, out.as_deref(), dialect.as_deref()),
        AssetsCommand::Publish { project, lang } => {
            assets_publish_command(&project, lang.as_deref())
        }
        AssetsCommand::Drafts { snapshot, out } => assets_drafts_command(&snapshot, &out),
        AssetsCommand::Inventory {
            project_dir,
            format,
        } => assets_inventory_command(&project_dir, format),
    }
}

fn assets_inventory_command(project_dir: &str, format: OutputFormat) -> CliResult {
    let dir = Path::new(project_dir);
    if !dir.is_dir() {
        return Err(format!("project directory not found: {}", dir.display()).into());
    }
    let inventory = crate::mcp::asset_tools::collect_project_assets(dir);
    match format {
        OutputFormat::Json => {
            println!("{}", serde_json::to_string_pretty(&inventory)?);
        }
        OutputFormat::Text => {
            println!(
                "Project: {}",
                inventory["project_root"].as_str().unwrap_or(project_dir)
            );
            println!(
                "Catalog: {} tables, {} views, {} columns ({} annotated, {} table notes)",
                inventory["catalog"]["table_count"],
                inventory["catalog"]["view_count"],
                inventory["catalog"]["column_count"],
                inventory["catalog"]["annotated_column_count"],
                inventory["catalog"]["table_notes_count"],
            );
            println!(
                "Lineage: {} graphs, {} cleaning rules",
                inventory["lineage"]["saved_graph_count"],
                inventory["lineage"]["cleaning_rules_count"],
            );
            println!(
                "Saved SQL: {} queries | Patrol archives: {} (enabled={})",
                inventory["saved_sql"]["count"],
                inventory["patrol"]["archive_count"],
                inventory["patrol"]["enabled"],
            );
            println!(
                "Semantic Audit: exists={}, mismatches={}, resolved={}, ignored={}",
                inventory["semantic_audit"]["exists"],
                inventory["semantic_audit"]["mismatch_count"],
                inventory["semantic_audit"]["resolved_count"],
                inventory["semantic_audit"]["ignored_count"],
            );
            println!(
                "Governance: L1={} L2={} L3={} L4={} unconfirmed_pii={} waivers={} split_mode={}",
                inventory["governance"]["l1_count"],
                inventory["governance"]["l2_count"],
                inventory["governance"]["l3_count"],
                inventory["governance"]["l4_count"],
                inventory["governance"]["unconfirmed_pii_count"],
                inventory["governance"]["waivers_count"],
                inventory["governance"]["split_mode"],
            );
            println!(
                "AI Requests: open={} resolved={} dismissed={}",
                inventory["ai_requests"]["open_count"],
                inventory["ai_requests"]["resolved_count"],
                inventory["ai_requests"]["dismissed_count"],
            );
        }
    }
    Ok(())
}

pub fn maybe_export_project_context(
    paths: &ProjectPaths,
    snapshot: &ScanSnapshot,
    registry: &RegistryDocument,
    source_label: &str,
    lang: ExportLang,
    targets: &[AgentTarget],
) -> CliResult {
    paths.ensure_layout()?;
    let dialect = paths
        .load_meta()
        .map(|meta| meta.dialect_name().to_string())
        .unwrap_or_else(|_| "sqlite".to_string());
    let semantics = build_semantics(registry, &snapshot.catalog);
    let unparseable_views: Vec<String> = view_inventory(
        snapshot,
        SqlDialect::from_name(&dialect).unwrap_or(SqlDialect::Generic),
    )
    .into_iter()
    .filter(|view| view.definition_status == VIEW_DEFINITION_UNPARSEABLE)
    .map(|view| view.name)
    .collect();
    let knowledge_name = dbcanon_core::publish::knowledge_dir_name(lang);
    let knowledge_tables = format!("{knowledge_name}/tables");
    let knowledge_navigation = format!("{knowledge_name}/NAVIGATION.md");
    let knowledge_dictionary = format!("{knowledge_name}/dictionary.md");
    let (table_link_prefix, navigation_link, dictionary_link) =
        if paths.root.join(knowledge_name).join("tables").is_dir() {
            (
                knowledge_tables.as_str(),
                Some(knowledge_navigation.as_str()),
                Some(knowledge_dictionary.as_str()),
            )
        } else if paths.root.join("tables").is_dir() {
            ("tables", Some("NAVIGATION.md"), Some("dictionary.md"))
        } else {
            (knowledge_tables.as_str(), None, None)
        };
    let generated_at = now_iso8601();
    let label = if source_label.trim().is_empty() {
        "project"
    } else {
        source_label.trim()
    };
    let schema_doc = build_schema_document(&ContextExportInput {
        tool_version: env!("CARGO_PKG_VERSION"),
        generated_at: &generated_at,
        lang,
        source: AssetSource {
            kind: SOURCE_CONNECTION.to_string(),
            label: label.to_string(),
            dialect,
        },
        snapshot,
        registry,
        semantics: &semantics,
        unparseable_views: &unparseable_views,
    })?;
    let split = split_confirmed_schema(&schema_doc);
    let llms_txt = render_llms_txt(
        &split.confirmed,
        LlmsTxtOptions {
            table_link_prefix,
            navigation_link,
            dictionary_link,
            comment_index_link: None,
            inferred_concepts_link: Some(INFERRED_CONCEPTS_FILE),
            unconfirmed_concepts: split.inferred.concepts.len(),
            unconfirmed_metrics: split.inferred.metrics.len(),
            source_inside_folder: false,
        },
    );
    let traps_md = render_traps_markdown(&schema_doc);
    let schema_json = to_json(&split.confirmed)?;
    let inferred_json = to_json(&split.inferred)?;

    write_text_atomic(&paths.root.join(LLMS_TXT_FILE), &llms_txt)?;
    write_text_atomic(&paths.root.join(TRAPS_MD_FILE), &traps_md)?;
    write_text_atomic(&paths.root.join(SCHEMA_JSON_FILE), &schema_json)?;
    write_text_atomic(&paths.root.join(INFERRED_CONCEPTS_FILE), &inferred_json)?;

    if !targets.is_empty() {
        let agent_files =
            render_agent_integration_files(&split.confirmed, targets, table_link_prefix, ".")?;
        for (rel_path, content) in agent_files {
            let dest = paths.root.join(&rel_path);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
            }
            if rel_path == CLAUDE_MD_FILE || rel_path == AGENTS_MD_FILE {
                let existing = if dest.is_file() {
                    Some(fs::read_to_string(&dest)?)
                } else {
                    None
                };
                let merged = upsert_delimited_markdown(existing.as_deref(), &content);
                write_text_atomic(&dest, &merged)?;
            } else {
                write_text_atomic(&dest, &content)?;
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn assets_generate_command(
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
    lang: Option<String>,
    for_targets: Option<String>,
) -> CliResult {
    if out.trim().is_empty() {
        return Err("assets generate requires --out <dir>".to_string().into());
    }
    let export_lang = match lang.as_deref() {
        Some(value) => ExportLang::parse(value)?,
        None => ExportLang::En,
    };
    let agent_targets = match for_targets.as_deref() {
        Some(value) => AgentTarget::parse_list(value)?,
        None => Vec::new(),
    };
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
            let dialect = match connection.driver.as_deref() {
                Some(value) => DriverKind::parse(value)
                    .map_err(|error| error.to_string())?
                    .as_str()
                    .to_string(),
                None => "sqlite".to_string(),
            };
            (snapshot, Vec::new(), dialect, SOURCE_SNAPSHOT_FILE, path)
        }
        None => {
            let (target, password) = match connection_profile.as_deref() {
                Some(path) => (
                    ConnectionTarget {
                        config: load_connection_profile(path)?.into_config()?,
                    },
                    None,
                ),
                None => connection.into_target_and_password()?,
            };
            if !dbcanon_drivers::has_driver(target.config.db_type) {
                return Err(unknown_driver_message(&target).into());
            }
            let factories = registered_driver_factories();
            let snapshot = if with_profile {
                runtime.block_on(dbcanon_core::scan::scan_snapshot_with_password(
                    &target,
                    password.as_deref(),
                    &factories,
                    all_columns,
                ))?
            } else {
                runtime.block_on(dbcanon_core::scan::scan_metadata_snapshot_with_password(
                    &target,
                    password.as_deref(),
                    &factories,
                ))?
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
        lang: export_lang,
        targets: agent_targets,
    };
    let generation = generate_assets(&request, Path::new(out))?;
    print_asset_summary(&generation);
    Ok(())
}

fn assets_import_command(kb: &str, out: &str, lang: Option<String>) -> CliResult {
    if kb.trim().is_empty() {
        return Err("assets import-kb requires --kb <dir>".to_string().into());
    }
    if out.trim().is_empty() {
        return Err("assets import-kb requires --out <dir>".to_string().into());
    }
    let parsed_lang = match lang.as_deref() {
        Some(value) => Some(ExportLang::parse(value)?),
        None => None,
    };
    let directory = Path::new(kb);
    if !directory.is_dir() {
        return Err(format!("knowledge base directory not found: {kb}").into());
    }
    let generation = import_knowledge_with_lang(directory, Path::new(out), parsed_lang)?;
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
    let human_report = dbcanon_core::reports::render_changeset_report(&changes, ExportLang::Zh);
    match out {
        Some(directory) => {
            let files = [
                ("changeset.json".to_string(), json),
                ("changeset.md".to_string(), markdown),
                (
                    dbcanon_core::reports::CHANGESET_REPORT_FILE.to_string(),
                    human_report,
                ),
            ];
            let borrowed: Vec<(&str, &str)> = files
                .iter()
                .map(|(name, body)| (name.as_str(), body.as_str()))
                .collect();
            dbcanon_export::write_directory_atomically(Path::new(directory), &borrowed)?;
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
    let rows = dbcanon_core::annotations::annotation_report(&snapshot.catalog, &entries);
    let markdown = dbcanon_core::annotations::render_annotation_report_markdown(&rows);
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
            dbcanon_export::write_directory_atomically(Path::new(directory), &borrowed)?;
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

fn assets_drafts_command(snapshot_path: &str, out: &str) -> CliResult {
    let snapshot = read_snapshot_file(Path::new(snapshot_path))?;
    let report = dbcanon_core::concept::analyze_concepts(
        &snapshot.catalog,
        &snapshot.profiles,
        &dbcanon_core::concept::AnnotationMap::new(),
    );
    let drafts = dbcanon_core::drafts::derive_field_drafts(&snapshot.catalog, &report);
    let mut rows = Vec::new();
    for item in &drafts {
        let Some(draft) = item.draft.clone() else {
            continue;
        };
        rows.push(serde_json::json!({
            "table": item.table,
            "column": item.column,
            "data_type": item.data_type,
            "comment": item.comment,
            "draft": draft,
            "rule": item.rule.label_zh(),
            "rule_code": item.rule.code(),
            "prefill": item.prefill,
            "needs_translation": item.needs_translation,
            "glossary_verified": item.glossary_verified,
            "status": item.status,
            "confidence": item.confidence,
            "concept_id": item.concept_id,
        }));
    }
    let body = serde_json::to_string_pretty(&rows)?;
    write_text_atomic(Path::new(out), &body)?;
    println!(
        "drafts written to {out}: {} rows, prefill {}, suggestions {}",
        rows.len(),
        drafts.iter().filter(|item| item.prefill).count(),
        drafts
            .iter()
            .filter(|item| !item.prefill && item.draft.is_some())
            .count()
    );
    Ok(())
}

fn load_registry_in_dir(dir: &Path) -> Result<RegistryDocument, Box<dyn std::error::Error>> {
    let yaml = dir.join("registry.yaml");
    if yaml.is_file() {
        let text = fs::read_to_string(&yaml)?;
        return Ok(parse_registry_yaml(&text)?);
    }
    let json = dir.join("registry.json");
    if json.is_file() {
        let text = fs::read_to_string(&json)?;
        return Ok(parse_registry_json(&text)?);
    }
    Err(format!("找不到注册表 registry.yaml/json：{}", dir.display()).into())
}

fn load_column_types(dir: &Path) -> std::collections::BTreeMap<(String, String), String> {
    let mut types = std::collections::BTreeMap::new();
    if let Some(snapshot) = try_snapshot(&dir.join("snapshot.json")) {
        for table in &snapshot.catalog.tables {
            for column in &table.columns {
                types.insert(
                    (table.name.clone(), column.name.clone()),
                    column.data_type.clone(),
                );
            }
        }
    }
    types
}

fn assets_confirm_command(project: &str, contract: Option<&str>) -> CliResult {
    if project.trim().is_empty() {
        return Err("assets confirm requires <project>".to_string().into());
    }
    let paths = ProjectPaths::new(project);
    let mut registry = load_registry_in_dir(Path::new(project))?;
    let contract_path = match contract {
        Some(value) => std::path::PathBuf::from(value),
        None => dbcanon_core::reports::locate_confirmed_contract(&paths.root),
    };
    if !contract_path.is_file() {
        return Err(format!(
            "合同文件不存在：{}（先在 assets generate 产物里编辑 报告/05-口径确认/05-1-已确认口径.md）",
            contract_path.display()
        )
        .into());
    }
    let text = fs::read_to_string(&contract_path)?;
    let rows = dbcanon_export::confirmed::parse_confirmed_contract(&text)?;
    let mut saved_times = std::collections::BTreeMap::new();
    for row in &rows {
        if !row.confirmed_at.trim().is_empty() {
            saved_times.insert(row.field.clone(), row.confirmed_at.clone());
        }
    }
    let outcome = dbcanon_core::confirmed::apply_confirmed_contract_to_registry(
        &mut registry,
        &rows,
        &now_iso8601(),
    )?;
    paths.save_registry_replace(&registry)?;
    let mut contract_rows = dbcanon_core::confirmed::contract_rows_from_registry(&registry);
    dbcanon_core::confirmed::apply_saved_times(&mut contract_rows, &saved_times);
    let body = dbcanon_export::confirmed::render_confirmed_contract(&contract_rows, ExportLang::Zh);
    let write_path = if contract.is_some() {
        contract_path.clone()
    } else {
        paths
            .root
            .join(dbcanon_core::reports::confirmed_contract_path())
    };
    if let Some(parent) = write_path.parent() {
        fs::create_dir_all(parent)?;
    }
    write_text_atomic(&write_path, &body)?;
    println!("已摄入口径文件：{}", contract_path.display());
    println!("口径文件已更新：{}", write_path.display());
    println!(
        "确认字段 {} 个：新增 {}，修改 {}，未找到字段 {}，仅注册表存在 {} 处（已保留）",
        outcome.confirmed,
        outcome.added.len(),
        outcome.changed.len(),
        outcome.unknown_fields.len(),
        outcome.only_in_registry.len()
    );
    for note in &outcome.notes {
        println!("- {note}");
    }
    println!("registry: {}", paths.registry_yaml_path().display());
    Ok(())
}

fn assets_sql_draft_command(project: &str, out: Option<&str>, dialect: Option<&str>) -> CliResult {
    if project.trim().is_empty() {
        return Err("assets sql-draft requires <project>".to_string().into());
    }
    let paths = ProjectPaths::new(project);
    let registry = load_registry_in_dir(Path::new(project))?;
    let rows = dbcanon_core::confirmed::contract_rows_from_registry(&registry);
    if rows.is_empty() {
        return Err(
            "注册表里没有已确认字段；先确认字段（assets confirm）再生成 SQL 草稿"
                .to_string()
                .into(),
        );
    }
    let types = load_column_types(Path::new(project));
    let dialect_label = dialect.unwrap_or("mysql");
    let mut items = Vec::new();
    for row in &rows {
        let Some((table, column)) = dbcanon_export::confirmed::split_field_ref(&row.field) else {
            continue;
        };
        items.push(dbcanon_export::sqldraft::ConfirmedDraftItem {
            data_type: types.get(&(table.clone(), column.clone())).cloned(),
            table,
            column,
            meaning: row.meaning.clone(),
            definition: if row.definition.trim().is_empty() {
                None
            } else {
                Some(row.definition.clone())
            },
        });
    }
    let generated_at = now_iso8601();
    let draft =
        dbcanon_export::sqldraft::render_confirmed_sql_draft(dialect_label, &generated_at, &items);
    let out_dir = match out {
        Some(value) => std::path::PathBuf::from(value),
        None => dbcanon_core::reports::sql_draft_path(&paths.root),
    };
    fs::create_dir_all(&out_dir)?;
    let draft_path = out_dir.join(format!("confirmed-{dialect_label}.sql"));
    write_text_atomic(&draft_path, &draft)?;
    let contract_path = dbcanon_core::reports::locate_confirmed_contract(&paths.root);
    let prompt = dbcanon_export::sqldraft::render_ai_prompt(
        &contract_path.to_string_lossy(),
        dialect_label,
        &draft_path.to_string_lossy(),
    );
    let prompt_path = out_dir.join(dbcanon_export::sqldraft::AI_PROMPT_FILE);
    write_text_atomic(&prompt_path, &prompt)?;
    println!(
        "SQL 草稿（{}）：{}",
        dbcanon_export::sqldraft::SQL_DRAFT_BANNER,
        draft_path.display()
    );
    println!("AI 提示词：{}", prompt_path.display());
    println!(
        "共 {} 个字段；本应用不会执行该 SQL，请人工审核后在目标库手动执行。",
        items.len()
    );
    Ok(())
}

pub(crate) fn read_sql_documents(
    directory: &Path,
    dialect: &str,
) -> Result<StoredSqlDocuments, DbCanonError> {
    if !directory.is_dir() {
        return Err(DbCanonError::InvalidInput(format!(
            "sql dir not found or not a directory: {}",
            directory.display()
        )));
    }
    let entries = fs::read_dir(directory).map_err(|error| {
        DbCanonError::Io(format!(
            "cannot read sql dir {}: {error}",
            directory.display()
        ))
    })?;
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| {
            DbCanonError::Io(format!(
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

fn project_dialect(paths: &ProjectPaths) -> SqlDialect {
    paths
        .load_meta()
        .map(|meta| SqlDialect::from_name(meta.dialect_name()).unwrap_or(SqlDialect::Generic))
        .unwrap_or(SqlDialect::Generic)
}

fn assets_publish_command(project: &str, lang: Option<&str>) -> CliResult {
    if project.trim().is_empty() {
        return Err("assets publish requires <project>".to_string().into());
    }
    let paths = ProjectPaths::new(project);
    let snapshot = read_snapshot_file(&paths.snapshot_path())?;
    let registry = load_registry_in_dir(Path::new(project))?;
    let dialect = project_dialect(&paths);
    let export_lang = match lang {
        Some(value) => ExportLang::parse(value)?,
        None => ExportLang::Zh,
    };
    let label = paths.snapshot_path().to_string_lossy().into_owned();
    let outcome = publish_knowledge_with_lang(
        &paths.root,
        &snapshot,
        &registry,
        &label,
        false,
        export_lang,
    )?;

    let annotations = paths.load_project_annotations().unwrap_or_default();
    let enriched_catalog =
        dbcanon_core::annotations::apply_annotations(&snapshot.catalog, &annotations);
    let enriched_snapshot = ScanSnapshot {
        catalog: enriched_catalog.clone(),
        routines: snapshot.routines.clone(),
        profiles: snapshot.profiles.clone(),
    };
    let counts = dbcanon_export::knowledge::knowledge_counts(&enriched_catalog);
    let gaps = dbcanon_core::assets::analyze_gaps(&enriched_snapshot, &registry, false);
    let semantics = build_semantics(&registry, &enriched_catalog);
    let generated_at = now_iso8601();
    let report_files =
        dbcanon_core::reports::render_asset_reports(&dbcanon_core::reports::ReportInput {
            snapshot: &enriched_snapshot,
            catalog: &enriched_catalog,
            gaps: &gaps,
            registry: &registry,
            semantics: &semantics,
            counts: &counts,
            source_label: &label,
            generated_at: &generated_at,
            lang: export_lang,
            dialect,
            changeset: None,
            sql_documents: 0,
            sql_failures: 0,
        });
    let mut contract_rows = dbcanon_core::confirmed::contract_rows_from_registry(&registry);
    let contract_path = dbcanon_core::reports::locate_confirmed_contract(&paths.root);
    if contract_path.is_file() {
        if let Ok(text) = fs::read_to_string(&contract_path) {
            if let Ok(existing) = dbcanon_export::confirmed::parse_confirmed_contract(&text) {
                let mut times = std::collections::BTreeMap::new();
                for row in &existing {
                    if !row.confirmed_at.trim().is_empty() {
                        times.insert(row.field.clone(), row.confirmed_at.clone());
                    }
                }
                dbcanon_core::confirmed::apply_saved_times(&mut contract_rows, &times);
            }
        }
    }
    let (contract_rel, contract_body) =
        dbcanon_core::reports::render_contract_file(&contract_rows, export_lang);
    dbcanon_core::reports::remove_legacy_report_files(&paths.root);
    let mut written = Vec::new();
    for (rel, body) in report_files
        .into_iter()
        .chain(std::iter::once((contract_rel, contract_body)))
    {
        let path = paths.root.join(&rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        write_text_atomic(&path, &body)?;
        written.push(rel);
    }
    println!(
        "已发布 knowledge/ 与 报告/（knowledge {} 个文件 + 报告 {} 个文件）",
        outcome.files.len(),
        written.len()
    );
    println!(
        "已确认字段 {} 个，已处置冲突 {} 个，仍待处置 {} 个",
        outcome.confirmed_fields, outcome.resolved_issues, outcome.open_issues
    );
    println!("knowledge: {}", outcome.directory.display());
    for rel in &written {
        println!("- {}", paths.root.join(rel).display());
    }
    Ok(())
}
fn has_sql_extension(path: &Path) -> bool {
    path.extension()
        .map(|extension| extension.eq_ignore_ascii_case("sql"))
        .unwrap_or(false)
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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "dbcanon-cli-{label}-{}-{nanos}",
            std::process::id()
        ))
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
            dbcanon_driver_sqlite::build_test_database("cli-profile", &schema, &seed);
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
            None,
            None,
        )
        .unwrap();

        let manifest_text = fs::read_to_string(out.join("manifest.json")).unwrap();
        let manifest: dbcanon_types::assets::AssetManifest =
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
            None,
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
    fn assets_generate_and_import_support_bilingual_and_agent_targets() {
        use dbcanon_export::context::{CURSOR_RULE_FILE, MCP_EXAMPLE_FILE};
        use dbcanon_types::schema::{SchemaDocument, SCHEMA_JSON_VERSION};

        let root = temp_dir("bilingual-for");
        let out_en = root.join("out-en");
        let out_zh = root.join("out-zh");
        let out_reimport_zh = root.join("out-reimport-zh");
        fs::create_dir_all(&root).unwrap();
        let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let schema = fs::read_to_string(fixtures.join("fixtures/messy-demo/schema.sql")).unwrap();
        let seed = fs::read_to_string(fixtures.join("fixtures/messy-demo/seed.sql")).unwrap();
        let (database, _database_guard) =
            dbcanon_driver_sqlite::build_test_database("cli-bilingual", &schema, &seed);
        let profile = root.join("profile.json");
        fs::write(
            &profile,
            serde_json::json!({
                "driver": "sqlite",
                "database": database.to_string_lossy(),
                "name": "cli-bilingual"
            })
            .to_string(),
        )
        .unwrap();

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        assets_generate_command(
            &runtime,
            None,
            &out_en.to_string_lossy(),
            Some(profile.to_string_lossy().to_string()),
            ScanConnectionArgs::default(),
            None,
            false,
            false,
            false,
            None,
            None,
            Some("claude,cursor,agents".to_string()),
        )
        .unwrap();

        let schema_doc: SchemaDocument =
            serde_json::from_str(&fs::read_to_string(out_en.join(SCHEMA_JSON_FILE)).unwrap())
                .unwrap();
        assert_eq!(schema_doc.schema_version, SCHEMA_JSON_VERSION);
        assert_eq!(schema_doc.lang, ExportLang::En);
        schema_doc.validate().unwrap();
        assert!(out_en.join(LLMS_TXT_FILE).is_file());
        assert!(out_en.join(TRAPS_MD_FILE).is_file());
        assert!(out_en.join(CURSOR_RULE_FILE).is_file());
        assert!(out_en.join(CLAUDE_MD_FILE).is_file());
        assert!(out_en.join(AGENTS_MD_FILE).is_file());
        assert!(out_en.join(MCP_EXAMPLE_FILE).is_file());
        assert!(!out_en.join("tables").exists());

        assets_generate_command(
            &runtime,
            None,
            &out_zh.to_string_lossy(),
            Some(profile.to_string_lossy().to_string()),
            ScanConnectionArgs::default(),
            None,
            false,
            false,
            false,
            None,
            Some("zh".to_string()),
            None,
        )
        .unwrap();
        let nav_zh = fs::read_to_string(out_zh.join("knowledge").join("NAVIGATION.md")).unwrap();
        assert!(nav_zh.contains("- 对象:"));

        assets_import_command(
            &out_zh.join("knowledge").to_string_lossy(),
            &out_reimport_zh.to_string_lossy(),
            None,
        )
        .unwrap();
        let reimport_nav_zh =
            fs::read_to_string(out_reimport_zh.join("knowledge").join("NAVIGATION.md")).unwrap();
        assert!(reimport_nav_zh.contains("- 对象:"));

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn maybe_export_project_context_updates_claude_and_agents_idempotently() {
        use dbcanon_export::context::{
            CURSOR_RULE_FILE, DBCANON_CONTEXT_END, DBCANON_CONTEXT_START, MCP_EXAMPLE_FILE,
        };
        use dbcanon_types::schema::{SchemaDocument, SCHEMA_JSON_VERSION};

        let root = temp_dir("project-ctx");
        let paths = ProjectPaths::new(&root);
        paths.ensure_layout().unwrap();
        let claude_path = root.join(CLAUDE_MD_FILE);
        fs::write(
            &claude_path,
            "# Existing Instructions\n\nKeep this section.\n",
        )
        .unwrap();

        let snapshot = ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                foreign_keys: Default::default(),
                tables: vec![dbcanon_types::TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Orders".to_string()),
                    columns: vec![dbcanon_types::ColumnMeta {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        comment: Some("Primary key".to_string()),
                        primary_key: true,
                        unique: false,
                        comment_source: Some("source_db".to_string()),
                    }],
                }],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let registry = RegistryDocument::new();
        let targets = [
            AgentTarget::Claude,
            AgentTarget::Cursor,
            AgentTarget::Agents,
        ];

        maybe_export_project_context(
            &paths,
            &snapshot,
            &registry,
            "local-sqlite",
            ExportLang::En,
            &targets,
        )
        .unwrap();
        let first_claude = fs::read_to_string(&claude_path).unwrap();
        assert!(first_claude.contains("# Existing Instructions"));
        assert!(first_claude.contains(DBCANON_CONTEXT_START));
        assert!(first_claude.contains(DBCANON_CONTEXT_END));

        maybe_export_project_context(
            &paths,
            &snapshot,
            &registry,
            "local-sqlite",
            ExportLang::En,
            &targets,
        )
        .unwrap();
        let second_claude = fs::read_to_string(&claude_path).unwrap();
        assert_eq!(first_claude, second_claude);
        assert_eq!(second_claude.matches(DBCANON_CONTEXT_START).count(), 1);

        let schema_doc: SchemaDocument =
            serde_json::from_str(&fs::read_to_string(root.join(SCHEMA_JSON_FILE)).unwrap())
                .unwrap();
        assert_eq!(schema_doc.schema_version, SCHEMA_JSON_VERSION);
        schema_doc.validate().unwrap();
        assert!(root.join(LLMS_TXT_FILE).is_file());
        assert!(root.join(TRAPS_MD_FILE).is_file());
        assert!(root.join(CURSOR_RULE_FILE).is_file());
        assert!(root.join(AGENTS_MD_FILE).is_file());
        assert!(root.join(MCP_EXAMPLE_FILE).is_file());
        for rel in [
            LLMS_TXT_FILE,
            TRAPS_MD_FILE,
            SCHEMA_JSON_FILE,
            CURSOR_RULE_FILE,
            CLAUDE_MD_FILE,
            AGENTS_MD_FILE,
            MCP_EXAMPLE_FILE,
        ] {
            let content = fs::read_to_string(root.join(rel)).unwrap();
            assert!(!content.to_ascii_lowercase().contains("password"));
        }

        fs::remove_dir_all(&root).unwrap();
    }
}
