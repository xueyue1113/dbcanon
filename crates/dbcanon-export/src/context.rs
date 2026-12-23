use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as FmtWrite;

use dbcanon_types::annotations::COMMENT_SOURCE_DB;
use dbcanon_types::assets::{is_temporary_object, AssetSource};
use dbcanon_types::schema::{
    SchemaColumn, SchemaDocument, SchemaTable, SchemaTrap, SCHEMA_JSON_VERSION,
};
use dbcanon_types::{
    AgentTarget, AssetStatus, Concept, DbCanonError, ExportLang, FieldMapping, Issue, Metric,
    ScanSnapshot,
};
use serde::Serialize;

use crate::knowledge::{
    column_comment_confirmed, document_paths_for_sorted_names, has_comment, same_name_fields,
    source_display, SemanticMap, TABLES_DIR,
};
use crate::registry::RegistryDocument;

pub const LLMS_TXT_FILE: &str = "llms.txt";
pub const TRAPS_MD_FILE: &str = "traps.md";
pub const SCHEMA_JSON_FILE: &str = "schema.json";
pub const INFERRED_CONCEPTS_FILE: &str = "concepts.inferred.json";
pub const CURSOR_RULE_FILE: &str = ".cursor/rules/db-context.mdc";
pub const CLAUDE_MD_FILE: &str = "CLAUDE.md";
pub const AGENTS_MD_FILE: &str = "AGENTS.md";
pub const MCP_EXAMPLE_FILE: &str = "mcp.example.json";
pub const DBCANON_CONTEXT_START: &str = "<!-- dbcanon:context:start -->";
pub const DBCANON_CONTEXT_END: &str = "<!-- dbcanon:context:end -->";

pub const TRAP_METRIC_CONFLICT: &str = "metric_conflict";
pub const TRAP_SAME_COMMENT_DIFFERENT_DATA: &str = "same_comment_different_data";
pub const TRAP_SAME_NAME_DIFFERENT_MEANING: &str = "same_name_different_meaning";
pub const TRAP_CROSS_TABLE_FIELD: &str = "cross_table_field_name";
pub const TRAP_TEMPORARY_OBJECT: &str = "temporary_object";
pub const TRAP_UNPARSEABLE_VIEW: &str = "unparseable_view";
pub const TRAP_MISSING_VIEW_DEFINITION: &str = "missing_view_definition";
pub const TRAP_SQL_PARSE_FAILURE: &str = "sql_parse_failure";
pub const TRAP_SOURCE_FAILURE: &str = "source_failure";

#[derive(Debug, Clone)]
pub struct ContextExportInput<'a> {
    pub tool_version: &'a str,
    pub generated_at: &'a str,
    pub lang: ExportLang,
    pub source: AssetSource,
    pub snapshot: &'a ScanSnapshot,
    pub registry: &'a RegistryDocument,
    pub semantics: &'a SemanticMap,
    pub unparseable_views: &'a [String],
}

#[derive(Debug, Clone, Copy)]
pub struct LlmsTxtOptions<'a> {
    pub table_link_prefix: &'a str,
    pub navigation_link: Option<&'a str>,
    pub dictionary_link: Option<&'a str>,
    pub comment_index_link: Option<&'a str>,
    pub inferred_concepts_link: Option<&'a str>,
    pub unconfirmed_concepts: usize,
    pub unconfirmed_metrics: usize,
    pub source_inside_folder: bool,
}

impl Default for LlmsTxtOptions<'_> {
    fn default() -> Self {
        Self {
            table_link_prefix: "knowledge/tables",
            navigation_link: Some("knowledge/NAVIGATION.md"),
            dictionary_link: Some("knowledge/dictionary.md"),
            comment_index_link: Some("knowledge/comment-index.md"),
            inferred_concepts_link: Some("knowledge/concepts.inferred.json"),
            unconfirmed_concepts: 0,
            unconfirmed_metrics: 0,
            source_inside_folder: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InferredConcept {
    #[serde(flatten)]
    pub concept: Concept,
    pub mapped_columns: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InferredConceptsDocument {
    pub schema_version: String,
    pub tool_version: String,
    pub generated_at: String,
    pub lang: ExportLang,
    pub warning: String,
    pub concepts: Vec<InferredConcept>,
    pub metrics: Vec<Metric>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SchemaSplit {
    pub confirmed: SchemaDocument,
    pub inferred: InferredConceptsDocument,
}

pub fn unconfirmed_warning(lang: ExportLang) -> &'static str {
    match lang {
        ExportLang::En => "Every concept and metric in this file is UNCONFIRMED: they are machine inferences, not human-approved meanings. Use them only as leads. Never answer a meaning question from this file; take confirmed meanings from schema.json, the `Confirmed Concept` column of dictionary.md and tables/*.md, and the raw source comments.",
        ExportLang::Zh => "本文件中的概念与指标全部未经人工确认，属于机器推断，不是口径。只能当线索使用，不得作为答案依据；需要口径时请以 schema.json 中已确认的概念、dictionary.md 与 tables/*.md 的「已确认口径」列，以及源库注释原文为准。",
    }
}

pub fn split_confirmed_schema(doc: &SchemaDocument) -> SchemaSplit {
    let mut inferred_columns: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for table in &doc.tables {
        for column in &table.columns {
            if column.semantic_status == "confirmed" {
                continue;
            }
            if let Some(concept_id) = column.concept_id.as_deref() {
                inferred_columns
                    .entry(concept_id.to_string())
                    .or_default()
                    .push(format!("{}.{}", table.name, column.name));
            }
        }
    }

    let mut confirmed = doc.clone();
    confirmed
        .concepts
        .retain(|concept| concept.status == AssetStatus::Confirmed);
    confirmed
        .metrics
        .retain(|metric| metric.status == AssetStatus::Confirmed);
    for table in &mut confirmed.tables {
        for column in &mut table.columns {
            if column.semantic_status != "confirmed" {
                column.concept_id = None;
                column.concept_name = None;
            }
        }
    }

    let concepts: Vec<InferredConcept> = doc
        .concepts
        .iter()
        .filter(|concept| concept.status != AssetStatus::Confirmed)
        .map(|concept| InferredConcept {
            concept: concept.clone(),
            mapped_columns: inferred_columns
                .get(&concept.id)
                .cloned()
                .unwrap_or_default(),
        })
        .collect();
    let metrics: Vec<Metric> = doc
        .metrics
        .iter()
        .filter(|metric| metric.status != AssetStatus::Confirmed)
        .cloned()
        .collect();

    SchemaSplit {
        confirmed,
        inferred: InferredConceptsDocument {
            schema_version: doc.schema_version.clone(),
            tool_version: doc.tool_version.clone(),
            generated_at: doc.generated_at.clone(),
            lang: doc.lang,
            warning: unconfirmed_warning(doc.lang).to_string(),
            concepts,
            metrics,
        },
    }
}

fn status_str(status: AssetStatus) -> &'static str {
    match status {
        AssetStatus::Confirmed => "confirmed",
        AssetStatus::Inferred => "inferred",
        AssetStatus::Conflict => "conflict",
        AssetStatus::Pending => "pending",
    }
}

fn status_rank(status: AssetStatus) -> u8 {
    match status {
        AssetStatus::Confirmed => 0,
        AssetStatus::Conflict => 1,
        AssetStatus::Inferred => 2,
        AssetStatus::Pending => 3,
    }
}

fn sanitize_id_part(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "item".to_string()
    } else {
        trimmed.to_string()
    }
}

fn next_unique_id(base: &str, used: &mut HashSet<String>) -> String {
    let root = if base.trim().is_empty() {
        "trap".to_string()
    } else {
        base.trim().to_string()
    };
    if used.insert(root.clone()) {
        return root;
    }
    let mut seq = 2usize;
    loop {
        let candidate = format!("{root}_{seq}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
        seq += 1;
    }
}

fn trap_is_verified_semantic(trap: &SchemaTrap) -> bool {
    trap.resolved
        && trap.kind == dbcanon_types::semantic::ISSUE_KIND_SEMANTIC_MISMATCH
        && trap
            .resolution_note
            .as_deref()
            .and_then(dbcanon_types::semantic::resolution_action)
            == Some(dbcanon_types::semantic::ACTION_CONFIRMED)
}

fn trap_is_ignored_semantic(trap: &SchemaTrap) -> bool {
    trap.resolved
        && trap.kind == dbcanon_types::semantic::ISSUE_KIND_SEMANTIC_MISMATCH
        && trap
            .resolution_note
            .as_deref()
            .and_then(dbcanon_types::semantic::resolution_action)
            == Some(dbcanon_types::semantic::ACTION_IGNORED)
}

fn issue_resolved(issue: &Issue) -> bool {
    issue
        .evidence
        .iter()
        .any(|entry| entry.kind == "issue_resolution")
}

fn issue_resolution_note(issue: &Issue) -> Option<String> {
    issue
        .evidence
        .iter()
        .find(|entry| entry.kind == "issue_resolution")
        .map(|entry| entry.summary.clone())
}

fn issue_summary(issue: &Issue) -> String {
    let parts: Vec<&str> = issue
        .evidence
        .iter()
        .filter(|entry| {
            entry.kind != "issue_resolution"
                && entry.kind != "metric_name"
                && entry.kind != dbcanon_types::semantic::EVIDENCE_KIND_SEMANTIC_SIGNATURE
        })
        .map(|entry| entry.summary.trim())
        .filter(|summary| !summary.is_empty())
        .collect();
    if parts.is_empty() {
        issue.kind.clone()
    } else {
        parts.join(" | ")
    }
}

fn issue_subjects(issue: &Issue) -> Vec<String> {
    let mut subjects: Vec<String> = Vec::new();
    for entry in &issue.evidence {
        if entry.kind == "issue_resolution"
            || entry.kind == dbcanon_types::semantic::EVIDENCE_KIND_SEMANTIC_SIGNATURE
        {
            continue;
        }
        if let Some(source) = entry.source.as_deref() {
            let source = source.trim();
            if !source.is_empty() && !subjects.iter().any(|item| item == source) {
                subjects.push(source.to_string());
            }
        }
        if entry.kind == "metric_name" {
            let metric_name = entry.summary.trim();
            if !metric_name.is_empty() && !subjects.iter().any(|item| item == metric_name) {
                subjects.push(metric_name.to_string());
            }
        }
    }
    if subjects.is_empty() {
        if let Some(source) = issue.source.as_deref() {
            let source = source.trim();
            if !source.is_empty() && source != "application" && source != "manual" {
                subjects.push(source.to_string());
            }
        }
    }
    if subjects.is_empty() {
        subjects.push(issue.id.clone());
    }
    subjects
}

pub fn build_schema_document(
    input: &ContextExportInput<'_>,
) -> Result<SchemaDocument, DbCanonError> {
    let concept_names: HashMap<&str, &str> = input
        .registry
        .concepts
        .iter()
        .map(|concept| (concept.id.as_str(), concept.name.as_str()))
        .collect();
    let mut mappings: BTreeMap<(&str, &str), &FieldMapping> = BTreeMap::new();
    for mapping in &input.registry.field_mappings {
        let key = (mapping.field.table.as_str(), mapping.field.column.as_str());
        match mappings.get(&key) {
            Some(existing) if status_rank(existing.status) <= status_rank(mapping.status) => {}
            _ => {
                mappings.insert(key, mapping);
            }
        }
    }

    let mut raw_tables: Vec<&dbcanon_types::TableMeta> =
        input.snapshot.catalog.tables.iter().collect();
    raw_tables.sort_by(|left, right| left.name.cmp(&right.name));

    let mut tables: Vec<SchemaTable> = Vec::with_capacity(raw_tables.len());
    for table in &raw_tables {
        let primary_key: Vec<String> = table
            .columns
            .iter()
            .filter(|column| column.primary_key)
            .map(|column| column.name.clone())
            .collect();
        let unique_columns: Vec<String> = table
            .columns
            .iter()
            .filter(|column| column.unique)
            .map(|column| column.name.clone())
            .collect();
        let columns: Vec<SchemaColumn> = table
            .columns
            .iter()
            .map(|column| {
                let mapping = mappings
                    .get(&(table.name.as_str(), column.name.as_str()))
                    .copied();
                let concept_id = mapping.and_then(|entry| entry.concept_id.clone());
                let concept_name = concept_id
                    .as_deref()
                    .and_then(|id| concept_names.get(id).copied())
                    .map(str::to_string)
                    .or_else(|| {
                        input
                            .semantics
                            .get(&(table.name.clone(), column.name.clone()))
                            .and_then(|sem| sem.concept.clone())
                    });
                let semantic_status = mapping
                    .map(|entry| status_str(entry.status))
                    .unwrap_or("none")
                    .to_string();
                let note = input
                    .semantics
                    .get(&(table.name.clone(), column.name.clone()))
                    .and_then(|sem| sem.note.clone());
                SchemaColumn {
                    name: column.name.clone(),
                    data_type: column.data_type.clone(),
                    nullable: column.nullable,
                    primary_key: column.primary_key,
                    unique: column.unique,
                    comment: column.comment.clone(),
                    comment_source: column.comment_source.clone().or_else(|| {
                        has_comment(column.comment.as_deref())
                            .then(|| COMMENT_SOURCE_DB.to_string())
                    }),
                    concept_id,
                    concept_name,
                    semantic_status,
                    note,
                }
            })
            .collect();
        tables.push(SchemaTable {
            name: table.name.clone(),
            kind: table.kind.clone(),
            comment: table.comment.clone(),
            temporary: is_temporary_object(&table.name),
            primary_key,
            unique_columns,
            columns,
        });
    }

    let mut traps: Vec<SchemaTrap> = Vec::new();
    let mut used_ids: HashSet<String> = HashSet::new();
    let mut parse_failure_subjects: HashSet<String> = HashSet::new();

    for issue in &input.registry.issues {
        let subjects = issue_subjects(issue);
        if issue.kind == TRAP_SQL_PARSE_FAILURE {
            for subject in &subjects {
                parse_failure_subjects.insert(subject.clone());
            }
        }
        traps.push(SchemaTrap {
            id: next_unique_id(&issue.id, &mut used_ids),
            kind: issue.kind.clone(),
            severity: issue.severity.clone(),
            status: status_str(issue.status).to_string(),
            summary: issue_summary(issue),
            subjects,
            resolved: issue_resolved(issue),
            resolution_note: issue_resolution_note(issue),
        });
    }

    for entry in same_name_fields(&input.snapshot.catalog) {
        if entry.table_count <= 1 {
            continue;
        }
        let inconsistent = entry.data_types.len() > 1 || entry.comments.len() > 1;
        let severity = if inconsistent { "medium" } else { "low" };
        let summary = match input.lang {
            ExportLang::En => format!(
                "Column `{}` appears in {} tables ({}) with {} data type(s) and {} distinct comment(s)",
                entry.column,
                entry.table_count,
                entry.tables.join(", "),
                entry.data_types.len(),
                entry.comments.len()
            ),
            ExportLang::Zh => format!(
                "字段 `{}` 出现在 {} 张表中（{}），包含 {} 种数据类型和 {} 种注释",
                entry.column,
                entry.table_count,
                entry.tables.join(", "),
                entry.data_types.len(),
                entry.comments.len()
            ),
        };
        traps.push(SchemaTrap {
            id: next_unique_id(
                &format!("trap_cross_table_{}", sanitize_id_part(&entry.column)),
                &mut used_ids,
            ),
            kind: TRAP_CROSS_TABLE_FIELD.to_string(),
            severity: severity.to_string(),
            status: "pending".to_string(),
            summary,
            subjects: entry.tables,
            resolved: false,
            resolution_note: None,
        });
    }

    for table in &raw_tables {
        if !is_temporary_object(&table.name) {
            continue;
        }
        let summary = match input.lang {
            ExportLang::En => format!(
                "Temporary or backup object `{}` ({}) — avoid in production queries and metrics",
                table.name, table.kind
            ),
            ExportLang::Zh => format!(
                "疑似临时或备份对象 `{}`（{}），应避免用于生产查询与指标口径",
                table.name, table.kind
            ),
        };
        traps.push(SchemaTrap {
            id: next_unique_id(
                &format!("trap_temp_{}", sanitize_id_part(&table.name)),
                &mut used_ids,
            ),
            kind: TRAP_TEMPORARY_OBJECT.to_string(),
            severity: "medium".to_string(),
            status: "pending".to_string(),
            summary,
            subjects: vec![table.name.clone()],
            resolved: false,
            resolution_note: None,
        });
    }

    let unparseable_set: BTreeSet<&str> =
        input.unparseable_views.iter().map(String::as_str).collect();
    for table in &raw_tables {
        if !table.kind.eq_ignore_ascii_case("view") {
            continue;
        }
        if parse_failure_subjects.contains(&table.name) {
            continue;
        }
        let routine = input
            .snapshot
            .routines
            .iter()
            .find(|routine| routine.name == table.name);
        if unparseable_set.contains(table.name.as_str()) {
            let summary = match input.lang {
                ExportLang::En => format!(
                    "View `{}` definition SQL could not be parsed cleanly",
                    table.name
                ),
                ExportLang::Zh => format!("视图 `{}` 的定义 SQL 无法正常解析", table.name),
            };
            traps.push(SchemaTrap {
                id: next_unique_id(
                    &format!("trap_unparseable_view_{}", sanitize_id_part(&table.name)),
                    &mut used_ids,
                ),
                kind: TRAP_UNPARSEABLE_VIEW.to_string(),
                severity: "high".to_string(),
                status: "pending".to_string(),
                summary,
                subjects: vec![table.name.clone()],
                resolved: false,
                resolution_note: None,
            });
            continue;
        }
        let has_sql = routine
            .and_then(|item| item.sql.as_deref())
            .map(|sql| !sql.trim().is_empty())
            .unwrap_or(false);
        if !has_sql {
            let reason = routine
                .and_then(|item| item.unavailable_reason.as_deref())
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let summary = match (input.lang, reason) {
                (ExportLang::En, Some(reason)) => {
                    format!("View `{}` definition missing ({reason})", table.name)
                }
                (ExportLang::En, None) => {
                    format!("View `{}` definition SQL is missing", table.name)
                }
                (ExportLang::Zh, Some(reason)) => {
                    format!("视图 `{}` 缺少定义 SQL（{reason}）", table.name)
                }
                (ExportLang::Zh, None) => {
                    format!("视图 `{}` 缺少定义 SQL", table.name)
                }
            };
            traps.push(SchemaTrap {
                id: next_unique_id(
                    &format!("trap_missing_view_{}", sanitize_id_part(&table.name)),
                    &mut used_ids,
                ),
                kind: TRAP_MISSING_VIEW_DEFINITION.to_string(),
                severity: "medium".to_string(),
                status: "pending".to_string(),
                summary,
                subjects: vec![table.name.clone()],
                resolved: false,
                resolution_note: None,
            });
        }
    }

    for failure in &input.registry.coverage.failures {
        if parse_failure_subjects.contains(&failure.subject) {
            continue;
        }
        let summary = match input.lang {
            ExportLang::En => format!("Source `{}` failed: {}", failure.subject, failure.reason),
            ExportLang::Zh => format!(
                "来源 `{}` 读取或解析失败：{}",
                failure.subject, failure.reason
            ),
        };
        traps.push(SchemaTrap {
            id: next_unique_id(
                &format!("trap_source_failure_{}", sanitize_id_part(&failure.subject)),
                &mut used_ids,
            ),
            kind: TRAP_SOURCE_FAILURE.to_string(),
            severity: "high".to_string(),
            status: "pending".to_string(),
            summary,
            subjects: vec![failure.subject.clone()],
            resolved: false,
            resolution_note: None,
        });
    }

    let document = SchemaDocument {
        schema_version: SCHEMA_JSON_VERSION.to_string(),
        tool_version: input.tool_version.to_string(),
        generated_at: input.generated_at.to_string(),
        lang: input.lang,
        source: AssetSource {
            label: source_display(&input.source.label, input.lang, false),
            ..input.source.clone()
        },
        tables,
        concepts: input.registry.concepts.clone(),
        metrics: input.registry.metrics.clone(),
        traps,
    };
    document.validate()?;
    Ok(document)
}

fn table_link_for(rel_table_doc: &str, prefix: &str) -> String {
    let trimmed_prefix = prefix.trim_end_matches('/');
    let file_part = rel_table_doc
        .strip_prefix(&format!("{TABLES_DIR}/"))
        .unwrap_or(rel_table_doc);
    if trimmed_prefix.is_empty() {
        file_part.to_string()
    } else {
        format!("{trimmed_prefix}/{file_part}")
    }
}

fn comment_coverage_percent(doc: &SchemaDocument) -> String {
    let total: usize = doc.tables.iter().map(|table| table.columns.len()).sum();
    if total == 0 {
        return "0.0%".to_string();
    }
    let commented: usize = doc
        .tables
        .iter()
        .flat_map(|table| table.columns.iter())
        .filter(|col| {
            has_comment(col.comment.as_deref()) && col.comment_source.as_deref() != Some("ai")
        })
        .count();
    format!("{:.1}%", commented as f64 * 100.0 / total as f64)
}

fn collect_analytical_traps(doc: &SchemaDocument) -> Vec<String> {
    let mut analytical_traps: Vec<String> = Vec::new();
    for table in &doc.tables {
        if table.temporary {
            continue;
        }
        let is_base = table.kind.eq_ignore_ascii_case("table");
        if is_base && !table.columns.iter().any(|c| c.primary_key) {
            let line = match doc.lang {
                ExportLang::En => format!(
                    "- `{}`: base table has no declared PRIMARY KEY — verify row grain before JOIN/SUM to avoid silent fan-out.",
                    table.name
                ),
                ExportLang::Zh => format!(
                    "- `{}`：基础表未声明主键，JOIN 或 SUM 聚合前请先核实唯一粒度，防止静默扇出放大。",
                    table.name
                ),
            };
            analytical_traps.push(clamp_chars(&line, MAX_TRAP_LINE_CHARS));
        }
        let soft_cols: Vec<&str> = table
            .columns
            .iter()
            .filter(|c| {
                let n = c.name.to_ascii_lowercase();
                n == "is_deleted" || n == "deleted_at" || n == "is_active"
            })
            .map(|c| c.name.as_str())
            .collect();
        if !soft_cols.is_empty() {
            let line = match doc.lang {
                ExportLang::En => format!(
                    "- `{}`: contains soft-delete/status guard column(s) ({}) — filter explicitly in WHERE.",
                    table.name,
                    soft_cols.join(", ")
                ),
                ExportLang::Zh => format!(
                    "- `{}`：包含软删除/有效状态字段（{}），统计分析时须在 WHERE 中显式过滤。",
                    table.name,
                    soft_cols.join(", ")
                ),
            };
            analytical_traps.push(clamp_chars(&line, MAX_TRAP_LINE_CHARS));
        }
        if table.columns.len() >= 40 {
            let line = match doc.lang {
                ExportLang::En => format!(
                    "- `{}`: wide table ({} columns) — avoid SELECT *; project only required columns.",
                    table.name,
                    table.columns.len()
                ),
                ExportLang::Zh => format!(
                    "- `{}`：宽表（{} 列），避免 SELECT *，仅投影分析所需字段。",
                    table.name,
                    table.columns.len()
                ),
            };
            analytical_traps.push(clamp_chars(&line, MAX_TRAP_LINE_CHARS));
        }
    }
    analytical_traps.truncate(40);
    analytical_traps
}

pub fn render_llms_txt(doc: &SchemaDocument, options: LlmsTxtOptions<'_>) -> String {
    let table_count = doc
        .tables
        .iter()
        .filter(|table| table.kind.eq_ignore_ascii_case("table"))
        .count();
    let view_count = doc
        .tables
        .iter()
        .filter(|table| table.kind.eq_ignore_ascii_case("view"))
        .count();
    let field_count: usize = doc.tables.iter().map(|table| table.columns.len()).sum();
    let coverage = comment_coverage_percent(doc);
    let confirmed_concepts: Vec<&dbcanon_types::Concept> = doc
        .concepts
        .iter()
        .filter(|concept| concept.status == AssetStatus::Confirmed)
        .collect();
    let confirmed_metrics: Vec<&dbcanon_types::Metric> = doc
        .metrics
        .iter()
        .filter(|metric| metric.status == AssetStatus::Confirmed)
        .collect();
    let open_traps = doc.traps.iter().filter(|trap| !trap.resolved).count();
    let verified_traps = doc
        .traps
        .iter()
        .filter(|trap| trap_is_verified_semantic(trap))
        .count();
    let confirmed_columns = doc
        .tables
        .iter()
        .flat_map(|table| table.columns.iter())
        .filter(|column| column.semantic_status == "confirmed")
        .count();

    let mut out = String::new();
    match doc.lang {
        ExportLang::En => {
            let _ = writeln!(
                out,
                "# dbcanon Database Context: {}\n",
                source_display(&doc.source.label, doc.lang, options.source_inside_folder)
            );
            let _ = writeln!(
                out,
                "> Read-only semantic context for AI coding tools. Schema version `{}` | Dialect `{}` | {} tables, {} views, {} columns ({} commented) | {} confirmed concept(s) covering {} column(s) | {} confirmed metric(s) | {} open traps, {} verified issue(s).\n",
                doc.schema_version,
                doc.source.dialect,
                table_count,
                view_count,
                field_count,
                coverage,
                confirmed_concepts.len(),
                confirmed_columns,
                confirmed_metrics.len(),
                open_traps,
                verified_traps
            );
            let _ = writeln!(
                out,
                "> WARNING: only human-confirmed meanings are facts. `schema.json` carries confirmed concepts and metrics only; {} unconfirmed inferred concept(s) and {} unconfirmed metric(s) are isolated in `{}` and must NOT be used as answers. Field comments are raw source-database text, not meanings.\n",
                options.unconfirmed_concepts,
                options.unconfirmed_metrics,
                options
                    .inferred_concepts_link
                    .unwrap_or(INFERRED_CONCEPTS_FILE)
            );
            let _ = writeln!(out, "## Entry Points\n");
            let _ = writeln!(
                out,
                "- [schema.json](schema.json): Machine-readable schema, column types, concepts, metrics, and traps (`schema_version = {}`).",
                doc.schema_version
            );
            let _ = writeln!(
                out,
                "- [traps.md](traps.md): Metric conflicts, semantic traps, cross-table fields, and temporary objects to avoid."
            );
            let _ = writeln!(
                out,
                "- [registry.yaml](registry.yaml): Full governance registry."
            );
            if let Some(nav) = options.navigation_link {
                let _ = writeln!(out, "- [NAVIGATION.md]({nav}): Table index and counts.");
            }
            if let Some(dict) = options.dictionary_link {
                let _ = writeln!(
                    out,
                    "- [dictionary.md]({dict}): Field dictionary grouped by column name."
                );
            }
            if let Some(index) = options.comment_index_link {
                let _ = writeln!(
                    out,
                    "- [comment-index.md]({index}): Reverse index from each raw comment or confirmed meaning to the field names using it, with field and table counts."
                );
            }
            if let Some(inferred) = options.inferred_concepts_link {
                let _ = writeln!(
                    out,
                    "- [concepts.inferred.json]({inferred}): UNCONFIRMED inferred concepts and metrics; leads only, never an answer source."
                );
            }
            let _ = writeln!(out, "\n## Tables & Views\n");
        }
        ExportLang::Zh => {
            let _ = writeln!(
                out,
                "# dbcanon 数据库语义上下文：{}\n",
                source_display(&doc.source.label, doc.lang, options.source_inside_folder)
            );
            let _ = writeln!(
                out,
                "> 面向 AI 编程工具的只读语义上下文。Schema 版本 `{}` | 方言 `{}` | {} 张表、{} 个视图、{} 个字段（注释覆盖率 {}） | {} 个已确认概念（共覆盖 {} 个字段） | {} 个已确认指标 | {} 个未处置陷阱，{} 个已核实问题。\n",
                doc.schema_version,
                doc.source.dialect,
                table_count,
                view_count,
                field_count,
                coverage,
                confirmed_concepts.len(),
                confirmed_columns,
                confirmed_metrics.len(),
                open_traps,
                verified_traps
            );
            let _ = writeln!(
                out,
                "> 重要：只有人工确认过的口径才是事实。`schema.json` 只含已确认的概念与指标；{} 个未经确认的推断概念与 {} 个未经确认的指标已隔离到 `{}`，仅作线索，不得作为答案依据。字段注释是源库原文，不等于口径。\n",
                options.unconfirmed_concepts,
                options.unconfirmed_metrics,
                options
                    .inferred_concepts_link
                    .unwrap_or(INFERRED_CONCEPTS_FILE)
            );
            let _ = writeln!(out, "## 快速入口\n");
            let _ = writeln!(
                out,
                "- [schema.json](schema.json)：结构化 Schema、字段类型、概念、指标与陷阱（`schema_version = {}`）。",
                doc.schema_version
            );
            let _ = writeln!(
                out,
                "- [traps.md](traps.md)：指标冲突、语义陷阱、同名跨表字段与需规避的临时表。"
            );
            let _ = writeln!(out, "- [registry.yaml](registry.yaml)：完整治理注册表。");
            if let Some(nav) = options.navigation_link {
                let _ = writeln!(out, "- [NAVIGATION.md]({nav})：对象清单与计数汇总。");
            }
            if let Some(dict) = options.dictionary_link {
                let _ = writeln!(out, "- [dictionary.md]({dict})：按字段名归并的字段字典。");
            }
            if let Some(index) = options.comment_index_link {
                let _ = writeln!(
                    out,
                    "- [comment-index.md]({index})：注释/口径 → 字段名 → 字段数与表数 的反向索引。"
                );
            }
            if let Some(inferred) = options.inferred_concepts_link {
                let _ = writeln!(
                    out,
                    "- [concepts.inferred.json]({inferred})：未经人工确认的推断概念与指标，仅作线索，不得作为答案依据。"
                );
            }
            let _ = writeln!(out, "\n## 表与视图索引\n");
        }
    }

    let names: Vec<&str> = doc.tables.iter().map(|table| table.name.as_str()).collect();
    let doc_paths = document_paths_for_sorted_names(&names);
    if doc.tables.is_empty() {
        out.push_str(match doc.lang {
            ExportLang::En => "- (no tables or views)\n",
            ExportLang::Zh => "- （无表或视图）\n",
        });
    } else {
        for (table, rel_doc) in doc.tables.iter().zip(doc_paths.iter()) {
            let mut tags: Vec<&str> = Vec::new();
            if table.kind.eq_ignore_ascii_case("view") {
                tags.push("view");
            }
            if table.temporary {
                tags.push("temp");
            }
            let tag_str = if tags.is_empty() {
                String::new()
            } else {
                format!(" [{}]", tags.join(", "))
            };
            let comment_str = table
                .comment
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| format!(" — {value}"))
                .unwrap_or_default();
            let link_display = match rel_doc {
                Some(path) => {
                    let link = table_link_for(path, options.table_link_prefix);
                    format!("[{}]({})", table.name, link)
                }
                None => table.name.clone(),
            };
            let _ = writeln!(
                out,
                "- {link_display}{tag_str} ({} cols){comment_str}",
                table.columns.len()
            );
        }
    }

    let mut concept_columns: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for table in &doc.tables {
        for column in &table.columns {
            if column.semantic_status == "confirmed" {
                if let Some(concept_id) = column.concept_id.as_deref() {
                    concept_columns
                        .entry(concept_id)
                        .or_default()
                        .push(format!("{}.{}", table.name, column.name));
                }
            }
        }
    }

    match doc.lang {
        ExportLang::En => {
            let _ = writeln!(out, "\n## Confirmed Concepts & Mapped Columns\n");
            if confirmed_concepts.is_empty() {
                let _ = writeln!(
                    out,
                    "- (none confirmed yet; {} unconfirmed inferred concept(s) are isolated in `{}` and are not answers)",
                    options.unconfirmed_concepts,
                    options
                        .inferred_concepts_link
                        .unwrap_or(INFERRED_CONCEPTS_FILE)
                );
            } else {
                for concept in &confirmed_concepts {
                    let cols = concept_columns
                        .get(concept.id.as_str())
                        .map(|list| list.join(", "))
                        .unwrap_or_else(|| "none".to_string());
                    let def = concept
                        .definition
                        .as_deref()
                        .filter(|v| !v.trim().is_empty())
                        .unwrap_or("no definition");
                    let _ = writeln!(
                        out,
                        "- **{}** (`{}`): {} | columns: {}",
                        concept.name, concept.id, def, cols
                    );
                }
            }
            let _ = writeln!(out, "\n## Confirmed Metrics\n");
            if confirmed_metrics.is_empty() {
                let _ = writeln!(
                    out,
                    "- (none confirmed yet; {} unconfirmed metric(s) are isolated in `{}` and are not answers)",
                    options.unconfirmed_metrics,
                    options
                        .inferred_concepts_link
                        .unwrap_or(INFERRED_CONCEPTS_FILE)
                );
            } else {
                for metric in &confirmed_metrics {
                    let def = metric
                        .definition
                        .as_deref()
                        .filter(|v| !v.trim().is_empty())
                        .unwrap_or("confirmed");
                    let _ = writeln!(
                        out,
                        "- **{}** (`{}`): `{}` — {} (sources: {})",
                        metric.name,
                        metric.id,
                        metric.expression,
                        def,
                        if metric.sources.is_empty() {
                            "none".to_string()
                        } else {
                            metric.sources.join(", ")
                        }
                    );
                }
            }
            let _ = writeln!(out, "\n## Traps & Warnings\n");
            let temp_total = doc
                .traps
                .iter()
                .filter(|trap| !trap.resolved && trap.kind == TRAP_TEMPORARY_OBJECT)
                .count();
            let _ = writeln!(
                out,
                "- Open traps: {} (see [traps.md](traps.md) before writing SQL or metrics); {} of them are temporary/backup objects, which gaps.md does not count as review candidates.",
                open_traps, temp_total
            );
            let temp_count = doc.tables.iter().filter(|table| table.temporary).count();
            if temp_count > 0 {
                let _ = writeln!(
                    out,
                    "- Temporary/backup objects detected: {} (avoid in production analytics).",
                    temp_count
                );
            }
        }
        ExportLang::Zh => {
            let _ = writeln!(out, "\n## 已确认概念与映射字段\n");
            if confirmed_concepts.is_empty() {
                let _ = writeln!(
                    out,
                    "- （暂无已确认概念；{} 个未经确认的推断概念已隔离到 `{}`，仅作线索，不是答案）",
                    options.unconfirmed_concepts,
                    options
                        .inferred_concepts_link
                        .unwrap_or(INFERRED_CONCEPTS_FILE)
                );
            } else {
                for concept in &confirmed_concepts {
                    let cols = concept_columns
                        .get(concept.id.as_str())
                        .map(|list| list.join(", "))
                        .unwrap_or_else(|| "无".to_string());
                    let def = concept
                        .definition
                        .as_deref()
                        .filter(|v| !v.trim().is_empty())
                        .unwrap_or("无补充说明");
                    let _ = writeln!(
                        out,
                        "- **{}**（`{}`）：{} | 映射字段：{}",
                        concept.name, concept.id, def, cols
                    );
                }
            }
            let _ = writeln!(out, "\n## 已确认指标\n");
            if confirmed_metrics.is_empty() {
                let _ = writeln!(
                    out,
                    "- （暂无已确认指标；{} 个未经确认的指标已隔离到 `{}`，仅作线索，不是答案）",
                    options.unconfirmed_metrics,
                    options
                        .inferred_concepts_link
                        .unwrap_or(INFERRED_CONCEPTS_FILE)
                );
            } else {
                for metric in &confirmed_metrics {
                    let def = metric
                        .definition
                        .as_deref()
                        .filter(|v| !v.trim().is_empty())
                        .unwrap_or("已确认");
                    let _ = writeln!(
                        out,
                        "- **{}**（`{}`）：`{}` — {}（来源：{}）",
                        metric.name,
                        metric.id,
                        metric.expression,
                        def,
                        if metric.sources.is_empty() {
                            "无".to_string()
                        } else {
                            metric.sources.join(", ")
                        }
                    );
                }
            }
            let _ = writeln!(out, "\n## 陷阱提示\n");
            let temp_total = doc
                .traps
                .iter()
                .filter(|trap| !trap.resolved && trap.kind == TRAP_TEMPORARY_OBJECT)
                .count();
            let _ = writeln!(
                out,
                "- 未处置陷阱共 {} 项（编写 SQL 或指标前请先阅读 [traps.md](traps.md)），其中 {} 项是临时/备份对象，gaps.md 的待复核候选不含它们。",
                open_traps, temp_total
            );
            let temp_count = doc.tables.iter().filter(|table| table.temporary).count();
            if temp_count > 0 {
                let _ = writeln!(
                    out,
                    "- 发现 {} 个疑似临时/备份对象（请勿用于正式统计）。",
                    temp_count
                );
            }
        }
    }

    let _ = has_comment(None);
    let _ = column_comment_confirmed;
    out
}

pub const MAX_TRAP_LINE_CHARS: usize = 2000;
const TRAP_SUBJECT_LIMIT: usize = 12;
const TRAP_SEGMENT_SEPARATOR: &str = " | ";

fn char_len(text: &str) -> usize {
    text.chars().count()
}

fn clamp_chars(text: &str, limit: usize) -> String {
    if char_len(text) <= limit {
        text.to_string()
    } else {
        text.chars().take(limit).collect()
    }
}

fn trap_detail_location(kind: &str, id: &str, lang: ExportLang) -> String {
    let from_registry = !matches!(
        kind,
        TRAP_CROSS_TABLE_FIELD
            | TRAP_TEMPORARY_OBJECT
            | TRAP_UNPARSEABLE_VIEW
            | TRAP_MISSING_VIEW_DEFINITION
            | TRAP_SOURCE_FAILURE
    );
    match (lang, from_registry) {
        (ExportLang::En, true) => {
            format!("`registry.yaml` → issues → id `{id}` → evidence")
        }
        (ExportLang::En, false) => format!("`schema.json` → traps → id `{id}` → summary"),
        (ExportLang::Zh, true) => {
            format!("`registry.yaml` 的 issues → id `{id}` → evidence")
        }
        (ExportLang::Zh, false) => format!("`schema.json` 的 traps → id `{id}` → summary"),
    }
}

fn trap_truncation_pointer(
    lang: ExportLang,
    total: usize,
    kept: usize,
    entry_cut: bool,
    kind: &str,
    id: &str,
) -> String {
    let location = trap_detail_location(kind, id, lang);
    match (lang, entry_cut) {
        (ExportLang::En, false) => format!(
            " … (truncated: {total} detail entries in total, {kept} shown; full detail in {location})"
        ),
        (ExportLang::En, true) => format!(
            " … (truncated: {total} detail entries in total, {kept} shown and the last one is cut; full detail in {location})"
        ),
        (ExportLang::Zh, false) => format!(
            " …（已截断：共 {total} 条明细，此处保留前 {kept} 条；完整明细见 {location}）"
        ),
        (ExportLang::Zh, true) => format!(
            " …（已截断：共 {total} 条明细，此处保留前 {kept} 条且最后一条不完整；完整明细见 {location}）"
        ),
    }
}

fn one_line(text: &str) -> String {
    text.replace("\r\n", "\\n").replace(['\n', '\r'], "\\n")
}

fn trap_line(trap: &SchemaTrap, lang: ExportLang) -> String {
    let mut head = format!("- **{}** (`{}` / {})", trap.id, trap.kind, trap.severity);
    if !trap.subjects.is_empty() {
        let shown: Vec<&str> = trap
            .subjects
            .iter()
            .take(TRAP_SUBJECT_LIMIT)
            .map(String::as_str)
            .collect();
        let mut list = shown.join(", ");
        if trap.subjects.len() > TRAP_SUBJECT_LIMIT {
            list.push_str(&match lang {
                ExportLang::En => {
                    format!(" … (+{} more)", trap.subjects.len() - TRAP_SUBJECT_LIMIT)
                }
                ExportLang::Zh => {
                    format!(" …（另有 {} 个）", trap.subjects.len() - TRAP_SUBJECT_LIMIT)
                }
            });
        }
        head.push_str(&format!(" [{list}]"));
    }
    head.push_str(": ");

    let summary = one_line(&trap.summary);
    let segments: Vec<&str> = summary.split(TRAP_SEGMENT_SEPARATOR).collect();
    let total = segments.len();
    let pointer_budget = char_len(&trap_truncation_pointer(
        lang, total, total, true, &trap.kind, &trap.id,
    ));
    let budget = MAX_TRAP_LINE_CHARS
        .saturating_sub(char_len(&head))
        .saturating_sub(pointer_budget);

    let mut shown = String::new();
    let mut kept = 0usize;
    for (index, segment) in segments.iter().enumerate() {
        let addition = if index == 0 {
            (*segment).to_string()
        } else {
            format!("{TRAP_SEGMENT_SEPARATOR}{segment}")
        };
        if char_len(&shown) + char_len(&addition) > budget {
            break;
        }
        shown.push_str(&addition);
        kept += 1;
    }
    let mut entry_cut = false;
    if kept == 0 {
        shown = clamp_chars(segments.first().copied().unwrap_or_default(), budget);
        kept = 1;
        entry_cut = true;
    }

    let mut line = format!("{head}{shown}");
    if kept < total || entry_cut {
        line.push_str(&trap_truncation_pointer(
            lang, total, kept, entry_cut, &trap.kind, &trap.id,
        ));
    }
    clamp_chars(&line, MAX_TRAP_LINE_CHARS)
}

fn write_trap_section(
    out: &mut String,
    heading: &str,
    empty_text: &str,
    traps: &[&SchemaTrap],
    lang: ExportLang,
) {
    let _ = writeln!(out, "\n## {heading}\n");
    if traps.is_empty() {
        let _ = writeln!(out, "{empty_text}");
        return;
    }
    for trap in traps {
        let _ = writeln!(out, "{}", trap_line(trap, lang));
        if let Some(note) = trap.resolution_note.as_deref() {
            let prefix = "  - resolution: ";
            let room = MAX_TRAP_LINE_CHARS.saturating_sub(char_len(prefix));
            let _ = writeln!(out, "{prefix}{}", clamp_chars(&one_line(note), room));
        }
    }
}

pub fn render_traps_markdown(doc: &SchemaDocument) -> String {
    let open: Vec<&SchemaTrap> = doc.traps.iter().filter(|trap| !trap.resolved).collect();
    let semantic_verified: Vec<&SchemaTrap> = doc
        .traps
        .iter()
        .filter(|trap| trap_is_verified_semantic(trap))
        .collect();
    let semantic_ignored = doc
        .traps
        .iter()
        .filter(|trap| trap_is_ignored_semantic(trap))
        .count();
    let resolved: Vec<&SchemaTrap> = doc
        .traps
        .iter()
        .filter(|trap| {
            trap.resolved && !trap_is_verified_semantic(trap) && !trap_is_ignored_semantic(trap)
        })
        .collect();
    let analytical_traps = collect_analytical_traps(doc);

    let metric_conflicts: Vec<&SchemaTrap> = open
        .iter()
        .copied()
        .filter(|trap| trap.kind == TRAP_METRIC_CONFLICT)
        .collect();
    let semantic_traps: Vec<&SchemaTrap> = open
        .iter()
        .copied()
        .filter(|trap| {
            matches!(
                trap.kind.as_str(),
                TRAP_SAME_COMMENT_DIFFERENT_DATA
                    | TRAP_SAME_NAME_DIFFERENT_MEANING
                    | dbcanon_types::semantic::ISSUE_KIND_SEMANTIC_MISMATCH
            ) || (!matches!(
                trap.kind.as_str(),
                TRAP_METRIC_CONFLICT
                    | TRAP_CROSS_TABLE_FIELD
                    | TRAP_TEMPORARY_OBJECT
                    | TRAP_UNPARSEABLE_VIEW
                    | TRAP_MISSING_VIEW_DEFINITION
                    | TRAP_SQL_PARSE_FAILURE
                    | TRAP_SOURCE_FAILURE
            ))
        })
        .collect();
    let cross_table: Vec<&SchemaTrap> = open
        .iter()
        .copied()
        .filter(|trap| trap.kind == TRAP_CROSS_TABLE_FIELD)
        .collect();
    let temporary_objects: Vec<&SchemaTrap> = open
        .iter()
        .copied()
        .filter(|trap| trap.kind == TRAP_TEMPORARY_OBJECT)
        .collect();
    let view_and_sql_failures: Vec<&SchemaTrap> = open
        .iter()
        .copied()
        .filter(|trap| {
            matches!(
                trap.kind.as_str(),
                TRAP_UNPARSEABLE_VIEW
                    | TRAP_MISSING_VIEW_DEFINITION
                    | TRAP_SQL_PARSE_FAILURE
                    | TRAP_SOURCE_FAILURE
            )
        })
        .collect();

    let mut out = String::new();
    match doc.lang {
        ExportLang::En => {
            let _ = writeln!(out, "# Semantic & Schema Traps\n");
            let _ = writeln!(
                out,
                "Source: {} (`{}`) | Open traps: {} | Verified: {} | Ignored: {} | Resolved: {}\n",
                source_display(&doc.source.label, doc.lang, false),
                doc.source.dialect,
                open.len(),
                semantic_verified.len(),
                semantic_ignored,
                resolved.len()
            );
            let _ = writeln!(
                out,
                "AI coding tools should check every section below before generating queries, joins, or metric definitions."
            );
            let _ = writeln!(
                out,
                "Every line is capped at {} characters: the leading counts and the first detail entries are kept, and each truncated line names the file that really holds its full detail — `schema.json` → traps → id → summary for every trap, plus `registry.yaml` → issues → id → evidence for traps that come from a governance issue. `schema.json` keeps the untruncated machine-readable summary.",
                MAX_TRAP_LINE_CHARS
            );
            write_trap_section(
                &mut out,
                "Metric Conflicts",
                "None.",
                &metric_conflicts,
                doc.lang,
            );
            write_trap_section(
                &mut out,
                "Semantic Traps (Same Comment / Different Data, Meaning, or Values)",
                "None.",
                &semantic_traps,
                doc.lang,
            );
            write_trap_section(
                &mut out,
                "Cross-Table Same-Name Fields",
                "None.",
                &cross_table,
                doc.lang,
            );
            write_trap_section(
                &mut out,
                "Temporary & Backup Objects to Avoid",
                "None.",
                &temporary_objects,
                doc.lang,
            );
            write_trap_section(
                &mut out,
                "Unparseable / Missing Views & SQL Failures",
                "None.",
                &view_and_sql_failures,
                doc.lang,
            );
            if !semantic_verified.is_empty() {
                write_trap_section(
                    &mut out,
                    "Verified Issues (Reviewed)",
                    "None.",
                    &semantic_verified,
                    doc.lang,
                );
            }
            if !analytical_traps.is_empty() {
                let _ = writeln!(out, "\n## Data Quality & Analytical Traps\n");
                for line in &analytical_traps {
                    let _ = writeln!(out, "{line}");
                }
            }
            if !resolved.is_empty() {
                write_trap_section(&mut out, "Resolved Traps", "None.", &resolved, doc.lang);
            }
        }
        ExportLang::Zh => {
            let _ = writeln!(out, "# 语义与结构陷阱清单\n");
            let _ = writeln!(
                out,
                "来源：{}（`{}`） | 未处置陷阱：{} | 已核实：{} | 已忽略：{} | 已处置：{}\n",
                source_display(&doc.source.label, doc.lang, false),
                doc.source.dialect,
                open.len(),
                semantic_verified.len(),
                semantic_ignored,
                resolved.len()
            );
            let _ = writeln!(
                out,
                "AI 编程工具在生成 SQL、关联查询或指标计算前，应先核对以下风险项。"
            );
            let _ = writeln!(
                out,
                "每行最长 {} 字符：保留开头的计数与前若干条明细，被截断的行会写明共有多少条明细、完整明细在哪个文件——所有陷阱都在 `schema.json` 的 traps → id → summary，来自治理问题的陷阱同时在 `registry.yaml` 的 issues → id → evidence；`schema.json` 保留未截断的机器可读摘要。",
                MAX_TRAP_LINE_CHARS
            );
            write_trap_section(
                &mut out,
                "指标口径冲突",
                "无。",
                &metric_conflicts,
                doc.lang,
            );
            write_trap_section(
                &mut out,
                "语义陷阱（同注释不同数据 / 同名不同含义 / 取值不符）",
                "无。",
                &semantic_traps,
                doc.lang,
            );
            write_trap_section(&mut out, "同名跨表字段", "无。", &cross_table, doc.lang);
            write_trap_section(
                &mut out,
                "需规避的临时与备份对象",
                "无。",
                &temporary_objects,
                doc.lang,
            );
            write_trap_section(
                &mut out,
                "视图不可解析 / 缺失与 SQL 解析失败",
                "无。",
                &view_and_sql_failures,
                doc.lang,
            );
            if !semantic_verified.is_empty() {
                write_trap_section(
                    &mut out,
                    "已核实的问题（人工已核对）",
                    "无。",
                    &semantic_verified,
                    doc.lang,
                );
            }
            if !analytical_traps.is_empty() {
                let _ = writeln!(out, "\n## 数据质量与分析陷阱\n");
                for line in &analytical_traps {
                    let _ = writeln!(out, "{line}");
                }
            }
            if !resolved.is_empty() {
                write_trap_section(&mut out, "已处置陷阱", "无。", &resolved, doc.lang);
            }
        }
    }
    out
}

pub fn upsert_delimited_markdown(existing: Option<&str>, delimited_block: &str) -> String {
    let normalized_block = delimited_block.trim();
    let Some(existing_text) = existing else {
        return format!("{normalized_block}\n");
    };
    if let (Some(start), Some(end)) = (
        existing_text.find(DBCANON_CONTEXT_START),
        existing_text.find(DBCANON_CONTEXT_END),
    ) {
        if start <= end {
            let end_offset = end + DBCANON_CONTEXT_END.len();
            let before = existing_text[..start].trim_end_matches(['\r', '\n']);
            let after = existing_text[end_offset..].trim_start_matches(['\r', '\n']);
            let mut out = String::new();
            if !before.is_empty() {
                out.push_str(before);
                out.push_str("\n\n");
            }
            out.push_str(normalized_block);
            if !after.is_empty() {
                out.push_str("\n\n");
                out.push_str(after.trim_end_matches(['\r', '\n']));
            }
            out.push('\n');
            return out;
        }
    }
    let trimmed = existing_text.trim_end_matches(['\r', '\n']);
    if trimmed.is_empty() {
        format!("{normalized_block}\n")
    } else {
        format!("{trimmed}\n\n{normalized_block}\n")
    }
}

fn context_summary_body(doc: &SchemaDocument, table_link_prefix: &str, mcp_dir: &str) -> String {
    let confirmed_concepts = doc
        .concepts
        .iter()
        .filter(|concept| concept.status == AssetStatus::Confirmed)
        .count();
    let confirmed_metrics = doc
        .metrics
        .iter()
        .filter(|metric| metric.status == AssetStatus::Confirmed)
        .count();
    let open_traps = doc.traps.iter().filter(|trap| !trap.resolved).count();

    let mut out = String::new();
    match doc.lang {
        ExportLang::En => {
            let _ = writeln!(out, "## Database Context (dbcanon)");
            let _ = writeln!(
                out,
                "\n- Source: `{}` (`{}`) | Tables/Views: {} | Confirmed concepts: {} | Confirmed metrics: {} | Open traps: {}",
                doc.source.label,
                doc.source.dialect,
                doc.tables.len(),
                confirmed_concepts,
                confirmed_metrics,
                open_traps
            );
            let _ = writeln!(out, "- Progressive read order: `llms.txt` -> `manifest.json` (domain slices, token budget & AI-Readiness) -> `domains/<domain>.ddl.sql` or `schema.ddl.sql` (compact DDL with enum/range hints) -> `joins.json` (verified join graph) -> `recipes.md` (metric SQL playbook) -> `traps.md` -> `schema.json`.");
            let _ = writeln!(out, "- Read `llms.txt` first for the database overview and table index (`{table_link_prefix}/*.md`).");
            let _ = writeln!(out, "- Check `traps.md` before writing SQL to avoid metric conflicts, cross-table ambiguity, and temporary tables.");
            let _ = writeln!(out, "- Use `schema.ddl.sql` + `joins.json` for low-token SQL generation and `schema.json` (`schema_version = {}`) / `registry.yaml` as canonical metadata.", doc.schema_version);
            let _ = writeln!(out, "- Read-only MCP server (zero DB credentials): `dbcanon mcp {mcp_dir}` (tools: `list_tables`, `describe_table`, `search_semantics`, `get_traps`, `get_metrics`).");
        }
        ExportLang::Zh => {
            let _ = writeln!(out, "## 数据库语义上下文（dbcanon）");
            let _ = writeln!(
                out,
                "\n- 来源：`{}`（`{}`） | 表/视图数：{} | 已确认概念：{} | 已确认指标：{} | 未处置陷阱：{}",
                doc.source.label,
                doc.source.dialect,
                doc.tables.len(),
                confirmed_concepts,
                confirmed_metrics,
                open_traps
            );
            let _ = writeln!(
                out,
                "- 建议按渐进式顺序读取：`llms.txt` -> `manifest.json`（业务域分片、Token 预算与 AI 就绪度）-> `domains/<domain>.ddl.sql` 或 `schema.ddl.sql`（含枚举/值域注释的紧凑 DDL）-> `joins.json`（可信关联图）-> `recipes.md`（指标口径与黄金 SQL 范例）-> `traps.md` -> `schema.json`。"
            );
            let _ = writeln!(
                out,
                "- 请先阅读 `llms.txt` 获取库级概览与表索引（`{table_link_prefix}/*.md`）。"
            );
            let _ = writeln!(
                out,
                "- 编写 SQL 前务必核对 `traps.md`，规避指标冲突、同名歧义与临时表。"
            );
            let _ = writeln!(out, "- `schema.json`（`schema_version = {}`）与 `registry.yaml` 为机器可读标准元数据源。", doc.schema_version);
            let _ = writeln!(out, "- 零凭据只读 MCP 服务：`dbcanon mcp {mcp_dir}`（工具：`list_tables`、`describe_table`、`search_semantics`、`get_traps`、`get_metrics`）。");
        }
    }
    out
}

pub fn render_delimited_agent_section(
    doc: &SchemaDocument,
    title: &str,
    table_link_prefix: &str,
    mcp_dir: &str,
) -> String {
    let body = context_summary_body(doc, table_link_prefix, mcp_dir);
    format!("{DBCANON_CONTEXT_START}\n# {title}\n\n{body}{DBCANON_CONTEXT_END}\n")
}

pub fn render_cursor_rule(doc: &SchemaDocument, table_link_prefix: &str, mcp_dir: &str) -> String {
    let body = context_summary_body(doc, table_link_prefix, mcp_dir);
    format!(
        "---\ndescription: Database schema, confirmed semantics, and traps from dbcanon (read-only context)\nglobs:\nalwaysApply: true\n---\n\n{body}"
    )
}

pub fn render_mcp_example_json(mcp_dir: &str) -> Result<String, DbCanonError> {
    let dir_arg = if mcp_dir.trim().is_empty() {
        "."
    } else {
        mcp_dir.trim()
    };
    let value = serde_json::json!({
        "mcpServers": {
            "dbcanon": {
                "command": "dbcanon",
                "args": ["mcp", dir_arg]
            }
        }
    });
    let mut rendered = serde_json::to_string_pretty(&value).map_err(|error| {
        DbCanonError::InvalidInput(format!("json serialization failed: {error}"))
    })?;
    rendered.push('\n');
    Ok(rendered)
}

pub fn render_agent_integration_files(
    doc: &SchemaDocument,
    targets: &[AgentTarget],
    table_link_prefix: &str,
    mcp_dir: &str,
) -> Result<Vec<(String, String)>, DbCanonError> {
    if targets.is_empty() {
        return Ok(Vec::new());
    }
    let mut files: Vec<(String, String)> = Vec::new();
    for target in targets {
        match target {
            AgentTarget::Cursor => {
                files.push((
                    CURSOR_RULE_FILE.to_string(),
                    render_cursor_rule(doc, table_link_prefix, mcp_dir),
                ));
            }
            AgentTarget::Claude => {
                files.push((
                    CLAUDE_MD_FILE.to_string(),
                    render_delimited_agent_section(
                        doc,
                        "CLAUDE.md — dbcanon Context",
                        table_link_prefix,
                        mcp_dir,
                    ),
                ));
            }
            AgentTarget::Agents => {
                files.push((
                    AGENTS_MD_FILE.to_string(),
                    render_delimited_agent_section(
                        doc,
                        "AGENTS.md — dbcanon Context",
                        table_link_prefix,
                        mcp_dir,
                    ),
                ));
            }
        }
    }
    files.push((
        MCP_EXAMPLE_FILE.to_string(),
        render_mcp_example_json(mcp_dir)?,
    ));
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{
        Catalog, ColumnMeta, ColumnRef, Concept, Evidence, Metric, Routine, TableMeta,
    };

    fn sample_snapshot() -> ScanSnapshot {
        ScanSnapshot {
            catalog: Catalog {
                foreign_keys: Default::default(),
                tables: vec![
                    TableMeta {
                        name: "orders".to_string(),
                        kind: "table".to_string(),
                        comment: Some("Orders table".to_string()),
                        columns: vec![
                            ColumnMeta {
                                name: "id".to_string(),
                                data_type: "BIGINT".to_string(),
                                nullable: false,
                                comment: Some("Primary key".to_string()),
                                primary_key: true,
                                unique: false,
                                comment_source: Some("source_db".to_string()),
                            },
                            ColumnMeta {
                                name: "amount".to_string(),
                                data_type: "DECIMAL".to_string(),
                                nullable: false,
                                comment: Some("Paid amount".to_string()),
                                primary_key: false,
                                unique: false,
                                comment_source: Some("human".to_string()),
                            },
                        ],
                    },
                    TableMeta {
                        name: "tmp_orders_bak".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![ColumnMeta {
                            name: "amount".to_string(),
                            data_type: "TEXT".to_string(),
                            nullable: true,
                            comment: None,
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        }],
                    },
                    TableMeta {
                        name: "v_daily_sales".to_string(),
                        kind: "view".to_string(),
                        comment: None,
                        columns: vec![ColumnMeta {
                            name: "amount".to_string(),
                            data_type: "DECIMAL".to_string(),
                            nullable: true,
                            comment: None,
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        }],
                    },
                ],
            },
            routines: vec![Routine {
                name: "v_daily_sales".to_string(),
                kind: "view".to_string(),
                sql: None,
                unavailable_reason: Some("permission denied".to_string()),
            }],
            profiles: Vec::new(),
        }
    }

    fn sample_registry() -> RegistryDocument {
        let mut reg = RegistryDocument::new();
        reg.concepts.push(Concept {
            id: "c_paid_amount".to_string(),
            name: "Paid Amount".to_string(),
            kind: "measure".to_string(),
            entity: Some("Order".to_string()),
            definition: Some("Net settled order payment".to_string()),
            aliases: vec!["gmv".to_string()],
            status: AssetStatus::Confirmed,
            confidence: Some(0.95),
        });
        reg.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "orders".to_string(),
                column: "amount".to_string(),
            },
            concept_id: Some("c_paid_amount".to_string()),
            status: AssetStatus::Confirmed,
            confidence: Some(0.95),
            evidence: Vec::new(),
            draft: None,
            updated_at: None,
            updated_by: None,
        });
        reg.metrics.push(Metric {
            id: "m_gmv".to_string(),
            name: "GMV".to_string(),
            definition: Some("Total paid order amount".to_string()),
            expression: "SUM(orders.amount)".to_string(),
            sources: vec!["orders_report".to_string()],
            status: AssetStatus::Confirmed,
            confidence: Some(1.0),
        });
        reg.issues.push(Issue {
            id: "issue_metric_conflict_1".to_string(),
            kind: TRAP_METRIC_CONFLICT.to_string(),
            severity: "high".to_string(),
            evidence: vec![Evidence {
                kind: "expression".to_string(),
                summary: "SUM(amount) vs SUM(subtotal)".to_string(),
                source: Some("monthly_report".to_string()),
                score: None,
                data_verified: false,
            }],
            status: AssetStatus::Conflict,
            source: Some("monthly_report".to_string()),
        });
        reg.issues.push(Issue {
            id: "issue_semantic_1".to_string(),
            kind: TRAP_SAME_COMMENT_DIFFERENT_DATA.to_string(),
            severity: "medium".to_string(),
            evidence: vec![Evidence {
                kind: "profile".to_string(),
                summary: "same comment with incompatible data distribution".to_string(),
                source: Some("orders.amount".to_string()),
                score: None,
                data_verified: true,
            }],
            status: AssetStatus::Conflict,
            source: None,
        });
        reg
    }

    #[test]
    fn schema_document_validates_and_includes_tables_concepts_metrics_and_traps() {
        let snapshot = sample_snapshot();
        let registry = sample_registry();
        let doc = build_schema_document(&ContextExportInput {
            tool_version: "0.1.0",
            generated_at: "2026-12-10T00:00:00Z",
            lang: ExportLang::En,
            source: AssetSource {
                kind: "snapshot_file".to_string(),
                label: "demo".to_string(),
                dialect: "postgres".to_string(),
            },
            snapshot: &snapshot,
            registry: &registry,
            semantics: &SemanticMap::new(),
            unparseable_views: &[],
        })
        .unwrap();

        assert_eq!(doc.schema_version, SCHEMA_JSON_VERSION);
        assert_eq!(doc.schema_version, "v0.01");
        doc.validate().unwrap();

        let orders = doc.tables.iter().find(|t| t.name == "orders").unwrap();
        assert!(!orders.temporary);
        assert_eq!(orders.primary_key, vec!["id".to_string()]);
        let amount = orders.columns.iter().find(|c| c.name == "amount").unwrap();
        assert_eq!(amount.semantic_status, "confirmed");
        assert_eq!(amount.concept_name.as_deref(), Some("Paid Amount"));

        let tmp = doc
            .tables
            .iter()
            .find(|t| t.name == "tmp_orders_bak")
            .unwrap();
        assert!(tmp.temporary);

        assert!(doc.traps.iter().any(|t| t.kind == TRAP_METRIC_CONFLICT));
        assert!(doc
            .traps
            .iter()
            .any(|t| t.kind == TRAP_SAME_COMMENT_DIFFERENT_DATA));
        assert!(doc.traps.iter().any(|t| t.kind == TRAP_CROSS_TABLE_FIELD));
        assert!(doc.traps.iter().any(|t| t.kind == TRAP_TEMPORARY_OBJECT));
        assert!(doc
            .traps
            .iter()
            .any(|t| t.kind == TRAP_MISSING_VIEW_DEFINITION));
    }

    #[test]
    fn llms_txt_and_traps_md_render_expected_links_and_warnings() {
        let snapshot = sample_snapshot();
        let registry = sample_registry();
        let doc = build_schema_document(&ContextExportInput {
            tool_version: "0.1.0",
            generated_at: "2026-12-10T00:00:00Z",
            lang: ExportLang::En,
            source: AssetSource {
                kind: "snapshot_file".to_string(),
                label: "demo".to_string(),
                dialect: "postgres".to_string(),
            },
            snapshot: &snapshot,
            registry: &registry,
            semantics: &SemanticMap::new(),
            unparseable_views: &[],
        })
        .unwrap();

        let llms = render_llms_txt(&doc, LlmsTxtOptions::default());
        assert!(llms.contains("[orders](knowledge/tables/orders.md)"));
        assert!(llms.contains("Paid Amount"));
        assert!(llms.contains("GMV"));
        assert!(llms.contains("SUM(orders.amount)"));
        assert!(llms.contains("[traps.md](traps.md)"));

        let split = split_confirmed_schema(&doc);
        let llms_pub = render_llms_txt(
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
        assert!(llms_pub.contains("[orders](tables/orders.md)"));
        assert!(llms_pub.contains("must NOT be used as answers"));
        assert!(llms_pub.contains("[concepts.inferred.json](concepts.inferred.json)"));
        assert!(llms_pub.contains("[comment-index.md](comment-index.md)"));

        let traps = render_traps_markdown(&doc);
        assert!(traps.contains("## Metric Conflicts"));
        assert!(traps.contains("tmp_orders_bak"));
        assert!(traps.contains("v_daily_sales"));
        assert!(traps.contains("same comment with incompatible data distribution"));
    }

    #[test]
    fn agent_integration_files_and_idempotent_upsert_contain_zero_credentials() {
        let snapshot = sample_snapshot();
        let registry = sample_registry();
        let doc = build_schema_document(&ContextExportInput {
            tool_version: "0.1.0",
            generated_at: "2026-12-10T00:00:00Z",
            lang: ExportLang::En,
            source: AssetSource {
                kind: "snapshot_file".to_string(),
                label: "demo".to_string(),
                dialect: "postgres".to_string(),
            },
            snapshot: &snapshot,
            registry: &registry,
            semantics: &SemanticMap::new(),
            unparseable_views: &[],
        })
        .unwrap();

        let files = render_agent_integration_files(
            &doc,
            &[
                AgentTarget::Claude,
                AgentTarget::Cursor,
                AgentTarget::Agents,
            ],
            "knowledge/tables",
            "./ctx",
        )
        .unwrap();
        assert_eq!(files.len(), 4);
        assert!(files.iter().any(|(p, _)| p == CURSOR_RULE_FILE));
        assert!(files.iter().any(|(p, _)| p == CLAUDE_MD_FILE));
        assert!(files.iter().any(|(p, _)| p == AGENTS_MD_FILE));
        let mcp = files
            .iter()
            .find(|(p, _)| p == MCP_EXAMPLE_FILE)
            .map(|(_, content)| content)
            .unwrap();
        let parsed_mcp: serde_json::Value = serde_json::from_str(mcp).unwrap();
        assert_eq!(parsed_mcp["mcpServers"]["dbcanon"]["command"], "dbcanon");
        assert_eq!(parsed_mcp["mcpServers"]["dbcanon"]["args"][0], "mcp");
        for (_, content) in &files {
            assert!(!content.to_ascii_lowercase().contains("password"));
            assert!(!content.to_ascii_lowercase().contains("secret"));
        }

        let claude_block = files
            .iter()
            .find(|(p, _)| p == CLAUDE_MD_FILE)
            .map(|(_, c)| c.as_str())
            .unwrap();
        let existing = "# Team Rules\n\nDo not drop tables.\n";
        let merged_once = upsert_delimited_markdown(Some(existing), claude_block);
        assert!(merged_once.contains("# Team Rules"));
        assert!(merged_once.contains(DBCANON_CONTEXT_START));
        assert!(merged_once.contains(DBCANON_CONTEXT_END));
        let merged_twice = upsert_delimited_markdown(Some(&merged_once), claude_block);
        assert_eq!(merged_once, merged_twice);
    }
    #[test]
    fn split_confirmed_schema_isolates_unconfirmed_concepts_and_metrics() {
        let snapshot = sample_snapshot();
        let mut registry = sample_registry();
        registry.concepts.push(Concept {
            id: "c_store_code".to_string(),
            name: "Store Code".to_string(),
            kind: "dimension".to_string(),
            entity: None,
            definition: None,
            aliases: vec!["shop id".to_string(), "store no".to_string()],
            status: AssetStatus::Inferred,
            confidence: Some(0.5),
        });
        registry.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "orders".to_string(),
                column: "id".to_string(),
            },
            concept_id: Some("c_store_code".to_string()),
            status: AssetStatus::Inferred,
            confidence: Some(0.5),
            evidence: Vec::new(),
            draft: None,
            updated_at: None,
            updated_by: None,
        });
        registry.metrics.push(Metric {
            id: "m_guess".to_string(),
            name: "Guess".to_string(),
            definition: None,
            expression: "COUNT(orders.id)".to_string(),
            sources: Vec::new(),
            status: AssetStatus::Inferred,
            confidence: Some(0.5),
        });

        let doc = build_schema_document(&ContextExportInput {
            tool_version: "0.1.0",
            generated_at: "2026-12-10T00:00:00Z",
            lang: ExportLang::En,
            source: AssetSource {
                kind: "snapshot_file".to_string(),
                label: "demo".to_string(),
                dialect: "postgres".to_string(),
            },
            snapshot: &snapshot,
            registry: &registry,
            semantics: &SemanticMap::new(),
            unparseable_views: &[],
        })
        .unwrap();

        let split = split_confirmed_schema(&doc);
        assert!(split
            .confirmed
            .concepts
            .iter()
            .all(|concept| concept.status == AssetStatus::Confirmed));
        assert!(split
            .confirmed
            .concepts
            .iter()
            .any(|concept| concept.id == "c_paid_amount"));
        assert!(split
            .confirmed
            .metrics
            .iter()
            .all(|metric| metric.status == AssetStatus::Confirmed));
        let orders = split
            .confirmed
            .tables
            .iter()
            .find(|table| table.name == "orders")
            .unwrap();
        let id = orders.columns.iter().find(|c| c.name == "id").unwrap();
        assert_eq!(id.semantic_status, "inferred");
        assert!(id.concept_id.is_none());
        assert!(id.concept_name.is_none());
        let amount = orders.columns.iter().find(|c| c.name == "amount").unwrap();
        assert_eq!(amount.concept_id.as_deref(), Some("c_paid_amount"));

        assert_eq!(split.inferred.concepts.len(), 1);
        let inferred = &split.inferred.concepts[0];
        assert_eq!(inferred.concept.id, "c_store_code");
        assert_eq!(inferred.mapped_columns, vec!["orders.id".to_string()]);
        assert_eq!(split.inferred.metrics.len(), 1);
        assert!(split.inferred.warning.contains("UNCONFIRMED"));
        split.confirmed.validate().unwrap();
    }
    #[test]
    fn trap_subjects_never_contain_the_producer_label_of_the_issue() {
        let snapshot = sample_snapshot();
        let mut registry = sample_registry();
        registry.issues.push(Issue {
            id: "issue_same_name_different_meaning_1".to_string(),
            kind: TRAP_SAME_NAME_DIFFERENT_MEANING.to_string(),
            severity: "medium".to_string(),
            evidence: vec![
                Evidence {
                    kind: "summary".to_string(),
                    summary: "字段名 id：2 个字段、2 个表、2 种含义、1 个字段对".to_string(),
                    source: None,
                    score: None,
                    data_verified: false,
                },
                Evidence {
                    kind: "field_pair".to_string(),
                    summary: "orders.id（主键）↔ tmp_orders_bak.id（序号）".to_string(),
                    source: Some("orders.id".to_string()),
                    score: None,
                    data_verified: false,
                },
            ],
            status: AssetStatus::Pending,
            source: Some("concept_analysis".to_string()),
        });

        let doc = build_schema_document(&ContextExportInput {
            tool_version: "0.1.0",
            generated_at: "2026-12-10T00:00:00Z",
            lang: ExportLang::En,
            source: AssetSource {
                kind: "snapshot_file".to_string(),
                label: "demo".to_string(),
                dialect: "postgres".to_string(),
            },
            snapshot: &snapshot,
            registry: &registry,
            semantics: &SemanticMap::new(),
            unparseable_views: &[],
        })
        .unwrap();

        let trap = doc
            .traps
            .iter()
            .find(|trap| trap.kind == TRAP_SAME_NAME_DIFFERENT_MEANING)
            .unwrap();
        assert_eq!(trap.subjects, vec!["orders.id".to_string()]);
    }

    #[test]
    fn schema_columns_carry_the_same_comment_source_as_the_table_documents() {
        let mut snapshot = sample_snapshot();
        for table in &mut snapshot.catalog.tables {
            for column in &mut table.columns {
                if column.comment.is_some() {
                    column.comment_source = None;
                }
            }
        }

        let registry = sample_registry();
        let doc = build_schema_document(&ContextExportInput {
            tool_version: "0.1.0",
            generated_at: "2026-12-10T00:00:00Z",
            lang: ExportLang::En,
            source: AssetSource {
                kind: "snapshot_file".to_string(),
                label: "demo".to_string(),
                dialect: "postgres".to_string(),
            },
            snapshot: &snapshot,
            registry: &registry,
            semantics: &SemanticMap::new(),
            unparseable_views: &[],
        })
        .unwrap();
        for table in &doc.tables {
            for column in &table.columns {
                match column.comment.as_deref() {
                    Some(_) => assert_eq!(
                        column.comment_source.as_deref(),
                        Some(COMMENT_SOURCE_DB),
                        "{}.{}",
                        table.name,
                        column.name
                    ),
                    None => assert!(column.comment_source.is_none()),
                }
            }
        }
    }
    #[test]
    fn traps_markdown_keeps_every_line_within_the_readable_limit() {
        let mut registry = sample_registry();
        let mut evidence = vec![Evidence {
            kind: "summary".to_string(),
            summary: "字段名 id：900 个字段、900 个表、2 种含义、400000 个字段对".to_string(),
            source: None,
            score: None,
            data_verified: false,
        }];
        for index in 0..900 {
            evidence.push(Evidence {
                kind: "field_pair".to_string(),
                summary: format!(
                    "orders_{index}.id（主键编号 {index}）↔ refunds_{index}.id（业务主键编号 {index}）"
                ),
                source: Some(format!("orders_{index}.id")),
                score: None,
                data_verified: false,
            });
        }
        registry.issues.push(Issue {
            id: "issue_same_name_different_meaning_1".to_string(),
            kind: TRAP_SAME_NAME_DIFFERENT_MEANING.to_string(),
            severity: "medium".to_string(),
            evidence,
            status: AssetStatus::Pending,
            source: Some("concept_analysis".to_string()),
        });

        let mut snapshot = sample_snapshot();
        for index in 0..400 {
            snapshot.catalog.tables.push(TableMeta {
                name: format!("orders_{index}"),
                kind: "table".to_string(),
                comment: None,
                columns: vec![ColumnMeta {
                    name: "id".to_string(),
                    data_type: "BIGINT".to_string(),
                    nullable: false,
                    comment: Some("主键".to_string()),
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                }],
            });
        }

        let doc = build_schema_document(&ContextExportInput {
            tool_version: "0.1.0",
            generated_at: "2026-12-10T00:00:00Z",
            lang: ExportLang::Zh,
            source: AssetSource {
                kind: "snapshot_file".to_string(),
                label: "demo".to_string(),
                dialect: "postgres".to_string(),
            },
            snapshot: &snapshot,
            registry: &registry,
            semantics: &SemanticMap::new(),
            unparseable_views: &[],
        })
        .unwrap();

        for lang in [ExportLang::En, ExportLang::Zh] {
            let mut doc = doc.clone();
            doc.lang = lang;
            let traps = render_traps_markdown(&doc);
            for line in traps.lines() {
                assert!(
                    line.chars().count() <= MAX_TRAP_LINE_CHARS,
                    "traps.md line of {} chars exceeds the limit: {}",
                    line.chars().count(),
                    line.chars().take(80).collect::<String>()
                );
            }
            let semantic = traps
                .lines()
                .find(|line| line.contains("issue_same_name_different_meaning_1"))
                .expect("semantic trap line");
            assert!(semantic.contains("900 个字段"), "{semantic}");
            assert!(semantic.contains("registry.yaml"), "{semantic}");
            match lang {
                ExportLang::En => {
                    assert!(
                        semantic.contains("truncated: 901 detail entries"),
                        "{semantic}"
                    );
                }
                ExportLang::Zh => {
                    assert!(semantic.contains("已截断：共 901 条明细"), "{semantic}");
                }
            }
        }
    }
    #[test]
    fn truncated_traps_point_at_the_file_that_really_holds_the_detail() {
        let mut registry = sample_registry();
        registry.issues.push(Issue {
            id: "issue_same_name_different_meaning_9".to_string(),
            kind: TRAP_SAME_NAME_DIFFERENT_MEANING.to_string(),
            severity: "medium".to_string(),
            evidence: vec![
                Evidence {
                    kind: "summary".to_string(),
                    summary: "字段名 amount：2 个字段、2 个表、2 种含义、1 个字段对".to_string(),
                    source: None,
                    score: None,
                    data_verified: false,
                },
                Evidence {
                    kind: "field_pair".to_string(),
                    summary: format!(
                        "orders.amount（{}）↔ v_daily_sales.amount（{}）",
                        "含换行的注释
第二行"
                            .repeat(200),
                        "另一条含换行的注释
第二行"
                            .repeat(200)
                    ),
                    source: Some("orders.amount".to_string()),
                    score: None,
                    data_verified: false,
                },
            ],
            status: AssetStatus::Pending,
            source: Some("concept_analysis".to_string()),
        });

        let mut snapshot = sample_snapshot();
        for index in 0..300 {
            snapshot.catalog.tables.push(TableMeta {
                name: format!("t_{index}"),
                kind: "table".to_string(),
                comment: None,
                columns: vec![ColumnMeta {
                    name: "amount".to_string(),
                    data_type: "DECIMAL".to_string(),
                    nullable: true,
                    comment: Some("金额".to_string()),
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                }],
            });
        }

        let doc = build_schema_document(&ContextExportInput {
            tool_version: "0.1.0",
            generated_at: "2026-12-10T00:00:00Z",
            lang: ExportLang::Zh,
            source: AssetSource {
                kind: "snapshot_file".to_string(),
                label: "demo".to_string(),
                dialect: "postgres".to_string(),
            },
            snapshot: &snapshot,
            registry: &registry,
            semantics: &SemanticMap::new(),
            unparseable_views: &[],
        })
        .unwrap();

        let traps = render_traps_markdown(&doc);
        for line in traps.lines() {
            assert!(line.chars().count() <= MAX_TRAP_LINE_CHARS);
        }
        let entries: Vec<&str> = traps
            .lines()
            .filter(|line| line.starts_with("- **"))
            .collect();
        assert_eq!(
            entries.len(),
            doc.traps.iter().filter(|trap| !trap.resolved).count(),
            "every open trap must stay on exactly one line"
        );

        let issue_line = entries
            .iter()
            .find(|line| line.contains("issue_same_name_different_meaning_9"))
            .unwrap();
        assert!(issue_line.contains("registry.yaml"), "{issue_line}");
        assert!(!issue_line.contains("schema.json"), "{issue_line}");

        let cross_line = entries
            .iter()
            .find(|line| line.contains("trap_cross_table_amount"))
            .unwrap();
        assert!(cross_line.contains("schema.json"), "{cross_line}");
        assert!(!cross_line.contains("registry.yaml"), "{cross_line}");
    }

    fn semantic_issue(id: &str, summary: &str, action: Option<&str>) -> Issue {
        let mut evidence = vec![
            Evidence {
                kind: dbcanon_types::semantic::EVIDENCE_KIND_SEMANTIC_MISMATCH.to_string(),
                summary: summary.to_string(),
                source: Some("orders.status".to_string()),
                score: None,
                data_verified: false,
            },
            Evidence {
                kind: dbcanon_types::semantic::EVIDENCE_KIND_SEMANTIC_SIGNATURE.to_string(),
                summary: "sig-a".to_string(),
                source: None,
                score: None,
                data_verified: false,
            },
        ];
        if let Some(action) = action {
            evidence.push(Evidence {
                kind: dbcanon_types::semantic::EVIDENCE_KIND_ISSUE_RESOLUTION.to_string(),
                summary: dbcanon_types::semantic::resolution_summary(action, Some("人工备注"))
                    .unwrap(),
                source: Some("manual".to_string()),
                score: None,
                data_verified: false,
            });
        }
        Issue {
            id: id.to_string(),
            kind: dbcanon_types::semantic::ISSUE_KIND_SEMANTIC_MISMATCH.to_string(),
            severity: "medium".to_string(),
            evidence,
            status: if action.is_some() {
                AssetStatus::Confirmed
            } else {
                AssetStatus::Pending
            },
            source: Some("semantic_check".to_string()),
        }
    }

    #[test]
    fn traps_md_lists_open_and_verified_semantic_findings_but_not_ignored_ones() {
        let snapshot = sample_snapshot();
        let mut registry = sample_registry();
        registry.issues.push(semantic_issue(
            "issue_semantic_mismatch_orders_status",
            "OPEN_SEMANTIC_MARKER 未声明值 9",
            None,
        ));
        registry.issues.push(semantic_issue(
            "issue_semantic_mismatch_orders_pay",
            "VERIFIED_SEMANTIC_MARKER 已确认",
            Some("confirmed"),
        ));
        registry.issues.push(semantic_issue(
            "issue_semantic_mismatch_orders_note",
            "IGNORED_SEMANTIC_MARKER 非问题",
            Some("ignored"),
        ));
        let doc = build_schema_document(&ContextExportInput {
            tool_version: "0.1.0",
            generated_at: "2026-12-10T00:00:00Z",
            lang: ExportLang::En,
            source: AssetSource {
                kind: "snapshot_file".to_string(),
                label: "demo".to_string(),
                dialect: "postgres".to_string(),
            },
            snapshot: &snapshot,
            registry: &registry,
            semantics: &SemanticMap::new(),
            unparseable_views: &[],
        })
        .unwrap();
        let traps = render_traps_markdown(&doc);
        assert!(traps.contains("OPEN_SEMANTIC_MARKER"));
        assert!(traps.contains("VERIFIED_SEMANTIC_MARKER"));
        assert!(traps.contains("Verified Issues (Reviewed)"));
        assert!(!traps.contains("IGNORED_SEMANTIC_MARKER"));
        let llms = render_llms_txt(&doc, LlmsTxtOptions::default());
        assert!(llms.contains("1 verified issue(s)"));
    }
}
