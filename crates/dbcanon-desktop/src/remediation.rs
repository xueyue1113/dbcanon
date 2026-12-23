use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_core::project::ProjectPaths;
use dbcanon_export::context::{
    build_schema_document, render_agent_integration_files, render_llms_txt, render_traps_markdown,
    split_confirmed_schema, ContextExportInput, LlmsTxtOptions,
};
use dbcanon_export::dictionary::{render_dictionary_html_with_options, DictionaryOptions};
use dbcanon_export::filter::{
    filter_downstream, filter_snapshot, parse_filter, prefix_groups, ExportFilter, PrefixGroup,
};
use dbcanon_export::impact::{analyze_downstream, DownstreamReport};
use dbcanon_export::knowledge::KnowledgeRenderOptions;
use dbcanon_export::presets::{
    render_preset_bundle, ExportAudience, ExportPreset, PresetRenderOptions, WikiLinkStyle,
};
use dbcanon_export::registry::RegistryDocument;
use dbcanon_export::relations::ForeignKey;
use dbcanon_export::remediation::{
    build_remediations, reconcile_remediations, ReconciledItem, RemediationInput,
    KIND_SUPPLEMENT_COMMENT,
};
use dbcanon_export::remediation_doc::render_remediation_markdown;
use dbcanon_export::sqldraft::{render_confirmed_sql_draft, ConfirmedDraftItem};
use dbcanon_sql::dialect::SqlDialect;
use dbcanon_types::assets::AssetSource;
use dbcanon_types::{DbCanonError, ExportLang, ScanSnapshot};
use serde::{Deserialize, Serialize};

use crate::command_result;

pub const HUMAN_DIR: &str = "report";
pub const PREVIEW_CHARS: usize = 6000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Human,
    Ai,
}

impl Group {
    fn as_str(self) -> &'static str {
        match self {
            Self::Human => "report",
            Self::Ai => "knowledge",
        }
    }
}

struct Descriptor {
    key: &'static str,
    group: Group,
    relative: &'static str,
}

const DESCRIPTORS: [Descriptor; 16] = [
    Descriptor {
        key: "dictionary",
        group: Group::Human,
        relative: "dictionary.html",
    },
    Descriptor {
        key: "remediation",
        group: Group::Human,
        relative: "remediation.md",
    },
    Descriptor {
        key: "inventory",
        group: Group::Human,
        relative: "field-inventory.csv",
    },
    Descriptor {
        key: "downstream",
        group: Group::Human,
        relative: "downstream.md",
    },
    Descriptor {
        key: "manifest",
        group: Group::Ai,
        relative: "manifest.json",
    },
    Descriptor {
        key: "ddl",
        group: Group::Ai,
        relative: "schema.ddl.sql",
    },
    Descriptor {
        key: "joins",
        group: Group::Ai,
        relative: "joins.json",
    },
    Descriptor {
        key: "recipes",
        group: Group::Ai,
        relative: "recipes.md",
    },
    Descriptor {
        key: "llms",
        group: Group::Ai,
        relative: "llms.txt",
    },
    Descriptor {
        key: "traps",
        group: Group::Ai,
        relative: "traps.md",
    },
    Descriptor {
        key: "schema",
        group: Group::Ai,
        relative: "schema.json",
    },
    Descriptor {
        key: "concepts",
        group: Group::Ai,
        relative: "concepts.inferred.json",
    },
    Descriptor {
        key: "agents",
        group: Group::Ai,
        relative: "AGENTS.md",
    },
    Descriptor {
        key: "claude",
        group: Group::Ai,
        relative: "CLAUDE.md",
    },
    Descriptor {
        key: "cursor",
        group: Group::Ai,
        relative: ".cursor/rules/db-context.mdc",
    },
    Descriptor {
        key: "mcp",
        group: Group::Ai,
        relative: "mcp.example.json",
    },
];

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ExportInput {
    pub project_root: String,
    #[serde(default)]
    pub lang: Option<String>,
    #[serde(default)]
    pub keys: Vec<String>,
    #[serde(default)]
    pub prefixes: Option<Vec<String>>,
    #[serde(default)]
    pub preset: ExportPreset,
    #[serde(default)]
    pub audience: ExportAudience,
    #[serde(default)]
    pub wiki_link_style: WikiLinkStyle,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ArtifactInput {
    pub project_root: String,
    pub key: String,
    #[serde(default)]
    pub lang: Option<String>,
    #[serde(default)]
    pub prefixes: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArtifactInfo {
    pub key: String,
    pub group: String,
    pub path: String,
    pub relative: String,
    pub bytes: u64,
    pub exists: bool,
    pub preview: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportBundleResult {
    pub directory: String,
    pub files: Vec<ArtifactInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RemediationEntry {
    pub id: String,
    pub table: String,
    pub column: Option<String>,
    pub kind: String,
    pub local_text: String,
    pub suggestion: String,
    pub issue_kind: Option<String>,
    pub fields: Vec<String>,
    pub reason: Option<String>,
    pub verified: bool,
    pub verified_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RemediationPreview {
    pub items: Vec<RemediationEntry>,
    pub markdown: String,
    pub sql_draft: String,
    pub generated_at: String,
    pub total: usize,
    pub supplement: usize,
    pub resolutions: usize,
    pub cleanup: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct RemediationResolved {
    pub items: Vec<RemediationEntry>,
    pub markdown: String,
    pub has_previous: bool,
    pub note: String,
}

struct Workspace {
    paths: ProjectPaths,
    snapshot: ScanSnapshot,
    registry: RegistryDocument,
    downstream: DownstreamReport,
    dialect: SqlDialect,
    dialect_name: String,
    lang: ExportLang,
    generated_at: String,
    filter: Option<ExportFilter>,
    audience: ExportAudience,
    wiki_link_style: WikiLinkStyle,
}

impl Workspace {
    fn load(
        root_text: &str,
        lang: Option<&str>,
        prefixes: Option<Vec<String>>,
    ) -> Result<Self, DbCanonError> {
        Self::load_with_options(
            root_text,
            lang,
            prefixes,
            ExportAudience::Full,
            WikiLinkStyle::Relative,
        )
    }

    fn load_with_options(
        root_text: &str,
        lang: Option<&str>,
        prefixes: Option<Vec<String>>,
        audience: ExportAudience,
        wiki_link_style: WikiLinkStyle,
    ) -> Result<Self, DbCanonError> {
        let filter = parse_filter(prefixes)?;
        let text = root_text.trim();
        if text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(PathBuf::from(text));
        if !paths.has_snapshot() {
            return Err(DbCanonError::Io(
                "no scan snapshot in project; run a scan first".to_string(),
            ));
        }
        let raw = paths.load_snapshot()?;
        let mut registry = paths
            .load_registry()
            .unwrap_or_else(|_| RegistryDocument::new());
        let annotations = paths.load_project_annotations().unwrap_or_default();
        let catalog = dbcanon_core::annotations::apply_annotations(&raw.catalog, &annotations);
        let mut snapshot = ScanSnapshot {
            catalog,
            routines: raw.routines,
            profiles: raw.profiles,
        };
        if let Some(filter) = filter.as_ref() {
            let all_tables: Vec<String> = snapshot
                .catalog
                .tables
                .iter()
                .map(|table| table.name.clone())
                .collect();
            registry = dbcanon_export::filter::filter_registry(&registry, filter, &all_tables);
            snapshot = filter_snapshot(&snapshot, filter);
        }
        let (dialect, dialect_name) = match paths.load_meta() {
            Ok(meta) => (meta.dialect(), meta.dialect_name().to_string()),
            Err(_) => (SqlDialect::Sqlite, "sqlite".to_string()),
        };
        let documents = paths
            .load_sql_documents()
            .map(|stored| stored.documents)
            .unwrap_or_default();
        let mut downstream = analyze_downstream(
            &snapshot.catalog,
            &snapshot.routines,
            &dialect_name,
            &documents,
        )
        .unwrap_or_default();
        if let Some(filter) = filter.as_ref() {
            downstream = filter_downstream(&downstream, filter);
        }
        let lang = match lang.map(str::trim) {
            Some(value) if value.eq_ignore_ascii_case("en") => ExportLang::En,
            _ => ExportLang::Zh,
        };
        Ok(Self {
            paths,
            snapshot,
            registry,
            downstream,
            dialect,
            dialect_name,
            lang,
            generated_at: dbcanon_types::time::now_iso8601(),
            filter,
            audience,
            wiki_link_style,
        })
    }

    fn source_label(&self) -> String {
        self.paths
            .snapshot_path()
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "snapshot.json".to_string())
    }

    fn foreign_keys(&self) -> Vec<ForeignKey> {
        self.snapshot
            .catalog
            .foreign_keys
            .constraints
            .iter()
            .flat_map(|constraint| {
                let width = constraint
                    .from_columns
                    .len()
                    .min(constraint.to_columns.len());
                (0..width).map(move |index| ForeignKey {
                    table: constraint.from_table.clone(),
                    column: constraint.from_columns[index].clone(),
                    ref_table: constraint.to_table.clone(),
                    ref_column: constraint.to_columns[index].clone(),
                })
            })
            .collect()
    }

    fn dictionary(&self) -> String {
        let governance = self.paths.load_governance().ok();
        render_dictionary_html_with_options(
            &self.snapshot,
            Some(&self.registry),
            Some(&self.downstream),
            &self.foreign_keys(),
            governance.as_ref(),
            DictionaryOptions {
                lang: self.lang,
                generated_at: &self.generated_at,
                source_label: &self.source_label(),
            },
            self.audience,
        )
    }

    fn reconciled_current(&self) -> Vec<ReconciledItem> {
        let items = build_remediations(&RemediationInput {
            snapshot: &self.snapshot,
            registry: Some(&self.registry),
            downstream: Some(&self.downstream),
        });
        reconcile_remediations(
            &items,
            Some(&self.snapshot),
            Some(&self.registry),
            &self.generated_at,
        )
    }

    fn supplement_draft(&self, entries: &[ReconciledItem]) -> String {
        let items: Vec<ConfirmedDraftItem> = entries
            .iter()
            .filter(|entry| entry.item.kind == KIND_SUPPLEMENT_COMMENT)
            .map(|entry| {
                let column = entry.item.column.clone().unwrap_or_default();
                let data_type = self.column_type(&entry.item.table, &column);
                ConfirmedDraftItem {
                    table: entry.item.table.clone(),
                    column,
                    data_type,
                    meaning: entry.item.local_text.clone(),
                    definition: None,
                }
            })
            .collect();
        render_confirmed_sql_draft(&self.dialect_name, &self.generated_at, &items)
    }

    fn column_type(&self, table: &str, column: &str) -> Option<String> {
        self.snapshot
            .catalog
            .tables
            .iter()
            .find(|item| item.name == table)
            .and_then(|item| item.columns.iter().find(|item| item.name == column))
            .map(|item| item.data_type.clone())
    }

    fn field_inventory_csv(&self) -> Result<String, DbCanonError> {
        let rows = dbcanon_core::assets::field_inventory(&self.snapshot);
        Ok(dbcanon_core::assets::render_field_inventory_csv_with_lang(
            &rows, self.lang,
        ))
    }

    fn schema_document(&self) -> Result<dbcanon_types::schema::SchemaDocument, DbCanonError> {
        let semantics =
            dbcanon_core::publish::build_semantics(&self.registry, &self.snapshot.catalog);
        let unparseable: Vec<String> =
            dbcanon_core::assets::view_inventory(&self.snapshot, self.dialect)
                .into_iter()
                .filter(|view| {
                    view.definition_status == dbcanon_types::assets::VIEW_DEFINITION_UNPARSEABLE
                })
                .map(|view| view.name)
                .collect();
        build_schema_document(&ContextExportInput {
            tool_version: env!("CARGO_PKG_VERSION"),
            generated_at: &self.generated_at,
            lang: self.lang,
            source: AssetSource {
                kind: "snapshot".to_string(),
                label: self.source_label(),
                dialect: self.dialect_name.clone(),
            },
            snapshot: &self.snapshot,
            registry: &self.registry,
            semantics: &semantics,
            unparseable_views: &unparseable,
        })
    }

    fn ai_files(&self) -> Result<Vec<(&'static str, String)>, DbCanonError> {
        let document = self.schema_document()?;
        let split = split_confirmed_schema(&document);
        let knowledge_name = dbcanon_core::publish::knowledge_dir_name(self.lang);
        let table_prefix = format!("{knowledge_name}/tables");
        let navigation_link = format!("{knowledge_name}/NAVIGATION.md");
        let dictionary_link = format!("{knowledge_name}/dictionary.md");
        let comment_index_link = format!("{knowledge_name}/comment-index.md");
        let inferred_link = format!("{knowledge_name}/concepts.inferred.json");
        let llms = render_llms_txt(
            &split.confirmed,
            LlmsTxtOptions {
                table_link_prefix: &table_prefix,
                navigation_link: Some(&navigation_link),
                dictionary_link: Some(&dictionary_link),
                comment_index_link: Some(&comment_index_link),
                inferred_concepts_link: Some(&inferred_link),
                unconfirmed_concepts: split.inferred.concepts.len(),
                unconfirmed_metrics: split.inferred.metrics.len(),
                source_inside_folder: false,
            },
        );
        let traps = render_traps_markdown(&document);
        let schema = serde_json::to_string_pretty(&split.confirmed)
            .map_err(|error| DbCanonError::Parse(format!("schema serialize failed: {error}")))?;
        let concepts = serde_json::to_string_pretty(&split.inferred)
            .map_err(|error| DbCanonError::Parse(format!("concepts serialize failed: {error}")))?;
        let integration = render_agent_integration_files(
            &document,
            &[
                dbcanon_types::AgentTarget::Cursor,
                dbcanon_types::AgentTarget::Claude,
                dbcanon_types::AgentTarget::Agents,
            ],
            &table_prefix,
            ".",
        )?;
        let foreign_keys = self.foreign_keys();
        let governance = self.paths.load_governance().ok();
        let ddl = dbcanon_export::ai_assets::render_schema_ddl_with_governance(
            &split.confirmed,
            &self.snapshot,
            governance.as_ref(),
        );
        let joins = dbcanon_export::ai_assets::render_joins_json(
            &self.snapshot,
            Some(&self.downstream),
            &foreign_keys,
            &self.generated_at,
            self.lang,
        )?;
        let recipes = dbcanon_export::ai_assets::render_recipes_markdown(
            &split.confirmed,
            &self.snapshot,
            Some(&self.downstream),
            &foreign_keys,
        );
        let mut files: Vec<(&'static str, String)> = vec![
            ("ddl", ddl),
            ("joins", joins),
            ("recipes", recipes),
            ("llms", llms),
            ("traps", traps),
            ("schema", schema),
            ("concepts", concepts),
        ];
        for (name, body) in integration {
            let key = match name.as_str() {
                dbcanon_export::context::AGENTS_MD_FILE => "agents",
                dbcanon_export::context::CLAUDE_MD_FILE => "claude",
                dbcanon_export::context::CURSOR_RULE_FILE => "cursor",
                dbcanon_export::context::MCP_EXAMPLE_FILE => "mcp",
                _ => continue,
            };
            files.push((key, body));
        }
        Ok(files)
    }

    fn contents(&self) -> Result<Vec<(&'static str, Group, String)>, DbCanonError> {
        let reconciled = self.reconciled_current();
        let mut out: Vec<(&'static str, Group, String)> = vec![
            ("dictionary", Group::Human, self.dictionary()),
            (
                "remediation",
                Group::Human,
                render_remediation_markdown(&reconciled, self.lang),
            ),
            ("inventory", Group::Human, self.field_inventory_csv()?),
            (
                "downstream",
                Group::Human,
                dbcanon_export::impact::render_downstream_markdown(&self.downstream, self.lang),
            ),
        ];
        for (key, body) in self.ai_files()? {
            out.push((key, Group::Ai, body));
        }
        let document = self.schema_document()?;
        let split = split_confirmed_schema(&document);
        let manifest_meta: Vec<(&'static str, String, &'static str, &'static str, &str)> = out
            .iter()
            .filter_map(|(key, group, body)| {
                let descriptor = DESCRIPTORS.iter().find(|item| item.key == *key)?;
                let audience = match group {
                    Group::Ai => "ai",
                    Group::Human => "human",
                };
                let path = match group {
                    Group::Ai => format!(
                        "{}/{}",
                        dbcanon_core::publish::knowledge_dir_name(self.lang),
                        descriptor.relative
                    ),
                    Group::Human => format!(
                        "{}/{}",
                        dbcanon_core::publish::report_dir_name(self.lang),
                        descriptor.relative
                    ),
                };
                let format = if descriptor.relative.ends_with(".sql") {
                    "sql"
                } else if descriptor.relative.ends_with(".json") {
                    "json"
                } else if descriptor.relative.ends_with(".html") {
                    "html"
                } else if descriptor.relative.ends_with(".csv") {
                    "csv"
                } else if descriptor.relative.ends_with(".md")
                    || descriptor.relative.ends_with(".mdc")
                {
                    "markdown"
                } else {
                    "text"
                };
                Some((*key, path, audience, format, body.as_str()))
            })
            .collect();
        let manifest_inputs: Vec<dbcanon_export::ai_assets::ManifestArtifactInput<'_>> =
            manifest_meta
                .iter()
                .map(|(key, path, audience, format, content)| {
                    dbcanon_export::ai_assets::ManifestArtifactInput {
                        key,
                        path: path.as_str(),
                        audience,
                        format,
                        content,
                        purpose: artifact_purpose(key, self.lang),
                    }
                })
                .collect();
        let manifest = dbcanon_export::ai_assets::render_manifest_json(
            &split.confirmed,
            &self.snapshot,
            &manifest_inputs,
        )?;
        out.push(("manifest", Group::Ai, manifest));
        Ok(out)
    }
}

fn artifact_purpose(key: &str, lang: ExportLang) -> &'static str {
    match (key, lang) {
        ("dictionary", ExportLang::Zh) => "离线交互式数据字典（含字段画像、脱敏样例与全局 ER 图）",
        ("dictionary", ExportLang::En) => {
            "Offline interactive data dictionary with profiles, masked samples and ER graph"
        }
        ("remediation", ExportLang::Zh) => "待补齐注释与语义冲突整改建议文档",
        ("remediation", ExportLang::En) => "Remediation guide for missing comments and conflicts",
        ("inventory", ExportLang::Zh) => "全库字段清单 CSV（适用于表格筛选与审计）",
        ("inventory", ExportLang::En) => "Full field inventory CSV for spreadsheet review",
        ("downstream", ExportLang::Zh) => "视图与 SQL 下游引用影响清单",
        ("downstream", ExportLang::En) => "Downstream view and SQL consumer reference list",
        ("ddl", ExportLang::Zh) => "AI 优先读取的紧凑 DDL（内嵌语义状态、枚举占比与值域）",
        ("ddl", ExportLang::En) => "LLM-optimized compact DDL with inline enum and range hints",
        ("joins", ExportLang::Zh) => "AI 专用可信关联路径图（含外键置信度与桥接表识别）",
        ("joins", ExportLang::En) => "AI join graph with confidence labels and bridge tables",
        ("recipes", ExportLang::Zh) => "已确认指标口径、推荐 JOIN 模板与防踩坑 SQL 范例",
        ("recipes", ExportLang::En) => {
            "Verified metric definitions, JOIN templates and SQL playbook"
        }
        ("llms", ExportLang::Zh) => "AI 入口总览与分表索引（llms.txt）",
        ("llms", ExportLang::En) => "AI entry overview and table index (llms.txt)",
        ("traps", ExportLang::Zh) => "写 SQL 前必读的语义陷阱与防踩坑清单",
        ("traps", ExportLang::En) => "Semantic traps and pitfalls checklist before writing SQL",
        ("schema", ExportLang::Zh) => "已确认的标准结构化元数据（schema.json）",
        ("schema", ExportLang::En) => "Canonical confirmed metadata document (schema.json)",
        ("concepts", ExportLang::Zh) => "待人工确认的推断概念与指标清单",
        ("concepts", ExportLang::En) => "Unconfirmed inferred concepts and metrics",
        ("agents", ExportLang::Zh) => "Codex / Windsurf / Antigravity 代理上下文规则",
        ("agents", ExportLang::En) => "Agent context instructions (AGENTS.md)",
        ("claude", ExportLang::Zh) => "Claude Code 项目上下文规则",
        ("claude", ExportLang::En) => "Claude Code project context instructions",
        ("cursor", ExportLang::Zh) => "Cursor IDE 自动挂载数据库规则",
        ("cursor", ExportLang::En) => "Cursor IDE database context rule",
        ("mcp", ExportLang::Zh) => "只读 MCP Server 示例配置（零数据库凭据）",
        ("mcp", ExportLang::En) => "Read-only MCP server example configuration",
        _ => "dbcanon export artifact",
    }
}

fn report_dir(workspace: &Workspace) -> PathBuf {
    workspace
        .paths
        .root
        .join(dbcanon_core::publish::report_dir_name(workspace.lang))
}

fn knowledge_dir(workspace: &Workspace) -> PathBuf {
    dbcanon_core::publish::knowledge_dir_for(&workspace.paths.root, workspace.lang)
}

fn preview_of(text: &str) -> String {
    text.chars().take(PREVIEW_CHARS).collect()
}

fn info_for(key: &str, group: Group, path: &Path, relative: &str) -> ArtifactInfo {
    let exists = path.is_file();
    let bytes = fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    let text = if exists {
        fs::read_to_string(path).unwrap_or_default()
    } else {
        String::new()
    };
    ArtifactInfo {
        key: key.to_string(),
        group: group.as_str().to_string(),
        path: path.to_string_lossy().into_owned(),
        relative: relative.to_string(),
        bytes,
        exists,
        preview: preview_of(&text),
    }
}

fn write_human(
    workspace: &Workspace,
    items: &[(&'static str, String)],
) -> Result<PathBuf, DbCanonError> {
    let directory = report_dir(workspace);
    let mut files: Vec<(String, String)> = Vec::new();
    for (key, body) in items {
        let descriptor = DESCRIPTORS
            .iter()
            .find(|descriptor| descriptor.key == *key)
            .ok_or_else(|| DbCanonError::InvalidInput(format!("unknown artifact key: {key}")))?;
        files.push((descriptor.relative.to_string(), body.clone()));
    }
    let rendered: Vec<(&str, &str)> = files
        .iter()
        .map(|(name, body)| (name.as_str(), body.as_str()))
        .collect();
    dbcanon_export::replace_directory_atomically(&directory, &rendered)?;
    Ok(directory)
}

fn write_ai(
    workspace: &Workspace,
    items: &[(&'static str, String)],
) -> Result<PathBuf, DbCanonError> {
    let directory = knowledge_dir(workspace);
    for (key, body) in items {
        let descriptor = DESCRIPTORS
            .iter()
            .find(|descriptor| descriptor.key == *key)
            .ok_or_else(|| DbCanonError::InvalidInput(format!("unknown artifact key: {key}")))?;
        let path = directory.join(descriptor.relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| DbCanonError::Io(format!("mkdir failed: {error}")))?;
        }
        dbcanon_export::write_text_atomic(&path, body)?;
        if *key == "ddl" {
            let document = workspace.schema_document()?;
            let split = split_confirmed_schema(&document);
            for (rel_slice, slice_body) in
                dbcanon_export::ai_assets::render_domain_ddls(&split.confirmed, &workspace.snapshot)
            {
                let slice_path = directory.join(rel_slice);
                if let Some(parent) = slice_path.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|error| DbCanonError::Io(format!("mkdir failed: {error}")))?;
                }
                dbcanon_export::write_text_atomic(&slice_path, &slice_body)?;
            }
        }
    }
    Ok(directory)
}

fn write_knowledge_base(workspace: &Workspace) -> Result<(), DbCanonError> {
    let semantics =
        dbcanon_core::publish::build_semantics(&workspace.registry, &workspace.snapshot.catalog);
    let gaps = dbcanon_core::assets::analyze_gaps(&workspace.snapshot, &workspace.registry, false);
    let gaps_markdown = dbcanon_core::assets::render_gaps_markdown_with_lang(
        &gaps,
        &workspace.snapshot,
        false,
        workspace.lang,
        true,
    );
    let bundle = dbcanon_export::knowledge::render_knowledge_with_options(
        &workspace.snapshot.catalog,
        &gaps_markdown,
        &workspace.source_label(),
        &workspace.generated_at,
        &semantics,
        KnowledgeRenderOptions {
            lang: workspace.lang,
            context_files: true,
            source_inside_folder: false,
        },
    );
    let directory = knowledge_dir(workspace);
    for (name, body) in &bundle.files {
        let path = directory.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| DbCanonError::Io(format!("mkdir failed: {error}")))?;
        }
        dbcanon_export::write_text_atomic(&path, body)?;
    }
    Ok(())
}

fn write_all(
    workspace: &Workspace,
    selected: Option<&[String]>,
) -> Result<Vec<ArtifactInfo>, DbCanonError> {
    let contents = workspace.contents()?;
    let wanted = |key: &str| match selected {
        Some(keys) => keys.iter().any(|value| value == key),
        None => true,
    };
    let human: Vec<(&'static str, String)> = contents
        .iter()
        .filter(|(key, group, _)| *group == Group::Human && wanted(key))
        .map(|(key, _, body)| (*key, body.clone()))
        .collect();
    let ai: Vec<(&'static str, String)> = contents
        .iter()
        .filter(|(key, group, _)| *group == Group::Ai && wanted(key))
        .map(|(key, _, body)| (*key, body.clone()))
        .collect();
    if !human.is_empty() {
        write_human(workspace, &human)?;
    }
    if !ai.is_empty() {
        write_ai(workspace, &ai)?;
    }
    if selected.is_none() {
        write_knowledge_base(workspace)?;
    }
    let mut infos = Vec::new();
    for (key, group, _) in &contents {
        if !wanted(key) {
            continue;
        }
        let descriptor = DESCRIPTORS
            .iter()
            .find(|descriptor| descriptor.key == *key)
            .ok_or_else(|| DbCanonError::InvalidInput(format!("unknown artifact key: {key}")))?;
        let base = match group {
            Group::Human => report_dir(workspace),
            Group::Ai => knowledge_dir(workspace),
        };
        infos.push(info_for(
            key,
            *group,
            &base.join(descriptor.relative),
            descriptor.relative,
        ));
    }
    Ok(infos)
}

fn entries(rows: &[ReconciledItem]) -> Vec<RemediationEntry> {
    rows.iter()
        .map(|row| RemediationEntry {
            id: row.item.id.clone(),
            table: row.item.table.clone(),
            column: row.item.column.clone(),
            kind: row.item.kind.clone(),
            local_text: row.item.local_text.clone(),
            suggestion: row.item.suggestion.clone(),
            issue_kind: row.item.issue_kind.clone(),
            fields: row.item.fields.clone(),
            reason: Some(row.reason.clone()),
            verified: row.verified,
            verified_at: row.verified_at.clone(),
        })
        .collect()
}

fn count_kind(rows: &[ReconciledItem], kind: &str) -> usize {
    rows.iter().filter(|row| row.item.kind == kind).count()
}

#[tauri::command]
pub fn export_prefix_groups(input: ExportInput) -> Result<Vec<PrefixGroup>, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(root_text);
        if !paths.has_snapshot() {
            return Err(DbCanonError::Io(
                "no scan snapshot in project; run a scan first".to_string(),
            ));
        }
        let snapshot = paths.load_snapshot()?;
        Ok(prefix_groups(&snapshot))
    })
}

fn preset_dir(workspace: &Workspace, preset: ExportPreset) -> PathBuf {
    workspace.paths.root.join("export").join(preset.dir_name())
}

fn collect_preset_files(dir: &Path, root: &Path, out: &mut Vec<ArtifactInfo>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_preset_files(&path, root, out);
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| path.to_string_lossy().into_owned());
            let mut info = info_for(&rel, Group::Human, &path, &rel);
            info.group = "preset".to_string();
            out.push(info);
        }
    }
}

fn write_preset(
    workspace: &Workspace,
    preset: ExportPreset,
) -> Result<(String, Vec<ArtifactInfo>), DbCanonError> {
    let governance = workspace.paths.load_governance().ok();
    let foreign_keys = workspace.foreign_keys();
    let bundle = render_preset_bundle(
        &workspace.snapshot,
        Some(&workspace.registry),
        Some(&workspace.downstream),
        &foreign_keys,
        governance.as_ref(),
        PresetRenderOptions {
            preset,
            audience: workspace.audience,
            wiki_link_style: workspace.wiki_link_style,
            lang: workspace.lang,
            generated_at: &workspace.generated_at,
            source_label: &workspace.source_label(),
            max_rag_chunk_tokens: None,
        },
    );
    let dir = preset_dir(workspace, preset);
    let refs: Vec<(&str, &str)> = bundle
        .files
        .iter()
        .map(|(path, body)| (path.as_str(), body.as_str()))
        .collect();
    dbcanon_export::replace_directory_atomically(&dir, &refs)?;
    let mut files = Vec::with_capacity(bundle.files.len());
    for (rel, _) in &bundle.files {
        let mut info = info_for(rel, Group::Human, &dir.join(rel), rel);
        info.group = "preset".to_string();
        files.push(info);
    }
    Ok((dir.to_string_lossy().into_owned(), files))
}

#[tauri::command]
pub fn export_status(input: ExportInput) -> Result<ExportBundleResult, String> {
    command_result(|| {
        let workspace = Workspace::load_with_options(
            &input.project_root,
            input.lang.as_deref(),
            input.prefixes.clone(),
            input.audience,
            input.wiki_link_style,
        )?;
        if input.preset != ExportPreset::HtmlPortal {
            let dir = preset_dir(&workspace, input.preset);
            let mut files = Vec::new();
            collect_preset_files(&dir, &dir, &mut files);
            return Ok(ExportBundleResult {
                directory: dir.to_string_lossy().into_owned(),
                files,
            });
        }
        let mut files = Vec::new();
        for descriptor in DESCRIPTORS.iter() {
            let group = descriptor.group;
            let base = match group {
                Group::Ai => knowledge_dir(&workspace),
                Group::Human => report_dir(&workspace),
            };
            files.push(info_for(
                descriptor.key,
                group,
                &base.join(descriptor.relative),
                descriptor.relative,
            ));
        }
        Ok(ExportBundleResult {
            directory: report_dir(&workspace).to_string_lossy().into_owned(),
            files,
        })
    })
}

#[tauri::command]
pub fn export_bundle(input: ExportInput) -> Result<ExportBundleResult, String> {
    command_result(|| {
        let workspace = Workspace::load_with_options(
            &input.project_root,
            input.lang.as_deref(),
            input.prefixes.clone(),
            input.audience,
            input.wiki_link_style,
        )?;
        if input.preset != ExportPreset::HtmlPortal {
            let (directory, files) = write_preset(&workspace, input.preset)?;
            return Ok(ExportBundleResult { directory, files });
        }
        let selected = if input.keys.is_empty() {
            None
        } else {
            Some(input.keys.as_slice())
        };
        let files = write_all(&workspace, selected)?;
        let directory = files
            .iter()
            .find(|file| file.group == "report")
            .map(|file| {
                Path::new(&file.path)
                    .parent()
                    .map(|parent| parent.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| report_dir(&workspace).to_string_lossy().into_owned());
        Ok(ExportBundleResult { directory, files })
    })
}

#[tauri::command]
pub fn export_artifact(input: ArtifactInput) -> Result<ArtifactInfo, String> {
    command_result(|| {
        let workspace = Workspace::load(
            &input.project_root,
            input.lang.as_deref(),
            input.prefixes.clone(),
        )?;
        let keys = vec![input.key.trim().to_string()];
        let mut files = write_all(&workspace, Some(keys.as_slice()))?;
        files.pop().ok_or_else(|| {
            DbCanonError::InvalidInput(format!("unknown artifact key: {}", input.key))
        })
    })
}

#[tauri::command]
pub fn remediation_preview(input: ExportInput) -> Result<RemediationPreview, String> {
    command_result(|| {
        let workspace = Workspace::load(
            &input.project_root,
            input.lang.as_deref(),
            input.prefixes.clone(),
        )?;
        let reconciled = workspace.reconciled_current();
        Ok(RemediationPreview {
            items: entries(&reconciled),
            markdown: render_remediation_markdown(&reconciled, workspace.lang),
            sql_draft: workspace.supplement_draft(&reconciled),
            generated_at: workspace.generated_at.clone(),
            total: reconciled.len(),
            supplement: count_kind(&reconciled, KIND_SUPPLEMENT_COMMENT),
            resolutions: count_kind(&reconciled, "issue_resolution"),
            cleanup: count_kind(&reconciled, "cleanup_temporary"),
        })
    })
}

#[tauri::command]
pub fn remediation_resolved_list(input: ExportInput) -> Result<RemediationResolved, String> {
    command_result(|| {
        let workspace = Workspace::load(
            &input.project_root,
            input.lang.as_deref(),
            input.prefixes.clone(),
        )?;
        let previous = workspace.paths.load_previous_snapshot()?;
        let Some(previous) = previous else {
            return Ok(RemediationResolved {
                items: Vec::new(),
                markdown: String::new(),
                has_previous: false,
                note: "还没有上一次扫描留档，先执行一次复扫再对账".to_string(),
            });
        };
        let previous_catalog = dbcanon_core::annotations::apply_annotations(&previous.catalog, &[]);
        let mut previous_snapshot = ScanSnapshot {
            catalog: previous_catalog,
            routines: previous.routines,
            profiles: previous.profiles,
        };
        if let Some(filter) = workspace.filter.as_ref() {
            previous_snapshot = filter_snapshot(&previous_snapshot, filter);
        }
        let items = build_remediations(&RemediationInput {
            snapshot: &previous_snapshot,
            registry: Some(&workspace.registry),
            downstream: Some(&workspace.downstream),
        });
        let reconciled = reconcile_remediations(
            &items,
            Some(&workspace.snapshot),
            Some(&workspace.registry),
            &workspace.generated_at,
        );
        let resolved: Vec<ReconciledItem> =
            reconciled.into_iter().filter(|row| row.verified).collect();
        Ok(RemediationResolved {
            markdown: render_remediation_markdown(&resolved, workspace.lang),
            items: entries(&resolved),
            has_previous: true,
            note: String::new(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_core::project::{ProjectMeta, StoredSqlDocuments};
    use dbcanon_types::{Catalog, ColumnMeta, DriverKind, SourceKind, SqlDocument, TableMeta};

    fn fixture_with(tag: &str, kind: DriverKind) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dbcanon-export-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let paths = ProjectPaths::new(&dir);
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                tables: vec![TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: Some("订单".to_string()),
                    columns: vec![ColumnMeta {
                        name: "member_code".to_string(),
                        data_type: "varchar(32)".to_string(),
                        nullable: true,
                        comment: None,
                        primary_key: false,
                        unique: false,
                        comment_source: None,
                    }],
                }],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let documents = StoredSqlDocuments {
            documents: vec![SqlDocument {
                source_kind: SourceKind::SqlFile,
                source_name: "report.sql".to_string(),
                relative_path: Some("queries/report.sql".to_string()),
                dialect: "sqlite".to_string(),
                text: "select member_code from orders".to_string(),
            }],
            failures: Vec::new(),
        };
        paths
            .save_scan_inputs(&ProjectMeta::new(kind), &snapshot, &documents)
            .unwrap();
        dbcanon_core::annotations::set_human_annotation(
            &paths.annotations_path(),
            "orders",
            "member_code",
            Some("下单会员编号"),
        )
        .unwrap();
        dir
    }

    fn fixture(tag: &str) -> PathBuf {
        fixture_with(tag, DriverKind::Sqlite)
    }

    fn zh_report_dir(dir: &Path) -> PathBuf {
        dir.join(dbcanon_core::publish::report_dir_name(ExportLang::Zh))
    }

    fn zh_knowledge_dir(dir: &Path) -> PathBuf {
        dbcanon_core::publish::knowledge_dir_for(dir, ExportLang::Zh)
    }

    #[test]
    fn bundle_writes_human_and_ai_artifacts_from_real_project() {
        let dir = fixture("bundle");
        let result = export_bundle(ExportInput {
            project_root: dir.to_string_lossy().into_owned(),
            lang: Some("zh".to_string()),
            keys: Vec::new(),
            prefixes: None,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(result.files.len(), DESCRIPTORS.len());
        for file in &result.files {
            assert!(file.bytes > 0, "empty artifact {}", file.key);
            assert!(!file.preview.is_empty(), "no preview for {}", file.key);
        }
        let dictionary = fs::read_to_string(zh_report_dir(&dir).join("dictionary.html")).unwrap();
        assert!(dictionary.contains("离线数据字典"));
        let remediation = fs::read_to_string(zh_report_dir(&dir).join("remediation.md")).unwrap();
        assert!(remediation.contains("member_code"));
        let inventory =
            fs::read_to_string(zh_report_dir(&dir).join("field-inventory.csv")).unwrap();
        assert!(inventory.contains("member_code"));
        let llms = fs::read_to_string(zh_knowledge_dir(&dir).join("llms.txt")).unwrap();
        assert!(llms.contains("orders"));
        let ddl = fs::read_to_string(zh_knowledge_dir(&dir).join("schema.ddl.sql")).unwrap();
        assert!(ddl.contains("CREATE TABLE"));
        let joins = fs::read_to_string(zh_knowledge_dir(&dir).join("joins.json")).unwrap();
        assert!(joins.contains("\"joins_version\""));
        let recipes = fs::read_to_string(zh_knowledge_dir(&dir).join("recipes.md")).unwrap();
        assert!(recipes.contains("recipes.md"));
        let manifest = fs::read_to_string(zh_knowledge_dir(&dir).join("manifest.json")).unwrap();
        assert!(manifest.contains("\"ai_readiness\""));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn single_artifact_export_touches_only_that_file() {
        let dir = fixture("single");
        let info = export_artifact(ArtifactInput {
            project_root: dir.to_string_lossy().into_owned(),
            key: "inventory".to_string(),
            lang: None,
            prefixes: None,
        })
        .unwrap();
        assert_eq!(info.key, "inventory");
        assert!(Path::new(&info.path).is_file());
        assert!(!zh_report_dir(&dir).join("dictionary.html").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn preview_and_resolved_list_report_real_state() {
        let dir = fixture("preview");
        let preview = remediation_preview(ExportInput {
            project_root: dir.to_string_lossy().into_owned(),
            lang: Some("zh".to_string()),
            keys: Vec::new(),
            prefixes: None,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(preview.total, 1);
        assert_eq!(preview.supplement, 1);
        assert!(preview.sql_draft.contains("未执行"));
        assert!(preview.sql_draft.contains("member_code"));
        assert!(preview.sql_draft.contains("手工处理"));
        assert!(preview.markdown.contains("member_code"));

        let resolved = remediation_resolved_list(ExportInput {
            project_root: dir.to_string_lossy().into_owned(),
            lang: None,
            keys: Vec::new(),
            prefixes: None,
            ..Default::default()
        })
        .unwrap();
        assert!(!resolved.has_previous);
        assert!(resolved.items.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_snapshot_is_reported_not_faked() {
        let dir = std::env::temp_dir().join(format!("dbcanon-export-empty-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let error = export_bundle(ExportInput {
            project_root: dir.to_string_lossy().into_owned(),
            lang: None,
            keys: Vec::new(),
            prefixes: None,
            ..Default::default()
        })
        .unwrap_err();
        assert!(error.contains("snapshot"));
        let _ = fs::remove_dir_all(&dir);
    }

    fn empty_scan() -> ScanSnapshot {
        ScanSnapshot {
            catalog: dbcanon_types::Catalog::default(),
            routines: Vec::new(),
            profiles: Vec::new(),
        }
    }

    #[test]
    fn mysql_draft_emits_alter_table_comment_sql() {
        let dir = fixture_with("mysql", DriverKind::Mysql);
        let preview = remediation_preview(ExportInput {
            project_root: dir.to_string_lossy().into_owned(),
            lang: Some("zh".to_string()),
            keys: Vec::new(),
            prefixes: None,
            ..Default::default()
        })
        .unwrap();
        assert!(preview.sql_draft.contains("ALTER TABLE"));
        assert!(preview.sql_draft.contains("MODIFY COLUMN"));
        assert!(preview.sql_draft.contains("COMMENT '下单会员编号'"));
        assert!(preview.sql_draft.contains("varchar(32)"));
        let _ = fs::remove_dir_all(&dir);
    }

    fn prefix_fixture(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dbcanon-export-prefix-{tag}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let paths = ProjectPaths::new(&dir);
        let column = |name: &str| ColumnMeta {
            name: name.to_string(),
            data_type: "varchar(32)".to_string(),
            nullable: true,
            comment: None,
            primary_key: false,
            unique: false,
            comment_source: None,
        };
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                tables: vec![
                    TableMeta {
                        name: "ods_order".to_string(),
                        kind: "table".to_string(),
                        comment: Some("订单".to_string()),
                        columns: vec![column("order_id"), column("amount")],
                    },
                    TableMeta {
                        name: "dwd_customer".to_string(),
                        kind: "table".to_string(),
                        comment: Some("客户".to_string()),
                        columns: vec![column("customer_id"), column("customer_name")],
                    },
                ],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let documents = StoredSqlDocuments {
            documents: vec![SqlDocument {
                source_kind: SourceKind::SqlFile,
                source_name: "report.sql".to_string(),
                relative_path: Some("queries/report.sql".to_string()),
                dialect: "sqlite".to_string(),
                text: "select o.amount from ods_order o join dwd_customer c on o.order_id = c.customer_id".to_string(),
            }],
            failures: Vec::new(),
        };
        paths
            .save_scan_inputs(&ProjectMeta::new(DriverKind::Sqlite), &snapshot, &documents)
            .unwrap();
        dbcanon_core::annotations::set_human_annotation(
            &paths.annotations_path(),
            "ods_order",
            "amount",
            Some("订单金额"),
        )
        .unwrap();
        dbcanon_core::annotations::set_human_annotation(
            &paths.annotations_path(),
            "dwd_customer",
            "customer_id",
            Some("客户编号"),
        )
        .unwrap();
        dir
    }

    #[test]
    fn prefix_groups_summarize_the_project_snapshot() {
        let dir = prefix_fixture("groups");
        let groups = export_prefix_groups(ExportInput {
            project_root: dir.to_string_lossy().into_owned(),
            lang: None,
            keys: Vec::new(),
            prefixes: None,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].prefix, "dwd_");
        assert_eq!(groups[0].tables, 1);
        assert_eq!(groups[0].fields, 2);
        assert_eq!(groups[1].prefix, "ods_");
        assert_eq!(groups[1].tables, 1);
        assert_eq!(groups[1].fields, 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn filtered_bundle_only_contains_the_selected_prefix_in_every_artifact() {
        let dir = prefix_fixture("filtered");
        let result = export_bundle(ExportInput {
            project_root: dir.to_string_lossy().into_owned(),
            lang: Some("zh".to_string()),
            keys: Vec::new(),
            prefixes: Some(vec!["ods_".to_string()]),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(result.files.len(), DESCRIPTORS.len());
        for file in &result.files {
            let body = fs::read_to_string(&file.path).unwrap();
            assert!(
                !body.contains("dwd_customer") && !body.contains("customer_name"),
                "{} leaks unselected table",
                file.key
            );
            if [
                "dictionary",
                "remediation",
                "inventory",
                "downstream",
                "llms",
                "schema",
            ]
            .contains(&file.key.as_str())
            {
                assert!(
                    body.contains("ods_order"),
                    "{} misses selected table",
                    file.key
                );
            }
        }
        let inventory =
            fs::read_to_string(zh_report_dir(&dir).join("field-inventory.csv")).unwrap();
        assert!(inventory.contains("order_id"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn filtered_single_artifact_and_preview_follow_the_same_selection() {
        let dir = prefix_fixture("single-filtered");
        let info = export_artifact(ArtifactInput {
            project_root: dir.to_string_lossy().into_owned(),
            key: "inventory".to_string(),
            lang: Some("zh".to_string()),
            prefixes: Some(vec!["dwd_".to_string()]),
        })
        .unwrap();
        let body = fs::read_to_string(&info.path).unwrap();
        assert!(body.contains("dwd_customer"));
        assert!(!body.contains("ods_order"));
        let preview = remediation_preview(ExportInput {
            project_root: dir.to_string_lossy().into_owned(),
            lang: Some("zh".to_string()),
            keys: Vec::new(),
            prefixes: Some(vec!["dwd_".to_string()]),
            ..Default::default()
        })
        .unwrap();
        assert!(preview.markdown.contains("dwd_customer"));
        assert!(!preview.markdown.contains("ods_order"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_prefix_selection_is_rejected_and_all_prefixes_stay_full() {
        let dir = prefix_fixture("selection");
        let error = export_bundle(ExportInput {
            project_root: dir.to_string_lossy().into_owned(),
            lang: Some("zh".to_string()),
            keys: Vec::new(),
            prefixes: Some(Vec::new()),
            ..Default::default()
        })
        .unwrap_err();
        assert!(error.contains("prefix"));
        assert!(!zh_report_dir(&dir).exists());
        let full = export_bundle(ExportInput {
            project_root: dir.to_string_lossy().into_owned(),
            lang: Some("zh".to_string()),
            keys: Vec::new(),
            prefixes: None,
            ..Default::default()
        })
        .unwrap();
        let full_inventory =
            fs::read_to_string(zh_report_dir(&dir).join("field-inventory.csv")).unwrap();
        let all = export_bundle(ExportInput {
            project_root: dir.to_string_lossy().into_owned(),
            lang: Some("zh".to_string()),
            keys: Vec::new(),
            prefixes: Some(vec!["dwd_".to_string(), "ods_".to_string()]),
            ..Default::default()
        })
        .unwrap();
        let all_inventory =
            fs::read_to_string(zh_report_dir(&dir).join("field-inventory.csv")).unwrap();
        assert_eq!(full.files.len(), DESCRIPTORS.len());
        assert_eq!(all.files.len(), DESCRIPTORS.len());
        assert_eq!(full_inventory, all_inventory);
        assert!(all_inventory.contains("ods_order"));
        assert!(all_inventory.contains("dwd_customer"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_scan_has_no_tables() {
        assert!(empty_scan().catalog.tables.is_empty());
    }

    #[test]
    fn bundle_writes_per_table_documents_with_ddl() {
        let dir = fixture("bundle-tables");
        export_bundle(ExportInput {
            project_root: dir.to_string_lossy().into_owned(),
            lang: Some("zh".to_string()),
            keys: Vec::new(),
            prefixes: None,
            ..Default::default()
        })
        .unwrap();
        let knowledge = zh_knowledge_dir(&dir);
        let table_doc = fs::read_to_string(knowledge.join("tables").join("orders.md")).unwrap();
        assert!(table_doc.contains("CREATE TABLE `orders`"), "{table_doc}");
        assert!(table_doc.contains("```sql"), "{table_doc}");
        assert!(knowledge.join("README.md").is_file());
        assert!(knowledge.join("NAVIGATION.md").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn single_artifact_export_does_not_write_table_documents() {
        let dir = fixture("single-no-tables");
        export_artifact(ArtifactInput {
            project_root: dir.to_string_lossy().into_owned(),
            key: "schema".to_string(),
            lang: None,
            prefixes: None,
        })
        .unwrap();
        assert!(!zh_knowledge_dir(&dir).join("tables").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
