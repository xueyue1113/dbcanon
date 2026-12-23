use std::fs;
use std::path::Path;

use clap::Args;
use dbcanon_core::changeset::{
    compare_registries, compare_snapshots, render_changeset_markdown_with_lang, review_changes,
};
use dbcanon_core::project::{ProjectPaths, PREVIOUS_SNAPSHOT_FILE, SNAPSHOT_FILE};
use dbcanon_export::registry::{parse_registry_json, parse_registry_yaml, RegistryDocument};
use dbcanon_types::changeset::ChangeSet;
use dbcanon_types::{ExportLang, ScanSnapshot};

use crate::{CliResult, OutputFormat};

#[derive(Debug, Clone, Args)]
pub struct DiffArgs {
    #[arg(
        value_name = "TARGET",
        help = "Project directory (with snapshot.previous.json) or source snapshot/registry file."
    )]
    pub target: String,
    #[arg(
        value_name = "TO",
        help = "Optional second snapshot.json or registry.yaml/json file to compare against."
    )]
    pub to: Option<String>,
    #[arg(
        long,
        value_name = "DIR",
        help = "Output directory for changeset.json and changeset.md."
    )]
    pub out: Option<String>,
    #[arg(
        long,
        value_enum,
        default_value_t = OutputFormat::Text,
        help = "Output format."
    )]
    pub format: OutputFormat,
    #[arg(long, help = "Output language: en (default) or zh.")]
    pub lang: Option<String>,
}

pub fn run_diff(args: DiffArgs) -> CliResult {
    let export_lang = match args.lang.as_deref() {
        Some(value) => ExportLang::parse(value)?,
        None => ExportLang::En,
    };
    if let Some(to) = args.to.as_deref() {
        let (set, suppressed) = compare_two_paths(&args.target, to)?;
        return emit_diff(
            &set,
            suppressed,
            args.format,
            export_lang,
            args.out.as_deref(),
        );
    }

    let paths = ProjectPaths::new(&args.target);
    match compute_project_diff(&paths)? {
        None => {
            if args.out.is_some() {
                return Err(missing_baseline_message(&paths.root, ExportLang::En).into());
            }
            print_missing_baseline(&paths.root, args.format, export_lang)?;
            Ok(())
        }
        Some((set, suppressed)) => emit_diff(
            &set,
            suppressed,
            args.format,
            export_lang,
            args.out.as_deref(),
        ),
    }
}

pub fn on_scan_complete(
    paths: &ProjectPaths,
    format: OutputFormat,
    lang: ExportLang,
    diff: bool,
) -> CliResult {
    if !diff {
        return Ok(());
    }
    match compute_project_diff(paths)? {
        None => print_missing_baseline(&paths.root, format, lang),
        Some((set, suppressed)) => emit_diff(&set, suppressed, format, lang, None),
    }
}

pub(crate) fn compute_project_diff(
    paths: &ProjectPaths,
) -> Result<Option<(ChangeSet, usize)>, Box<dyn std::error::Error>> {
    let current = paths.load_snapshot()?;
    let Some(previous) = paths.load_previous_snapshot()? else {
        return Ok(None);
    };
    let registry = if paths.has_registry() {
        paths.load_registry()?
    } else {
        RegistryDocument::new()
    };
    Ok(Some(review_changes(
        &previous,
        &current,
        &registry,
        PREVIOUS_SNAPSHOT_FILE,
        SNAPSHOT_FILE,
    )))
}

fn compare_two_paths(
    from: &str,
    to: &str,
) -> Result<(ChangeSet, usize), Box<dyn std::error::Error>> {
    if from.trim().is_empty() || to.trim().is_empty() {
        return Err(
            "diff with two arguments requires non-empty <TARGET> and <TO> paths"
                .to_string()
                .into(),
        );
    }
    let from_path = Path::new(from);
    let to_path = Path::new(to);
    if !from_path.is_file() {
        return Err(format!("diff source file not found: {}", from_path.display()).into());
    }
    if !to_path.is_file() {
        return Err(format!("diff target file not found: {}", to_path.display()).into());
    }
    if let (Some(from_snapshot), Some(to_snapshot)) =
        (try_snapshot(from_path), try_snapshot(to_path))
    {
        return Ok((compare_snapshots(&from_snapshot, &to_snapshot, from, to), 0));
    }
    if let (Some(from_registry), Some(to_registry)) =
        (try_registry(from_path), try_registry(to_path))
    {
        return Ok((
            compare_registries(&from_registry, &to_registry, from, to),
            0,
        ));
    }
    Err(
        "diff expects two scan snapshots (snapshot.json) or two registries (registry.yaml/json)"
            .to_string()
            .into(),
    )
}

fn emit_diff(
    set: &ChangeSet,
    suppressed: usize,
    format: OutputFormat,
    lang: ExportLang,
    out_dir: Option<&str>,
) -> CliResult {
    let markdown = render_changeset_markdown_with_lang(set, lang);
    let json = serde_json::to_string_pretty(set)?;
    if let Some(directory) = out_dir {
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
        return Ok(());
    }
    match format {
        OutputFormat::Json => println!("{json}"),
        OutputFormat::Text => {
            print!("{markdown}");
            if suppressed > 0 {
                match lang {
                    ExportLang::En => {
                        println!("Suppressed confirmed-field comment review entries: {suppressed}")
                    }
                    ExportLang::Zh => {
                        println!("已抑制已确认字段注释复核条目: {suppressed}")
                    }
                }
            }
        }
    }
    Ok(())
}

fn missing_baseline_message(project_dir: &Path, lang: ExportLang) -> String {
    match lang {
        ExportLang::En => format!(
            "No previous snapshot baseline (snapshot.previous.json) exists yet in {}; this is the first scan baseline.",
            project_dir.display()
        ),
        ExportLang::Zh => format!(
            "项目 {} 尚无上一次扫描基线 (snapshot.previous.json)，当前为首次扫描基线。",
            project_dir.display()
        ),
    }
}

fn print_missing_baseline(project_dir: &Path, format: OutputFormat, lang: ExportLang) -> CliResult {
    let message = missing_baseline_message(project_dir, lang);
    match format {
        OutputFormat::Json => {
            let payload = serde_json::json!({
                "status": "no_previous_baseline",
                "project_dir": project_dir.display().to_string(),
                "message": message,
            });
            println!("{}", serde_json::to_string_pretty(&payload)?);
        }
        OutputFormat::Text => println!("{message}"),
    }
    Ok(())
}

fn try_snapshot(path: &Path) -> Option<ScanSnapshot> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str::<ScanSnapshot>(&text).ok()
}

fn try_registry(path: &Path) -> Option<RegistryDocument> {
    let text = fs::read_to_string(path).ok()?;
    parse_registry_yaml(&text)
        .or_else(|_| parse_registry_json(&text))
        .ok()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use dbcanon_core::project::{ProjectMeta, StoredSqlDocuments};
    use dbcanon_types::{
        AssetStatus, Catalog, ColumnMeta, ColumnRef, Concept, DriverKind, FieldMapping, TableMeta,
    };

    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "dbcanon-diff-{label}-{}-{nanos}",
            std::process::id()
        ))
    }

    fn col(name: &str, ty: &str, comment: Option<&str>) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: ty.to_string(),
            nullable: false,
            comment: comment.map(str::to_string),
            primary_key: false,
            unique: false,
            comment_source: None,
        }
    }

    fn snapshot_with(table_name: &str, columns: Vec<ColumnMeta>) -> ScanSnapshot {
        ScanSnapshot {
            catalog: Catalog {
                foreign_keys: Default::default(),
                tables: vec![TableMeta {
                    name: table_name.to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns,
                }],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        }
    }

    #[test]
    fn single_arg_diff_reports_when_no_previous_baseline_exists() {
        let root = temp_dir("no-baseline");
        let paths = ProjectPaths::new(&root);
        let snap = snapshot_with("orders", vec![col("id", "BIGINT", Some("ID"))]);
        paths
            .save_scan_inputs(
                &ProjectMeta::new(DriverKind::Sqlite),
                &snap,
                &StoredSqlDocuments::default(),
            )
            .unwrap();

        assert!(compute_project_diff(&paths).unwrap().is_none());
        run_diff(DiffArgs {
            target: root.to_string_lossy().into_owned(),
            to: None,
            out: None,
            format: OutputFormat::Text,
            lang: None,
        })
        .unwrap();
        on_scan_complete(&paths, OutputFormat::Text, ExportLang::En, true).unwrap();
        on_scan_complete(&paths, OutputFormat::Text, ExportLang::En, false).unwrap();

        let err = run_diff(DiffArgs {
            target: root.to_string_lossy().into_owned(),
            to: None,
            out: Some(root.join("out").to_string_lossy().into_owned()),
            format: OutputFormat::Text,
            lang: Some("en".to_string()),
        })
        .unwrap_err()
        .to_string();
        assert!(err.contains("snapshot.previous.json"), "{err}");

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn single_arg_diff_suppresses_confirmed_schema_qualified_comment_churn_and_writes_out() {
        let root = temp_dir("project-diff");
        let paths = ProjectPaths::new(&root);
        let prev = snapshot_with(
            "analytics.orders",
            vec![
                col("id", "BIGINT", Some("Order ID")),
                col("note", "TEXT", Some("Old note")),
            ],
        );
        let curr = snapshot_with(
            "analytics.orders",
            vec![
                col("id", "BIGINT", Some("Order ID")),
                col("note", "TEXT", Some("New note")),
                col("amount", "NUMERIC", Some("Order amount")),
            ],
        );
        let mut registry = RegistryDocument::new();
        registry.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "analytics.orders".to_string(),
                column: "note".to_string(),
            },
            concept_id: Some("c_note".to_string()),
            status: AssetStatus::Confirmed,
            confidence: None,
            evidence: Vec::new(),
            draft: None,
            updated_at: None,
            updated_by: None,
        });
        paths
            .save_scan_inputs(
                &ProjectMeta::new(DriverKind::Postgres),
                &prev,
                &StoredSqlDocuments::default(),
            )
            .unwrap();
        paths.archive_snapshot().unwrap();
        paths
            .save_scan_inputs(
                &ProjectMeta::new(DriverKind::Postgres),
                &curr,
                &StoredSqlDocuments::default(),
            )
            .unwrap();
        paths.save_registry(&registry).unwrap();

        let (set, suppressed) = compute_project_diff(&paths).unwrap().unwrap();
        assert_eq!(suppressed, 2);
        assert!(set.comment_changes.is_empty());
        assert_eq!(set.columns_added.len(), 1);
        assert_eq!(set.columns_added[0].column, "amount");

        let out_dir = root.join("diff-out");
        run_diff(DiffArgs {
            target: root.to_string_lossy().into_owned(),
            to: None,
            out: Some(out_dir.to_string_lossy().into_owned()),
            format: OutputFormat::Text,
            lang: Some("zh".to_string()),
        })
        .unwrap();
        let md = fs::read_to_string(out_dir.join("changeset.md")).unwrap();
        assert!(md.contains("# 变更集"), "{md}");
        assert!(md.contains("analytics.orders.amount"), "{md}");
        let json_text = fs::read_to_string(out_dir.join("changeset.json")).unwrap();
        let parsed: ChangeSet = serde_json::from_str(&json_text).unwrap();
        assert_eq!(parsed.columns_added.len(), 1);
        assert!(parsed.comment_changes.is_empty());

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn two_arg_diff_compares_snapshots_and_registries() {
        let root = temp_dir("two-args");
        fs::create_dir_all(&root).unwrap();
        let snap1 = root.join("s1.json");
        let snap2 = root.join("s2.json");
        fs::write(
            &snap1,
            serde_json::to_string(&snapshot_with("orders", vec![col("id", "INT", None)])).unwrap(),
        )
        .unwrap();
        fs::write(
            &snap2,
            serde_json::to_string(&snapshot_with("orders", vec![col("id", "BIGINT", None)]))
                .unwrap(),
        )
        .unwrap();

        let (set, _) =
            compare_two_paths(&snap1.to_string_lossy(), &snap2.to_string_lossy()).unwrap();
        assert_eq!(set.type_changes.len(), 1);
        assert_eq!(set.type_changes[0].before.as_deref(), Some("INT"));
        assert_eq!(set.type_changes[0].after.as_deref(), Some("BIGINT"));

        let reg1 = root.join("r1.yaml");
        let reg2 = root.join("r2.yaml");
        let mut doc1 = RegistryDocument::new();
        let mut doc2 = RegistryDocument::new();
        doc2.concepts.push(Concept {
            id: "c_new".to_string(),
            name: "Revenue".to_string(),
            kind: "measure".to_string(),
            entity: None,
            definition: None,
            aliases: Vec::new(),
            status: AssetStatus::Confirmed,
            confidence: None,
        });
        doc1.concepts.push(Concept {
            id: "c_old".to_string(),
            name: "Legacy".to_string(),
            kind: "concept".to_string(),
            entity: None,
            definition: None,
            aliases: Vec::new(),
            status: AssetStatus::Inferred,
            confidence: None,
        });
        dbcanon_export::write_registry_yaml(&reg1, &doc1).unwrap();
        dbcanon_export::write_registry_yaml(&reg2, &doc2).unwrap();

        let (reg_set, _) =
            compare_two_paths(&reg1.to_string_lossy(), &reg2.to_string_lossy()).unwrap();
        assert_eq!(reg_set.concepts_added, vec!["c_new".to_string()]);
        assert_eq!(reg_set.concepts_removed, vec!["c_old".to_string()]);

        assert!(compare_two_paths(&snap1.to_string_lossy(), &reg2.to_string_lossy()).is_err());

        fs::remove_dir_all(&root).unwrap();
    }
}
