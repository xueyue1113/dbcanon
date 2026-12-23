use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use dbcanon_export::context::{
    build_schema_document, render_llms_txt, render_traps_markdown, split_confirmed_schema,
    ContextExportInput, LlmsTxtOptions, INFERRED_CONCEPTS_FILE, LLMS_TXT_FILE, SCHEMA_JSON_FILE,
    TRAPS_MD_FILE,
};
use dbcanon_export::knowledge::{
    render_knowledge_with_options, FieldSemantic, KnowledgeRenderOptions, SemanticMap,
    KNOWLEDGE_DIR,
};
use dbcanon_export::registry::{to_json, to_yaml, RegistryDocument};
use dbcanon_types::assets::{AssetSource, SOURCE_KNOWLEDGE_BASE, VIEW_DEFINITION_UNPARSEABLE};
use dbcanon_types::time::now_iso8601;
use dbcanon_types::{AssetStatus, Catalog, DbCanonError, ExportLang, ScanSnapshot};

use dbcanon_sql::dialect::SqlDialect;

use crate::assets::{analyze_gaps, render_gaps_markdown_with_lang, view_inventory};
use crate::issue::{is_resolved, resolution_note};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishOutcome {
    pub directory: PathBuf,
    pub files: Vec<PathBuf>,
    pub confirmed_fields: usize,
    pub resolved_issues: usize,
    pub open_issues: usize,
    pub notes: Vec<String>,
}

pub const KNOWLEDGE_DIR_ZH: &str = "知识库";
pub const REPORT_DIR_ZH: &str = "报告";

pub fn knowledge_dir(project_root: &Path) -> PathBuf {
    project_root.join(KNOWLEDGE_DIR)
}

pub fn knowledge_dir_name(lang: ExportLang) -> &'static str {
    match lang {
        ExportLang::Zh => KNOWLEDGE_DIR_ZH,
        ExportLang::En => KNOWLEDGE_DIR,
    }
}

pub fn report_dir_name(lang: ExportLang) -> &'static str {
    match lang {
        ExportLang::Zh => REPORT_DIR_ZH,
        ExportLang::En => crate::project::REPORT_DIR,
    }
}

pub fn knowledge_dir_for(project_root: &Path, lang: ExportLang) -> PathBuf {
    project_root.join(knowledge_dir_name(lang))
}

fn field_ref(text: &str, known: &HashSet<(String, String)>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for token in
        text.split(|c: char| c.is_whitespace() || "，。；、（）()【】[]{}:：,;".contains(c))
    {
        let cleaned = token.trim_matches(|c: char| matches!(c, '`' | '"' | '\''));
        let Some((table, column)) = cleaned.rsplit_once('.') else {
            continue;
        };
        let table = table
            .trim_matches(|c: char| matches!(c, '`' | '"' | '\''))
            .trim();
        let column = column
            .trim_matches(|c: char| matches!(c, '`' | '"' | '\''))
            .trim();
        if table.is_empty() || column.is_empty() {
            continue;
        }
        let key = (table.to_string(), column.to_string());
        if known.contains(&key) && !out.contains(&key) {
            out.push(key);
        }
    }
    out
}

pub fn build_semantics(registry: &RegistryDocument, catalog: &Catalog) -> SemanticMap {
    let names: HashMap<&str, &str> = registry
        .concepts
        .iter()
        .map(|concept| (concept.id.as_str(), concept.name.as_str()))
        .collect();
    let mut semantics: SemanticMap = BTreeMap::new();
    for mapping in &registry.field_mappings {
        if mapping.status != AssetStatus::Confirmed {
            continue;
        }
        let Some(concept_id) = mapping.concept_id.as_deref() else {
            continue;
        };
        let concept = names
            .get(concept_id)
            .map(|name| (*name).to_string())
            .unwrap_or_else(|| concept_id.to_string());
        semantics.insert(
            (mapping.field.table.clone(), mapping.field.column.clone()),
            FieldSemantic {
                concept: Some(concept),
                concept_id: Some(concept_id.to_string()),
                note: None,
            },
        );
    }
    let known: HashSet<(String, String)> = catalog
        .tables
        .iter()
        .flat_map(|table| {
            table
                .columns
                .iter()
                .map(|column| (table.name.clone(), column.name.clone()))
        })
        .collect();
    for issue in &registry.issues {
        if !is_resolved(issue) {
            continue;
        }
        let Some(note) = resolution_note(issue) else {
            continue;
        };
        for key in field_ref(&note, &known) {
            let entry = semantics.entry(key).or_default();
            if entry.note.is_none() {
                entry.note = Some(note.clone());
            }
        }
    }
    semantics
}

fn open_issue_count(registry: &RegistryDocument) -> usize {
    registry
        .issues
        .iter()
        .filter(|issue| !is_resolved(issue))
        .count()
}

fn resolved_issue_count(registry: &RegistryDocument) -> usize {
    registry
        .issues
        .iter()
        .filter(|issue| is_resolved(issue))
        .count()
}

fn gaps_markdown_adjusted(
    snapshot: &ScanSnapshot,
    registry: &RegistryDocument,
    include_temporary: bool,
    lang: ExportLang,
) -> String {
    let mut scoped = registry.clone();
    scoped.issues.retain(|issue| !is_resolved(issue));
    let gaps = analyze_gaps(snapshot, &scoped, include_temporary);
    let mut markdown =
        render_gaps_markdown_with_lang(&gaps, snapshot, include_temporary, lang, true);
    let resolved: Vec<&dbcanon_types::Issue> = registry
        .issues
        .iter()
        .filter(|issue| is_resolved(issue))
        .collect();
    if resolved.is_empty() {
        return markdown;
    }
    match lang {
        ExportLang::En => {
            markdown.push_str("\n## Resolved Semantic Issues\n\n");
            markdown.push_str(
                "These issues have been resolved manually and removed from open gaps; resolution notes are published with the knowledge base.\n\n",
            );
            for issue in resolved {
                let note = resolution_note(issue).unwrap_or_default();
                markdown.push_str(&format!(
                    "- {} {} ({}): {}\n",
                    issue.kind, issue.id, issue.severity, note
                ));
            }
        }
        ExportLang::Zh => {
            markdown.push_str("\n## 已处置的语义冲突\n\n");
            markdown.push_str("这些问题已由人给出处置，从缺口清单移出，备注随知识库一起发布。\n\n");
            for issue in resolved {
                let note = resolution_note(issue).unwrap_or_default();
                markdown.push_str(&format!(
                    "- {} {}（{}）：{}\n",
                    issue.kind, issue.id, issue.severity, note
                ));
            }
        }
    }
    markdown
}

fn staged_directory(root: &Path) -> Result<PathBuf, DbCanonError> {
    let parent = root.parent().ok_or_else(|| {
        DbCanonError::InvalidInput(format!(
            "knowledge directory has no parent: {}",
            root.display()
        ))
    })?;
    fs::create_dir_all(parent).map_err(|error| DbCanonError::Io(error.to_string()))?;
    let name = root
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "knowledge".to_string());
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or(0);
    Ok(parent.join(format!("{name}.staging.{}.{}", std::process::id(), nanos)))
}

fn write_staged(root: &Path, files: &[(String, String)]) -> Result<Vec<PathBuf>, DbCanonError> {
    let staging = staged_directory(root)?;
    if staging.exists() {
        fs::remove_dir_all(&staging).map_err(|error| DbCanonError::Io(error.to_string()))?;
    }
    fs::create_dir_all(&staging).map_err(|error| DbCanonError::Io(error.to_string()))?;
    for (name, content) in files {
        let path = staging.join(name);
        if let Some(parent) = path.parent() {
            if let Err(error) = fs::create_dir_all(parent) {
                let _ = fs::remove_dir_all(&staging);
                return Err(DbCanonError::Io(error.to_string()));
            }
        }
        if let Err(error) = fs::write(&path, content) {
            let _ = fs::remove_dir_all(&staging);
            return Err(DbCanonError::Io(error.to_string()));
        }
    }
    let backup = if root.exists() {
        let mut bak = staged_directory(root)?;
        if let Some(file_name) = bak.file_name().and_then(|value| value.to_str()) {
            bak.set_file_name(file_name.replacen(".staging.", ".bak.", 1));
        }
        if bak.exists() {
            let _ = fs::remove_dir_all(&bak);
        }
        fs::rename(root, &bak).map_err(|error| {
            let _ = fs::remove_dir_all(&staging);
            DbCanonError::Io(error.to_string())
        })?;
        Some(bak)
    } else {
        None
    };
    if let Err(error) = fs::rename(&staging, root) {
        if let Some(bak) = backup {
            let _ = fs::rename(&bak, root);
        }
        let _ = fs::remove_dir_all(&staging);
        return Err(DbCanonError::Io(error.to_string()));
    }
    if let Some(bak) = backup {
        let _ = fs::remove_dir_all(&bak);
    }
    let mut written: Vec<PathBuf> = files.iter().map(|(name, _)| root.join(name)).collect();
    written.sort();
    Ok(written)
}

fn infer_dialect(registry: &RegistryDocument) -> String {
    registry
        .sources
        .iter()
        .find_map(|source| source.dialect.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("unknown")
        .to_string()
}

pub fn publish_knowledge(
    project_root: &Path,
    snapshot: &ScanSnapshot,
    registry: &RegistryDocument,
    source_label: &str,
    include_temporary: bool,
) -> Result<PublishOutcome, DbCanonError> {
    publish_knowledge_with_lang(
        project_root,
        snapshot,
        registry,
        source_label,
        include_temporary,
        ExportLang::En,
    )
}

pub fn publish_knowledge_with_lang(
    project_root: &Path,
    snapshot: &ScanSnapshot,
    registry: &RegistryDocument,
    source_label: &str,
    include_temporary: bool,
    lang: ExportLang,
) -> Result<PublishOutcome, DbCanonError> {
    let catalog = &snapshot.catalog;
    let semantics = build_semantics(registry, catalog);
    let confirmed_fields = semantics.len();
    let gaps_markdown = gaps_markdown_adjusted(snapshot, registry, include_temporary, lang);
    let generated_at = now_iso8601();
    let bundle = render_knowledge_with_options(
        catalog,
        &gaps_markdown,
        source_label,
        &generated_at,
        &semantics,
        KnowledgeRenderOptions {
            lang,
            context_files: true,
            source_inside_folder: false,
        },
    );
    let dialect_name = infer_dialect(registry);
    let dialect = SqlDialect::from_name(&dialect_name).unwrap_or(SqlDialect::Generic);
    let unparseable_views: Vec<String> = view_inventory(snapshot, dialect)
        .into_iter()
        .filter(|view| view.definition_status == VIEW_DEFINITION_UNPARSEABLE)
        .map(|view| view.name)
        .collect();
    let schema_doc = build_schema_document(&ContextExportInput {
        tool_version: env!("CARGO_PKG_VERSION"),
        generated_at: &generated_at,
        lang,
        source: AssetSource {
            kind: SOURCE_KNOWLEDGE_BASE.to_string(),
            label: if source_label.trim().is_empty() {
                "knowledge".to_string()
            } else {
                source_label.to_string()
            },
            dialect: dialect_name.clone(),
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
            table_link_prefix: "tables",
            navigation_link: Some("NAVIGATION.md"),
            dictionary_link: Some("dictionary.md"),
            comment_index_link: Some("comment-index.md"),
            inferred_concepts_link: Some(INFERRED_CONCEPTS_FILE),
            unconfirmed_concepts: split.inferred.concepts.len(),
            unconfirmed_metrics: split.inferred.metrics.len(),
            source_inside_folder: false,
        },
    );
    let traps_md = render_traps_markdown(&schema_doc);
    let schema_json = to_json(&split.confirmed)?;
    let inferred_json = to_json(&split.inferred)?;
    let registry_yaml = to_yaml(registry)?;

    let mut all_files = bundle.files;
    all_files.push((LLMS_TXT_FILE.to_string(), llms_txt));
    all_files.push((TRAPS_MD_FILE.to_string(), traps_md));
    all_files.push((SCHEMA_JSON_FILE.to_string(), schema_json));
    all_files.push((INFERRED_CONCEPTS_FILE.to_string(), inferred_json));
    all_files.push((crate::assets::REGISTRY_YAML_FILE.to_string(), registry_yaml));

    let directory = knowledge_dir_for(project_root, lang);
    let files = write_staged(&directory, &all_files)?;
    let mut notes = bundle.notes;
    notes.push(match lang {
        ExportLang::En => format!(
            "{} field(s) with confirmed semantics, {} resolved issue(s), {} open issue(s)",
            confirmed_fields,
            resolved_issue_count(registry),
            open_issue_count(registry)
        ),
        ExportLang::Zh => format!(
            "已确认口径 {} 个字段，已处置冲突 {} 个，仍待处置 {} 个",
            confirmed_fields,
            resolved_issue_count(registry),
            open_issue_count(registry)
        ),
    });
    Ok(PublishOutcome {
        directory,
        files,
        confirmed_fields,
        resolved_issues: resolved_issue_count(registry),
        open_issues: open_issue_count(registry),
        notes,
    })
}

pub fn publish_assets(
    project_root: &Path,
    snapshot: &ScanSnapshot,
    registry: &RegistryDocument,
    source_label: &str,
    lang: ExportLang,
) -> Result<PublishOutcome, DbCanonError> {
    let mut outcome =
        publish_knowledge_with_lang(project_root, snapshot, registry, source_label, false, lang)?;

    let paths = crate::project::ProjectPaths::new(project_root);
    let annotations = paths.load_project_annotations().unwrap_or_default();
    let enriched_catalog = crate::annotations::apply_annotations(&snapshot.catalog, &annotations);
    let enriched_snapshot = ScanSnapshot {
        catalog: enriched_catalog.clone(),
        routines: snapshot.routines.clone(),
        profiles: snapshot.profiles.clone(),
    };
    let counts = dbcanon_export::knowledge::knowledge_counts(&enriched_catalog);
    let gaps = analyze_gaps(&enriched_snapshot, registry, false);
    let semantics = build_semantics(registry, &enriched_catalog);
    let generated_at = now_iso8601();
    let dialect = SqlDialect::from_name(&infer_dialect(registry)).unwrap_or(SqlDialect::Generic);
    let report_files = crate::reports::render_asset_reports(&crate::reports::ReportInput {
        snapshot: &enriched_snapshot,
        catalog: &enriched_catalog,
        gaps: &gaps,
        registry,
        semantics: &semantics,
        counts: &counts,
        source_label,
        generated_at: &generated_at,
        lang,
        dialect,
        changeset: None,
        sql_documents: 0,
        sql_failures: 0,
    });

    let mut contract_rows = crate::confirmed::contract_rows_from_registry(registry);
    let contract_path = crate::reports::locate_confirmed_contract(project_root);
    if contract_path.is_file() {
        if let Ok(text) = fs::read_to_string(&contract_path) {
            if let Ok(existing) = dbcanon_export::confirmed::parse_confirmed_contract(&text) {
                let mut times = BTreeMap::new();
                for row in &existing {
                    if !row.confirmed_at.trim().is_empty() {
                        times.insert(row.field.clone(), row.confirmed_at.clone());
                    }
                }
                crate::confirmed::apply_saved_times(&mut contract_rows, &times);
            }
        }
    }
    let (contract_rel, contract_body) = crate::reports::render_contract_file(&contract_rows, lang);

    crate::reports::remove_legacy_report_files(project_root);
    let mut written: Vec<PathBuf> = Vec::new();
    for (rel, body) in report_files
        .into_iter()
        .chain(std::iter::once((contract_rel, contract_body)))
    {
        let path = project_root.join(&rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| DbCanonError::Io(error.to_string()))?;
        }
        fs::write(&path, body).map_err(|error| DbCanonError::Io(error.to_string()))?;
        written.push(path);
    }

    outcome.directory = project_root.to_path_buf();
    outcome.files.extend(written);
    outcome.notes.push(match lang {
        ExportLang::Zh => "已同步刷新 报告/ 与 knowledge/ 双投影".to_string(),
        ExportLang::En => "Refreshed both the 报告/ and knowledge/ projections".to_string(),
    });
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::schema::{SchemaDocument, SCHEMA_JSON_VERSION};
    use dbcanon_types::{ColumnMeta, ColumnRef, Concept, Evidence, FieldMapping, Issue, TableMeta};

    fn column(name: &str) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: "BIGINT".to_string(),
            nullable: false,
            comment: Some("注释".to_string()),
            primary_key: false,
            unique: false,
            comment_source: None,
        }
    }

    fn snapshot() -> ScanSnapshot {
        ScanSnapshot {
            catalog: Catalog {
                foreign_keys: Default::default(),
                tables: vec![
                    TableMeta {
                        name: "orders".to_string(),
                        kind: "table".to_string(),
                        comment: Some("订单".to_string()),
                        columns: vec![column("amount")],
                    },
                    TableMeta {
                        name: "refunds".to_string(),
                        kind: "table".to_string(),
                        comment: Some("退款".to_string()),
                        columns: vec![column("amount")],
                    },
                ],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        }
    }

    fn registry_with(mapping_status: AssetStatus, issue_resolved: bool) -> RegistryDocument {
        let mut registry = RegistryDocument::new();
        registry.concepts.push(Concept {
            id: "concept_amount".to_string(),
            name: "订单金额".to_string(),
            kind: "measure".to_string(),
            entity: None,
            definition: None,
            aliases: Vec::new(),
            status: mapping_status,
            confidence: None,
        });
        registry.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "orders".to_string(),
                column: "amount".to_string(),
            },
            concept_id: Some("concept_amount".to_string()),
            status: mapping_status,
            confidence: None,
            evidence: Vec::new(),
            draft: None,
            updated_at: None,
            updated_by: None,
        });
        let mut issue = Issue {
            id: "issue_metric_conflict_1".to_string(),
            kind: "metric_conflict".to_string(),
            severity: "medium".to_string(),
            evidence: vec![Evidence {
                kind: "expression".to_string(),
                summary: "SUM(amount) @ orders (monthly)".to_string(),
                source: Some("monthly".to_string()),
                score: None,
                data_verified: false,
            }],
            status: AssetStatus::Conflict,
            source: Some("monthly".to_string()),
        };
        if issue_resolved {
            issue.status = AssetStatus::Confirmed;
            issue.evidence.push(Evidence {
                kind: crate::issue::KIND_ISSUE_RESOLUTION.to_string(),
                summary: "以第一个口径为准：orders.amount 为订单金额".to_string(),
                source: Some(crate::issue::SOURCE_MANUAL.to_string()),
                score: None,
                data_verified: false,
            });
        }
        registry.issues.push(issue);
        registry
    }

    fn temp_root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "dbcanon-publish-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn semantics_only_carry_confirmed_mappings_and_resolution_notes() {
        let snapshot = snapshot();
        let registry = registry_with(AssetStatus::Pending, false);
        assert!(build_semantics(&registry, &snapshot.catalog).is_empty());
        let confirmed = registry_with(AssetStatus::Confirmed, true);
        let semantics = build_semantics(&confirmed, &snapshot.catalog);
        let entry = semantics
            .get(&("orders".to_string(), "amount".to_string()))
            .unwrap();
        assert_eq!(entry.concept.as_deref(), Some("订单金额"));
        assert!(entry.note.as_deref().unwrap().contains("以第一个口径为准"));
    }

    #[test]
    fn field_ref_resolves_schema_qualified_postgres_column_references() {
        let mut known = HashSet::new();
        known.insert(("analytics.orders".to_string(), "amount".to_string()));
        known.insert(("orders".to_string(), "total".to_string()));
        let refs = field_ref(
            "Use analytics.orders.amount and `orders.total` rather than missing.col.",
            &known,
        );
        assert_eq!(
            refs,
            vec![
                ("analytics.orders".to_string(), "amount".to_string()),
                ("orders".to_string(), "total".to_string()),
            ]
        );
    }

    #[test]
    fn publishing_defaults_to_english_and_writes_context_artifacts() {
        let root = temp_root("bundle");
        let snapshot = snapshot();
        let registry = registry_with(AssetStatus::Confirmed, true);
        let outcome = publish_knowledge(&root, &snapshot, &registry, "test", false).unwrap();
        assert!(outcome.directory.ends_with("knowledge"));
        let dictionary = fs::read_to_string(outcome.directory.join("dictionary.md")).unwrap();
        assert!(dictionary.contains("Confirmed Concept"));
        assert!(dictionary.contains("订单金额"));
        let table = fs::read_to_string(outcome.directory.join("tables").join("orders.md")).unwrap();
        assert!(table.contains("Confirmed Concept"));
        assert!(table.contains("订单金额"));
        let refunds =
            fs::read_to_string(outcome.directory.join("tables").join("refunds.md")).unwrap();
        assert!(!refunds.contains("订单金额"));
        let gaps = fs::read_to_string(outcome.directory.join("gaps.md")).unwrap();
        assert!(gaps.contains("Resolved Semantic Issues"));

        let llms = fs::read_to_string(outcome.directory.join("llms.txt")).unwrap();
        assert!(llms.contains("[orders](tables/orders.md)"));
        assert!(!llms.contains("knowledge/tables/"));
        assert!(outcome.directory.join("traps.md").is_file());
        assert!(outcome.directory.join("registry.yaml").is_file());
        let schema_text = fs::read_to_string(outcome.directory.join("schema.json")).unwrap();
        let schema: SchemaDocument = serde_json::from_str(&schema_text).unwrap();

        assert_eq!(schema.schema_version, SCHEMA_JSON_VERSION);
        schema.validate().unwrap();
        assert!(outcome.directory.join("comment-index.md").is_file());
        let readme = fs::read_to_string(outcome.directory.join("README.md")).unwrap();
        assert!(readme.contains("not a meaning"));
        assert!(readme.contains("How The Numbers Are Counted"));
        let problems = crate::assets::knowledge_reference_problems(&outcome.directory);
        assert!(
            problems.is_empty(),
            "{}",
            problems.join(
                "
"
            )
        );
        let machine_paths =
            crate::assets::generated_absolute_path_problems(&[&outcome.directory], &[]);
        assert!(machine_paths.is_empty(), "{}", machine_paths.join("\n"));
        let traps = fs::read_to_string(outcome.directory.join("traps.md")).unwrap();
        for line in traps.lines() {
            assert!(
                line.chars().count() <= dbcanon_export::context::MAX_TRAP_LINE_CHARS,
                "traps.md line of {} chars exceeds the limit",
                line.chars().count()
            );
        }
        let gaps = fs::read_to_string(outcome.directory.join("gaps.md")).unwrap();
        assert!(
            !gaps.contains("gaps.json"),
            "knowledge gaps.md must not point at a file that is not published next to it"
        );
        assert!(gaps.contains("traps.md"));

        assert_eq!(outcome.confirmed_fields, 1);
        assert_eq!(outcome.resolved_issues, 1);
        assert_eq!(outcome.open_issues, 0);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn publishing_supports_zh_lang() {
        let root = temp_root("bundle-zh");
        let snapshot = snapshot();
        let registry = registry_with(AssetStatus::Confirmed, true);
        let outcome =
            publish_knowledge_with_lang(&root, &snapshot, &registry, "test", false, ExportLang::Zh)
                .unwrap();
        let dictionary = fs::read_to_string(outcome.directory.join("dictionary.md")).unwrap();
        assert!(dictionary.contains("已确认口径"));
        let gaps = fs::read_to_string(outcome.directory.join("gaps.md")).unwrap();
        assert!(gaps.contains("已处置的语义冲突"));
        let llms = fs::read_to_string(outcome.directory.join("llms.txt")).unwrap();
        assert!(llms.contains("表与视图索引"));
        assert!(llms.contains("仅作线索，不得作为答案依据"));
        let gaps = fs::read_to_string(outcome.directory.join("gaps.md")).unwrap();
        assert!(
            !gaps.contains("gaps.json"),
            "zh knowledge gaps.md must not point at a file that is not published next to it"
        );
        let readme = fs::read_to_string(outcome.directory.join("README.md")).unwrap();
        assert!(readme.contains("不是口径"));
        assert!(readme.contains("数字怎么算"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn publishing_replaces_stale_table_documents() {
        let root = temp_root("replace");
        let snapshot = snapshot();
        let registry = registry_with(AssetStatus::Confirmed, false);
        let first = publish_knowledge(&root, &snapshot, &registry, "test", false).unwrap();
        fs::write(first.directory.join("tables").join("ghost.md"), "stale").unwrap();
        let second = publish_knowledge(&root, &snapshot, &registry, "test", false).unwrap();
        assert!(!second.directory.join("tables").join("ghost.md").exists());
        let staged: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("knowledge.staging")
            })
            .collect();
        assert!(staged.is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn publishing_round_trips_through_the_importer() {
        let root = temp_root("roundtrip");
        let snapshot = snapshot();
        let registry = registry_with(AssetStatus::Confirmed, true);
        let outcome = publish_knowledge(&root, &snapshot, &registry, "test", false).unwrap();
        let parsed = dbcanon_export::knowledge::parse_knowledge(&outcome.directory).unwrap();
        assert_eq!(parsed.lang, ExportLang::En);
        assert_eq!(parsed.catalog.tables.len(), snapshot.catalog.tables.len());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn publish_assets_writes_both_report_and_knowledge_projections() {
        let root = temp_root("dual");
        let snapshot = snapshot();
        let registry = registry_with(AssetStatus::Confirmed, false);
        let outcome = publish_assets(&root, &snapshot, &registry, "test", ExportLang::Zh).unwrap();
        assert!(
            root.join(crate::reports::report_path("01-资产总览.md"))
                .is_file(),
            "human report projection missing"
        );
        assert!(
            root.join(crate::reports::confirmed_contract_path())
                .is_file(),
            "confirmed contract missing"
        );
        assert!(
            knowledge_dir_for(&root, ExportLang::Zh)
                .join("dictionary.md")
                .is_file(),
            "knowledge projection missing"
        );
        assert_eq!(outcome.directory, root);
        assert!(outcome
            .files
            .iter()
            .any(|path| path.ends_with("01-资产总览.md")));
        fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    fn publishing_isolates_unconfirmed_concepts_into_their_own_file() {
        let root = temp_root("inferred");
        let snapshot = snapshot();
        let mut registry = registry_with(AssetStatus::Confirmed, true);
        registry.concepts.push(Concept {
            id: "concept_guess".to_string(),
            name: "Guess".to_string(),
            kind: "dimension".to_string(),
            entity: None,
            definition: None,
            aliases: vec!["amount".to_string()],
            status: AssetStatus::Inferred,
            confidence: Some(0.5),
        });
        registry.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "refunds".to_string(),
                column: "amount".to_string(),
            },
            concept_id: Some("concept_guess".to_string()),
            status: AssetStatus::Inferred,
            confidence: Some(0.5),
            evidence: Vec::new(),
            draft: None,
            updated_at: None,
            updated_by: None,
        });

        let outcome = publish_knowledge(&root, &snapshot, &registry, "test", false).unwrap();
        let schema_text = fs::read_to_string(outcome.directory.join("schema.json")).unwrap();
        let schema: SchemaDocument = serde_json::from_str(&schema_text).unwrap();
        assert!(schema
            .concepts
            .iter()
            .all(|concept| concept.id != "concept_guess"));
        assert!(!schema_text.contains("concept_guess"));

        let inferred_text = fs::read_to_string(outcome.directory.join("concepts.inferred.json"))
            .expect("unconfirmed concepts must be written to their own file");
        assert!(inferred_text.contains("concept_guess"));
        assert!(inferred_text.contains("refunds.amount"));
        assert!(inferred_text.contains("UNCONFIRMED"));

        let llms = fs::read_to_string(outcome.directory.join("llms.txt")).unwrap();
        assert!(llms.contains("must NOT be used as answers"));
        assert!(llms.contains("1 unconfirmed inferred concept(s)"));

        let dictionary = fs::read_to_string(outcome.directory.join("dictionary.md")).unwrap();
        assert!(!dictionary.contains("Guess"));
        fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    fn publishing_with_an_absolute_source_label_never_writes_the_path() {
        let root = temp_root("abs-source");
        let snapshot = snapshot();
        let registry = registry_with(AssetStatus::Confirmed, true);
        let outcome = publish_knowledge(
            &root,
            &snapshot,
            &registry,
            "E:/secret/project/snapshot.json",
            false,
        )
        .unwrap();
        let machine = crate::assets::generated_absolute_path_problems(&[&outcome.directory], &[]);
        assert!(
            machine.is_empty(),
            "{}",
            machine.join(
                "
"
            )
        );
        let schema = fs::read_to_string(outcome.directory.join("schema.json")).unwrap();
        assert!(schema.contains("database snapshot (file not inside this folder)"));
        fs::remove_dir_all(&root).unwrap();
    }
}
