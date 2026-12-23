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
    #[arg(
        long,
        value_name = "NAME",
        help = "Source environment label (e.g. dev or staging) for multi-environment diff summaries."
    )]
    pub env_from: Option<String>,
    #[arg(
        long,
        value_name = "NAME",
        help = "Target environment label (e.g. prod) for multi-environment diff summaries."
    )]
    pub env_to: Option<String>,
    #[arg(
        long,
        help = "Print a PR-ready Markdown summary with environment heading, change statistics, and breaking change callouts."
    )]
    pub markdown: bool,
}

pub fn run_diff(args: DiffArgs) -> CliResult {
    let export_lang = match args.lang.as_deref() {
        Some(value) => ExportLang::parse(value)?,
        None => ExportLang::En,
    };
    if let Some(to) = args.to.as_deref() {
        let (mut set, suppressed) = compare_two_paths(&args.target, to)?;
        apply_env_labels(&mut set, args.env_from.as_deref(), args.env_to.as_deref());
        return emit_diff_with_options(
            &set,
            suppressed,
            args.format,
            export_lang,
            args.out.as_deref(),
            args.env_from.as_deref(),
            args.env_to.as_deref(),
            args.markdown,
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
        Some((mut set, suppressed)) => {
            apply_env_labels(&mut set, args.env_from.as_deref(), args.env_to.as_deref());
            emit_diff_with_options(
                &set,
                suppressed,
                args.format,
                export_lang,
                args.out.as_deref(),
                args.env_from.as_deref(),
                args.env_to.as_deref(),
                args.markdown,
            )
        }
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
        Some((set, suppressed)) => {
            emit_diff_with_options(&set, suppressed, format, lang, None, None, None, false)
        }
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

fn apply_env_labels(set: &mut ChangeSet, env_from: Option<&str>, env_to: Option<&str>) {
    if let Some(from) = env_from.map(str::trim).filter(|s| !s.is_empty()) {
        set.from_label = from.to_string();
    }
    if let Some(to) = env_to.map(str::trim).filter(|s| !s.is_empty()) {
        set.to_label = to.to_string();
    }
}

pub fn render_pr_markdown_summary(
    set: &ChangeSet,
    suppressed: usize,
    lang: ExportLang,
    env_from: Option<&str>,
    env_to: Option<&str>,
) -> String {
    let from_label = env_from
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&set.from_label);
    let to_label = env_to
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&set.to_label);
    let breaking_count = set.tables_removed.len()
        + set.columns_removed.len()
        + set.type_changes.len()
        + set.primary_key_changes.len()
        + set.unique_key_changes.len();

    let mut out = String::new();
    match lang {
        ExportLang::En => {
            out.push_str(&format!(
                "## Schema Diff: `{from_label}` -> `{to_label}`\n\n"
            ));
            if breaking_count > 0 {
                out.push_str(&format!(
                    "> **WARNING: {breaking_count} breaking change(s) detected** — Review carefully before merging or promoting.\n\n"
                ));
            } else if set.summary.total == 0 {
                out.push_str("> **No schema changes detected.**\n\n");
            } else {
                out.push_str(&format!(
                    "> **Non-breaking changes only ({} total).**\n\n",
                    set.summary.total
                ));
            }
            out.push_str("| Metric | Count |\n| --- | ---: |\n");
            out.push_str(&format!("| Tables added | {} |\n", set.tables_added.len()));
            out.push_str(&format!(
                "| Tables removed (breaking) | {} |\n",
                set.tables_removed.len()
            ));
            out.push_str(&format!(
                "| Columns added | {} |\n",
                set.columns_added.len()
            ));
            out.push_str(&format!(
                "| Columns removed (breaking) | {} |\n",
                set.columns_removed.len()
            ));
            out.push_str(&format!(
                "| Type changes (breaking) | {} |\n",
                set.type_changes.len()
            ));
            out.push_str(&format!(
                "| Primary key changes (breaking) | {} |\n",
                set.primary_key_changes.len()
            ));
            out.push_str(&format!(
                "| Unique key changes (breaking) | {} |\n",
                set.unique_key_changes.len()
            ));
            out.push_str(&format!(
                "| Comment changes | {} |\n",
                set.comment_changes.len()
            ));
            out.push_str(&format!("| **Breaking total** | **{breaking_count}** |\n"));
            out.push_str(&format!(
                "| **Total changes** | **{}** |\n\n",
                set.summary.total
            ));
        }
        ExportLang::Zh => {
            out.push_str(&format!(
                "## 结构变更对比：`{from_label}` -> `{to_label}`\n\n"
            ));
            if breaking_count > 0 {
                out.push_str(&format!(
                    "> **警告：检测到 {breaking_count} 项破坏性变更** — 合并或发布至目标环境前请重点复核。\n\n"
                ));
            } else if set.summary.total == 0 {
                out.push_str("> **未检测到结构变更。**\n\n");
            } else {
                out.push_str(&format!(
                    "> **仅包含非破坏性变更（共 {} 项）。**\n\n",
                    set.summary.total
                ));
            }
            out.push_str("| 变更项 | 数量 |\n| --- | ---: |\n");
            out.push_str(&format!("| 新增表 | {} |\n", set.tables_added.len()));
            out.push_str(&format!(
                "| 删除表（破坏性） | {} |\n",
                set.tables_removed.len()
            ));
            out.push_str(&format!("| 新增列 | {} |\n", set.columns_added.len()));
            out.push_str(&format!(
                "| 删除列（破坏性） | {} |\n",
                set.columns_removed.len()
            ));
            out.push_str(&format!(
                "| 类型变更（破坏性） | {} |\n",
                set.type_changes.len()
            ));
            out.push_str(&format!(
                "| 主键变更（破坏性） | {} |\n",
                set.primary_key_changes.len()
            ));
            out.push_str(&format!(
                "| 唯一键变更（破坏性） | {} |\n",
                set.unique_key_changes.len()
            ));
            out.push_str(&format!("| 注释变更 | {} |\n", set.comment_changes.len()));
            out.push_str(&format!("| **破坏性合计** | **{breaking_count}** |\n"));
            out.push_str(&format!("| **变更合计** | **{}** |\n\n", set.summary.total));
        }
    }

    out.push_str("---\n\n");
    out.push_str(&render_changeset_markdown_with_lang(set, lang));
    if suppressed > 0 {
        match lang {
            ExportLang::En => {
                out.push_str(&format!(
                    "\nSuppressed confirmed-field comment review entries: {suppressed}\n"
                ));
            }
            ExportLang::Zh => {
                out.push_str(&format!("\n已抑制已确认字段注释复核条目: {suppressed}\n"));
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn emit_diff_with_options(
    set: &ChangeSet,
    suppressed: usize,
    format: OutputFormat,
    lang: ExportLang,
    out_dir: Option<&str>,
    env_from: Option<&str>,
    env_to: Option<&str>,
    markdown_pr: bool,
) -> CliResult {
    let markdown = if markdown_pr {
        render_pr_markdown_summary(set, suppressed, lang, env_from, env_to)
    } else {
        render_changeset_markdown_with_lang(set, lang)
    };
    let json = serde_json::to_string_pretty(set)?;
    if let Some(directory) = out_dir {
        let files = [
            ("changeset.json".to_string(), json),
            ("changeset.md".to_string(), markdown.clone()),
        ];
        let borrowed: Vec<(&str, &str)> = files
            .iter()
            .map(|(name, body)| (name.as_str(), body.as_str()))
            .collect();
        dbcanon_export::write_directory_atomically(Path::new(directory), &borrowed)?;
        if markdown_pr {
            print!("{markdown}");
        } else {
            println!("changeset written to {directory}");
        }
        return Ok(());
    }
    if markdown_pr {
        print!("{markdown}");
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
            env_from: None,
            env_to: None,
            markdown: false,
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
            env_from: None,
            env_to: None,
            markdown: false,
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
            env_from: None,
            env_to: None,
            markdown: false,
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

    #[test]
    fn pr_markdown_summary_includes_env_labels_stats_and_breaking_callout() {
        let dev = ScanSnapshot {
            catalog: Catalog {
                foreign_keys: Default::default(),
                tables: vec![
                    TableMeta {
                        name: "orders".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![
                            col("id", "INT", Some("ID")),
                            col("legacy_flag", "INT", None),
                        ],
                    },
                    TableMeta {
                        name: "tmp_debug".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![col("id", "INT", None)],
                    },
                ],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let prod = ScanSnapshot {
            catalog: Catalog {
                foreign_keys: Default::default(),
                tables: vec![
                    TableMeta {
                        name: "orders".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![
                            col("id", "BIGINT", Some("ID")),
                            col("currency", "VARCHAR(8)", Some("Currency")),
                        ],
                    },
                    TableMeta {
                        name: "audit_log".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![col("id", "BIGINT", None)],
                    },
                ],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };

        let mut set = compare_snapshots(&dev, &prod, "dev.json", "prod.json");
        apply_env_labels(&mut set, Some("staging"), Some("prod"));
        let md_en =
            render_pr_markdown_summary(&set, 0, ExportLang::En, Some("staging"), Some("prod"));
        assert!(
            md_en.contains("## Schema Diff: `staging` -> `prod`"),
            "{md_en}"
        );
        assert!(
            md_en.contains("WARNING: 3 breaking change(s) detected"),
            "{md_en}"
        );
        assert!(md_en.contains("| Tables added | 1 |"), "{md_en}");
        assert!(
            md_en.contains("| Tables removed (breaking) | 1 |"),
            "{md_en}"
        );
        assert!(md_en.contains("| Columns added | 1 |"), "{md_en}");
        assert!(
            md_en.contains("| Columns removed (breaking) | 1 |"),
            "{md_en}"
        );
        assert!(md_en.contains("| Type changes (breaking) | 1 |"), "{md_en}");
        assert!(md_en.contains("# ChangeSet"), "{md_en}");
        assert!(md_en.contains("orders.currency"), "{md_en}");

        let md_zh = render_pr_markdown_summary(&set, 2, ExportLang::Zh, Some("dev"), Some("prod"));
        assert!(
            md_zh.contains("## 结构变更对比：`dev` -> `prod`"),
            "{md_zh}"
        );
        assert!(md_zh.contains("检测到 3 项破坏性变更"), "{md_zh}");
        assert!(md_zh.contains("| 新增表 | 1 |"), "{md_zh}");
        assert!(md_zh.contains("# 变更集"), "{md_zh}");
        assert!(md_zh.contains("已抑制已确认字段注释复核条目: 2"), "{md_zh}");

        let same_set = compare_snapshots(&prod, &prod, "a", "b");
        let md_clean =
            render_pr_markdown_summary(&same_set, 0, ExportLang::En, Some("staging"), Some("prod"));
        assert!(
            md_clean.contains("No schema changes detected."),
            "{md_clean}"
        );
    }
}
