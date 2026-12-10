use std::fs;
use std::path::Path;

use clap::Subcommand;
use dbcanon_core::annotations::{load_annotations, load_annotations_if_present};
use dbcanon_core::assets::{
    generate_assets, import_knowledge_with_lang, view_inventory, AssetGeneration, AssetRequest,
};
use dbcanon_core::changeset::{compare_registries, compare_snapshots, render_changeset_markdown};
use dbcanon_core::project::{ProjectPaths, SqlSourceFailure, StoredSqlDocuments};
use dbcanon_core::publish::build_semantics;
use dbcanon_drivers::dialect_name;
use dbcanon_export::context::{
    build_schema_document, render_agent_integration_files, render_llms_txt, render_traps_markdown,
    upsert_delimited_markdown, ContextExportInput, LlmsTxtOptions, AGENTS_MD_FILE, CLAUDE_MD_FILE,
    LLMS_TXT_FILE, SCHEMA_JSON_FILE, TRAPS_MD_FILE,
};
use dbcanon_export::registry::{
    parse_registry_json, parse_registry_yaml, to_json, RegistryDocument,
};
use dbcanon_export::write_text_atomic;
use dbcanon_types::assets::{
    AssetSource, SOURCE_CONNECTION, SOURCE_SNAPSHOT_FILE, VIEW_DEFINITION_UNPARSEABLE,
};
use dbcanon_types::time::now_iso8601;
use dbcanon_types::{
    AgentTarget, ConnectionTarget, DbCanonError, ExportLang, ScanSnapshot, SourceKind, SqlDocument,
};

use crate::connection_args::{
    load_connection_profile, registered_driver_factories, unknown_driver_message,
    ScanConnectionArgs,
};
use crate::CliResult;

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
            conflicts_with_all = ["url", "driver", "database", "host", "port", "username", "connection", "connection_profile", "sql_dir", "all_columns", "with_profile"],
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
            help = "Database type for a live scan: sqlite, mysql, postgres or doris."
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
    }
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
    let unparseable_views: Vec<String> = view_inventory(snapshot)
        .into_iter()
        .filter(|view| view.definition_status == VIEW_DEFINITION_UNPARSEABLE)
        .map(|view| view.name)
        .collect();
    let (table_link_prefix, navigation_link, dictionary_link) =
        if paths.root.join("knowledge").join("tables").is_dir() {
            (
                "knowledge/tables",
                Some("knowledge/NAVIGATION.md"),
                Some("knowledge/dictionary.md"),
            )
        } else if paths.root.join("tables").is_dir() {
            ("tables", Some("NAVIGATION.md"), Some("dictionary.md"))
        } else {
            ("knowledge/tables", None, None)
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
    let llms_txt = render_llms_txt(
        &schema_doc,
        LlmsTxtOptions {
            table_link_prefix,
            navigation_link,
            dictionary_link,
        },
    );
    let traps_md = render_traps_markdown(&schema_doc);
    let schema_json = to_json(&schema_doc)?;

    write_text_atomic(&paths.root.join(LLMS_TXT_FILE), &llms_txt)?;
    write_text_atomic(&paths.root.join(TRAPS_MD_FILE), &traps_md)?;
    write_text_atomic(&paths.root.join(SCHEMA_JSON_FILE), &schema_json)?;

    if !targets.is_empty() {
        let agent_files =
            render_agent_integration_files(&schema_doc, targets, table_link_prefix, ".")?;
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
            (
                snapshot,
                Vec::new(),
                "sqlite".to_string(),
                SOURCE_SNAPSHOT_FILE,
                path,
            )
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
