use std::path::Path;

use dbcanon_core::application::{ApplicationService, PipelineOutput};
use dbcanon_core::assets::build_semantic_annotations;
use dbcanon_core::concept::ManualConfirmation;
use dbcanon_core::project::{
    fold_source_failures, ProjectConnection, ProjectMeta, ProjectPaths, StoredSqlDocuments,
};
use dbcanon_drivers::dialect_name;
use dbcanon_export::fixes::FixDialect;
use dbcanon_export::registry::RegistryDocument;
use dbcanon_export::BundleOptions;
use dbcanon_types::{
    AgentTarget, AssetStatus, ColumnRef, ConnectionConfig, ConnectionTarget, DriverKind, Evidence,
    ExportLang, FieldMapping, ScanSnapshot, SourceKind,
};

#[cfg(feature = "ai")]
use dbcanon_core::ask::AskResult;
#[cfg(feature = "ai")]
use dbcanon_types::QueryLimits;

use crate::assets_cmd::{maybe_export_project_context, read_sql_documents};
use crate::connection_args::{
    registered_driver_factories, unknown_driver_message, AskConnectionArgs,
};
use crate::diff_cmd;
use crate::{CliResult, OutputFormat};

#[allow(clippy::too_many_arguments)]
pub fn run_scan(
    runtime: &tokio::runtime::Runtime,
    target: ConnectionTarget,
    password: Option<String>,
    format: OutputFormat,
    all_columns: bool,
    with_profile: bool,
    project_dir: Option<String>,
    sql_dir: Option<String>,
    lang: Option<String>,
    for_targets: Option<String>,
    diff: bool,
) -> CliResult {
    validate_scan_scope(project_dir.as_deref(), sql_dir.as_deref())?;
    if diff && project_dir.is_none() {
        return Err("scan --diff requires --project-dir <DIR>"
            .to_string()
            .into());
    }
    let export_lang = match lang.as_deref() {
        Some(value) => ExportLang::parse(value)?,
        None => ExportLang::En,
    };
    let agent_targets = match for_targets.as_deref() {
        Some(value) => AgentTarget::parse_list(value)?,
        None => Vec::new(),
    };
    let driver = target.config.db_type;
    if !dbcanon_drivers::has_driver(driver) {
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
    match format {
        OutputFormat::Json => println!("{}", serde_json::to_string_pretty(&snapshot)?),
        OutputFormat::Text => print_text(&snapshot),
    }
    if let Some(directory) = project_dir {
        let (paths, output) = persist_project_scan(
            &directory,
            driver,
            &snapshot,
            sql_dir.as_deref(),
            &target.config,
        )?;
        if lang.is_some() || !agent_targets.is_empty() {
            maybe_export_project_context(
                &paths,
                &snapshot,
                &output.registry,
                &target.config.name,
                export_lang,
                &agent_targets,
            )?;
        }
        diff_cmd::on_scan_complete(&paths, format, export_lang, diff)?;
    }
    Ok(())
}

pub fn validate_scan_scope(project_dir: Option<&str>, sql_dir: Option<&str>) -> Result<(), String> {
    if sql_dir.is_some() && project_dir.is_none() {
        return Err(
            "scan --sql-dir requires --project-dir: SQL documents are stored and scanned inside a \
             project directory"
                .to_string(),
        );
    }
    Ok(())
}

pub fn persist_project_scan(
    directory: &str,
    driver: DriverKind,
    snapshot: &ScanSnapshot,
    sql_dir: Option<&str>,
    config: &ConnectionConfig,
) -> Result<(ProjectPaths, PipelineOutput), Box<dyn std::error::Error>> {
    let dialect = dialect_name(driver).to_string();
    let documents = match sql_dir {
        Some(path) => read_sql_documents(Path::new(path), &dialect)?,
        None => StoredSqlDocuments::default(),
    };
    let paths = ProjectPaths::new(directory);
    let service = ApplicationService::new();
    let previous_registry = if paths.has_registry() {
        Some(paths.load_registry()?)
    } else {
        None
    };
    let project_annotations = paths.load_project_annotations()?;
    let semantic_annotations = build_semantic_annotations(&snapshot.catalog, &project_annotations);
    let mut output = service.run_pipeline_preserving_registry(
        snapshot,
        &documents.documents,
        &semantic_annotations,
        previous_registry.as_ref(),
        &dialect,
    )?;
    fold_source_failures(&mut output.registry, &documents.failures);
    let meta = ProjectMeta::new(driver);
    paths.archive_snapshot()?;
    paths.save_scan_inputs(&meta, snapshot, &documents)?;
    paths.save_connection(&ProjectConnection::new(config.clone()))?;
    paths.save_registry_replace(&output.registry)?;
    print_project_summary(&paths, &output, &documents, sql_dir);
    Ok((paths, output))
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

pub fn report_command(
    project: &str,
    lang: Option<String>,
    for_targets: Option<String>,
    prefix: Option<&str>,
) -> CliResult {
    let prefix_filter = match prefix {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err("--prefix needs at least one prefix, for example ods_,dwd_"
                    .to_string()
                    .into());
            }
            let list: Vec<String> = trimmed
                .split(',')
                .map(|item| item.trim().to_string())
                .filter(|item| !item.is_empty())
                .collect();
            dbcanon_export::filter::parse_filter(Some(list))?
        }
        None => None,
    };
    let export_lang = match lang.as_deref() {
        Some(value) => ExportLang::parse(value)?,
        None => ExportLang::En,
    };
    let agent_targets = match for_targets.as_deref() {
        Some(value) => AgentTarget::parse_list(value)?,
        None => Vec::new(),
    };
    let paths = ProjectPaths::new(project);
    if !paths.has_snapshot() {
        return Err(missing_snapshot_message(&paths).into());
    }
    let snapshot = paths.load_snapshot()?;
    let meta = paths.load_meta()?;
    let documents = paths.load_sql_documents()?;
    let service = ApplicationService::new();
    let previous_registry = if paths.has_registry() {
        Some(paths.load_registry()?)
    } else {
        None
    };
    let project_annotations = paths.load_project_annotations()?;
    let semantic_annotations = build_semantic_annotations(&snapshot.catalog, &project_annotations);
    let mut output = service.run_pipeline_preserving_registry(
        &snapshot,
        &documents.documents,
        &semantic_annotations,
        previous_registry.as_ref(),
        meta.dialect_name(),
    )?;
    fold_source_failures(&mut output.registry, &documents.failures);
    paths.save_registry_replace(&output.registry)?;
    let mut export_snapshot = snapshot.clone();
    if let Ok(entries) =
        dbcanon_core::annotations::load_annotations_if_present(&paths.annotations_path())
    {
        export_snapshot.catalog =
            dbcanon_core::annotations::apply_annotations(&export_snapshot.catalog, &entries);
    }
    let mut export_downstream = dbcanon_export::impact::analyze_downstream(
        &export_snapshot.catalog,
        &export_snapshot.routines,
        meta.dialect_name(),
        &documents.documents,
    )
    .ok();
    let mut export_output = output.clone();
    if let Some(filter) = prefix_filter.as_ref() {
        let all_tables: Vec<String> = export_snapshot
            .catalog
            .tables
            .iter()
            .map(|table| table.name.clone())
            .collect();
        export_output.registry =
            dbcanon_export::filter::filter_registry(&output.registry, filter, &all_tables);
        export_snapshot = dbcanon_export::filter::filter_snapshot(&export_snapshot, filter);
        export_downstream = export_downstream
            .as_ref()
            .map(|report| dbcanon_export::filter::filter_downstream(report, filter));
    }
    let bundle = service
        .export_report_bundle(
            paths.report_dir(),
            &export_output,
            Some(&export_snapshot),
            export_downstream.as_ref(),
            BundleOptions {
                fix_dialect: FixDialect::for_driver(meta.db_type),
                lang: export_lang,
                ..BundleOptions::default()
            },
        )
        .map_err(|error| {
            format!(
                "{error}; remove the existing report directory {} to regenerate it",
                paths.report_dir().display()
            )
        })?;
    if lang.is_some() || !agent_targets.is_empty() {
        let (context_snapshot, context_registry) = match prefix_filter.as_ref() {
            Some(_) => (&export_snapshot, &export_output.registry),
            None => (&snapshot, &output.registry),
        };
        maybe_export_project_context(
            &paths,
            context_snapshot,
            context_registry,
            &paths.snapshot_path().to_string_lossy(),
            export_lang,
            &agent_targets,
        )?;
    }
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

pub fn concepts_command(project: &str) -> CliResult {
    let paths = ProjectPaths::new(project);
    let registry = load_project_registry(&paths)?;
    print!("{}", concepts_report(&registry));
    Ok(())
}

pub fn issues_command(project: &str) -> CliResult {
    let paths = ProjectPaths::new(project);
    let registry = load_project_registry(&paths)?;
    print!("{}", issues_report(&registry));
    Ok(())
}

#[cfg(feature = "ai")]
pub fn ask_entry(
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
    if !dbcanon_drivers::has_driver(target.config.db_type) {
        return Err(unknown_driver_message(&target).into());
    }
    let driver = dbcanon_drivers::create_driver(&target)?;
    let service = dbcanon_core::ask::AskService::from_env()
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
pub fn ask_entry(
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
pub fn eval_entry(runtime: &tokio::runtime::Runtime, project: &str, cases_file: &str) -> CliResult {
    let paths = ProjectPaths::new(project);
    let registry = load_project_registry(&paths)?;
    let meta = paths.load_meta()?;
    let cases =
        crate::eval::load_cases_file(Path::new(cases_file), &registry, meta.dialect_name())?;
    let mut outcome = crate::eval::EvalOutcome::new(&cases);
    if outcome.valid == 0 {
        print!("{}", crate::eval::format_eval_report(&outcome));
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
    if !dbcanon_drivers::has_driver(target.config.db_type) {
        return Err(unknown_driver_message(&target).into());
    }
    let driver = dbcanon_drivers::create_driver(&target)?;
    let service = dbcanon_core::ask::AskService::from_env()
        .map_err(|error| format!("{error}; no model request was sent"))?;
    runtime.block_on(async {
        for case in &cases {
            if crate::eval::invalid_reason(case).is_some() {
                continue;
            }
            let result = match service.execute_case(case, &driver).await {
                Ok(result) => result,
                Err(error) => crate::eval::failed_result(case, error.to_string()),
            };
            outcome.record(result);
        }
    });
    print!("{}", crate::eval::format_eval_report(&outcome));
    Ok(())
}

#[cfg(not(feature = "ai"))]
pub fn eval_entry(
    _runtime: &tokio::runtime::Runtime,
    _project: &str,
    _cases_file: &str,
) -> CliResult {
    Err(ai_disabled_message("eval").into())
}

pub fn confirm_command(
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
            "concept not found in registry: {concept_id}; run dbcanon concepts <project-dir> to list concept ids"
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
        "no scan snapshot in project {}; run: dbcanon scan <database> --project-dir {} \
         [--sql-dir <dir>] and then dbcanon report {}",
        paths.root.display(),
        paths.root.display(),
        paths.root.display()
    )
}

fn missing_registry_message(paths: &ProjectPaths) -> String {
    format!(
        "no registry in project {}; run: dbcanon scan <database> --project-dir {} to build one",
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

fn print_text(snapshot: &ScanSnapshot) {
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

#[cfg(any(not(feature = "ai"), test))]
fn ai_disabled_message(command: &str) -> String {
    format!(
        "{command} requires the ai feature: rebuild with cargo run -p dbcanon-cli --features ai and set DBCANON_MODEL_BASE_URL, DBCANON_MODEL_API_KEY and DBCANON_MODEL_NAME; scan, report, concepts, issues and confirm work without a model"
    )
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use dbcanon_core::project::SqlSourceFailure;
    use dbcanon_export::registry::{CoverageInfo, RegistrySource, SCHEMA_VERSION, SOURCE_COVERED};
    use dbcanon_types::SqlDocument;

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

    fn sample_snapshot() -> ScanSnapshot {
        ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                foreign_keys: Default::default(),
                tables: vec![dbcanon_types::TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![dbcanon_types::ColumnMeta {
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
            profiles: vec![dbcanon_types::TableProfile {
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
            concepts: vec![dbcanon_types::Concept {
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
                field: ColumnRef {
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
                draft: None,
                updated_at: None,
                updated_by: None,
            }],
            metrics: Vec::new(),
            issues: vec![dbcanon_types::Issue {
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
        let stored_meta = paths.load_meta().unwrap();
        assert_eq!(stored_meta.db_type, meta.db_type);
        assert!(stored_meta.scanned_at.is_some());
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
        let error = report_command(&root.to_string_lossy(), None, None, None).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("no scan snapshot"), "{message}");
        assert!(message.contains("dbcanon scan"), "{message}");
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
        assert!(concepts.contains("dbcanon scan"), "{concepts}");
        assert!(issues.contains("no registry"), "{issues}");
        assert!(issues.contains("dbcanon scan"), "{issues}");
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

        report_command(&root.to_string_lossy(), None, None, None).unwrap();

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
        assert_eq!(broken.status, dbcanon_export::registry::SOURCE_FAILED);
        assert!(registry
            .coverage
            .failures
            .iter()
            .any(|failure| failure.subject == "broken_report"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn report_with_prefix_exports_only_the_selected_prefix() {
        let root = temp_dir("report-prefix");
        let paths = ProjectPaths::new(&root);
        let column = |name: &str| dbcanon_types::ColumnMeta {
            name: name.to_string(),
            data_type: "DECIMAL".to_string(),
            nullable: true,
            comment: Some("金额".to_string()),
            primary_key: false,
            unique: false,
            comment_source: None,
        };
        let snapshot = ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                foreign_keys: Default::default(),
                tables: vec![
                    dbcanon_types::TableMeta {
                        name: "ods_order".to_string(),
                        kind: "table".to_string(),
                        comment: Some("订单".to_string()),
                        columns: vec![column("amount")],
                    },
                    dbcanon_types::TableMeta {
                        name: "dwd_customer".to_string(),
                        kind: "table".to_string(),
                        comment: Some("客户".to_string()),
                        columns: vec![column("name")],
                    },
                ],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let documents = StoredSqlDocuments {
            documents: vec![sql_document(
                "monthly_report",
                "SELECT amount FROM ods_order;",
            )],
            failures: Vec::new(),
        };
        paths
            .save_scan_inputs(&ProjectMeta::new(DriverKind::Sqlite), &snapshot, &documents)
            .unwrap();
        let error = report_command(&root.to_string_lossy(), None, None, Some("  ")).unwrap_err();
        assert!(error.to_string().contains("--prefix"), "{error}");
        report_command(&root.to_string_lossy(), None, None, Some("ods_")).unwrap();
        let dict = fs::read_to_string(paths.report_dir().join("dict.html")).unwrap();
        assert!(dict.contains("ods_order"));
        assert!(!dict.contains("dwd_customer"));
        let registry = fs::read_to_string(paths.report_dir().join("registry.yaml")).unwrap();
        assert!(!registry.contains("dwd_customer"));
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
        assert_eq!(
            FixDialect::for_driver(DriverKind::Postgres),
            FixDialect::Postgres
        );
        assert_eq!(FixDialect::for_driver(DriverKind::Doris), FixDialect::Mysql);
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
    fn ai_feature_hint_names_the_build_flag_and_model_environment() {
        let message = ai_disabled_message("ask");
        assert!(message.contains("--features ai"), "{message}");
        assert!(message.contains("DBCANON_MODEL_BASE_URL"), "{message}");
        assert!(message.contains("DBCANON_MODEL_API_KEY"), "{message}");
        assert!(message.contains("DBCANON_MODEL_NAME"), "{message}");
        assert!(message.contains("confirm"), "{message}");
    }

    #[cfg(feature = "ai")]
    #[test]
    fn ask_report_shows_question_sql_usage_sources_and_result() {
        let answer = AskResult {
            question: "销售额是多少".to_string(),
            sql: "SELECT SUM(amount) FROM orders".to_string(),
            result: dbcanon_types::QueryResult {
                columns: vec!["total".to_string()],
                rows: vec![vec!["42".to_string()]],
                truncated: false,
            },
            concepts: vec![dbcanon_core::ask::ConceptUsage {
                id: "c1".to_string(),
                name: "成交金额".to_string(),
                evidence: vec!["客户支付的金额".to_string()],
            }],
            metrics: vec![dbcanon_core::ask::MetricUsage {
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
        let names = [
            "DBCANON_MODEL_BASE_URL",
            "DBCANON_MODEL_API_KEY",
            "DBCANON_MODEL_NAME",
            "GOV_MODEL_BASE_URL",
            "GOV_MODEL_API_KEY",
            "GOV_MODEL_NAME",
        ];
        let saved: Vec<Option<String>> =
            names.iter().map(|name| std::env::var(name).ok()).collect();
        for name in names {
            std::env::remove_var(name);
        }
        let error = dbcanon_core::ask::AskService::from_env()
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        for (name, value) in names.iter().zip(saved) {
            if let Some(value) = value {
                std::env::set_var(name, value);
            }
        }
        assert!(error.contains("model not configured"), "{error}");
        for name in [
            "DBCANON_MODEL_BASE_URL",
            "DBCANON_MODEL_API_KEY",
            "DBCANON_MODEL_NAME",
        ] {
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
        assert!(!error.contains("100%"), "{error}");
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
        assert!(ask.contains("DBCANON_MODEL_BASE_URL"), "{ask}");
        assert!(eval.contains("--features ai"), "{eval}");
    }

    #[test]
    fn scan_diff_without_project_dir_is_rejected() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let target = ConnectionTarget {
            config: ConnectionConfig {
                name: "cli-scan".to_string(),
                db_type: DriverKind::Sqlite,
                database: Some("fixtures/messy-demo/messy.db".to_string()),
                host: None,
                port: None,
                username: None,
            },
        };
        let error = run_scan(
            &runtime,
            target,
            None,
            OutputFormat::Text,
            false,
            false,
            None,
            None,
            None,
            None,
            true,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("--project-dir"), "{error}");
    }

    #[test]
    fn rescan_archives_previous_snapshot_and_preserves_confirmed_canon() {
        let root = temp_dir("rescan-canon");
        let sql_dir = root.join("queries");
        let project_dir = root.join("project");
        fs::create_dir_all(&sql_dir).unwrap();
        fs::write(
            sql_dir.join("monthly.sql"),
            "SELECT SUM(amount) AS sales_amount FROM orders;",
        )
        .unwrap();
        fs::write(
            sql_dir.join("refund.sql"),
            "SELECT SUM(total) AS sales_amount FROM orders;",
        )
        .unwrap();

        let mut first_snapshot = sample_snapshot();
        first_snapshot.catalog.tables[0]
            .columns
            .push(dbcanon_types::ColumnMeta {
                name: "cust_id".to_string(),
                data_type: "BIGINT".to_string(),
                nullable: false,
                comment: Some("Customer ID".to_string()),
                primary_key: true,
                unique: false,
                comment_source: None,
            });
        let config = ConnectionConfig {
            name: "cli-scan".to_string(),
            db_type: DriverKind::Sqlite,
            database: Some("demo.db".to_string()),
            host: None,
            port: None,
            username: None,
        };
        let (paths, first_output) = persist_project_scan(
            &project_dir.to_string_lossy(),
            DriverKind::Sqlite,
            &first_snapshot,
            Some(&sql_dir.to_string_lossy()),
            &config,
        )
        .unwrap();
        assert_eq!(paths.load_previous_snapshot().unwrap(), None);

        let concept_id = first_output
            .registry
            .field_mappings
            .iter()
            .find(|m| m.field.column == "cust_id")
            .and_then(|m| m.concept_id.clone())
            .unwrap();
        confirm_command(
            &project_dir.to_string_lossy(),
            "orders",
            "cust_id",
            &concept_id,
            Some("Confirmed primary customer id"),
        )
        .unwrap();

        let mut edited = paths.load_registry().unwrap();
        let conflict_id = edited
            .issues
            .iter()
            .find(|i| i.kind == "metric_conflict")
            .unwrap()
            .id
            .clone();
        dbcanon_core::issue::resolve_issue(
            &mut edited,
            &conflict_id,
            dbcanon_core::issue::IssueChoice::KeepSecond,
            Some("Use refund-aligned sales"),
        )
        .unwrap();
        paths.save_registry_replace(&edited).unwrap();

        let mut second_snapshot = first_snapshot.clone();
        second_snapshot.catalog.tables[0]
            .columns
            .push(dbcanon_types::ColumnMeta {
                name: "discount".to_string(),
                data_type: "DECIMAL".to_string(),
                nullable: true,
                comment: None,
                primary_key: false,
                unique: false,
                comment_source: None,
            });
        let (paths, second_output) = persist_project_scan(
            &project_dir.to_string_lossy(),
            DriverKind::Sqlite,
            &second_snapshot,
            Some(&sql_dir.to_string_lossy()),
            &config,
        )
        .unwrap();

        assert_eq!(
            paths.load_previous_snapshot().unwrap(),
            Some(first_snapshot)
        );
        assert_eq!(paths.load_snapshot().unwrap(), second_snapshot);
        assert!(second_output
            .registry
            .field_mappings
            .iter()
            .any(|m| m.field.column == "cust_id" && m.status == AssetStatus::Confirmed));
        assert!(second_output
            .registry
            .concepts
            .iter()
            .any(|c| c.id == concept_id && c.status == AssetStatus::Confirmed));
        let metric = second_output
            .registry
            .metrics
            .iter()
            .find(|m| m.name == "sales_amount")
            .unwrap();
        assert_eq!(metric.status, AssetStatus::Confirmed);
        assert_eq!(metric.expression, "SUM(total)");
        let issue = second_output
            .registry
            .issues
            .iter()
            .find(|i| i.kind == "metric_conflict")
            .unwrap();
        assert_eq!(issue.status, AssetStatus::Confirmed);
        assert!(dbcanon_core::issue::is_resolved(issue));

        fs::remove_dir_all(&root).unwrap();
    }
}
