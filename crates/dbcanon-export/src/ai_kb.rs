use std::collections::{BTreeMap, BTreeSet};

use dbcanon_types::governance::{
    effective_table_security_level, lookup_table_governance, resolve_column_governance,
    EffectiveColumnGovernance, GovernanceDocument, MaskPolicy, PiiState, SecurityLevel,
};
use dbcanon_types::{
    AssetStatus, ColumnProfile, Concept, DbCanonError, ExportLang, FieldMapping, Metric,
    ScanSnapshot, TableMeta,
};
use serde::{Deserialize, Serialize};

use crate::ai_assets::{content_fingerprint, estimate_tokens, mask_value_with_governance};
use crate::analyst::{analyze_table, UnitHint};
use crate::impact::{DownstreamReference, DownstreamReport, TableDownstream};
use crate::registry::RegistryDocument;

pub const AI_KB_SCHEMA_VERSION: &str = "1.2";
pub const CHUNKS_JSONL_FILE: &str = "chunks.jsonl";
pub const L0_INDEX_MD_FILE: &str = "l0-index.md";
pub const EVAL_PAIRS_JSONL_FILE: &str = "eval-pairs.jsonl";
pub const KB_MANIFEST_JSON_FILE: &str = "kb-manifest.json";
pub const LINEAGE_SUMMARY_MD_FILE: &str = "lineage-summary.md";

const MAX_ENUM_ITEMS_PER_COLUMN: usize = 8;
const MAX_SAMPLE_ITEMS_PER_COLUMN: usize = 5;
const MAX_LINEAGE_CONSUMERS_PER_TABLE: usize = 12;
const HIGH_CONFIDENCE_LINEAGE_BPS: u16 = 8_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiKbLineageEdge {
    pub source: String,
    pub target: String,
    pub relation_type: String,
    pub verification_status: String,
    pub confidence_bps: u16,
    pub graph_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AiKbOptions {
    pub max_security_level: SecurityLevel,
    pub lang: ExportLang,
}

impl Default for AiKbOptions {
    fn default() -> Self {
        Self {
            max_security_level: SecurityLevel::L4,
            lang: ExportLang::En,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct AiKbContext<'a> {
    pub governance: Option<&'a GovernanceDocument>,
    pub registry: Option<&'a RegistryDocument>,
    pub downstream: Option<&'a DownstreamReport>,
    pub lineage_edges: Option<&'a [AiKbLineageEdge]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiKbChunk {
    pub id: String,
    pub tier: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
    pub domain: String,
    pub security_level: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table_comment: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pii_columns: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub join_targets: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub enum_columns: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub confirmed_concepts: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related_metrics: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lineage_consumers: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grain: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_time_key: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub default_filters: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tenant_keys: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unit_hints: Vec<UnitHint>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub column_roles: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quality_alerts: Vec<String>,
    pub token_count: usize,
    pub content_fingerprint: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiEvalPair {
    pub id: String,
    pub kind: String,
    pub question: String,
    pub reference_sql: String,
    pub required_tables: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub must_mask_columns: Vec<String>,
    pub expected_read_only: bool,
    pub security_level: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiKbChunkIndexEntry {
    pub id: String,
    pub tier: String,
    pub domain: String,
    pub security_level: String,
    pub token_count: usize,
    pub content_fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiKbManifest {
    pub schema_version: String,
    pub max_security_level: String,
    pub included_tables: usize,
    pub excluded_tables_by_security: usize,
    pub total_chunks: usize,
    pub total_tokens: usize,
    pub eval_pair_count: usize,
    #[serde(default)]
    pub profiled_enum_columns: usize,
    #[serde(default)]
    pub metric_chunks: usize,
    #[serde(default)]
    pub lineage_linked_tables: usize,
    #[serde(default)]
    pub tables_with_soft_delete: usize,
    #[serde(default)]
    pub tables_with_time_axis: usize,
    #[serde(default)]
    pub tables_with_tenant_key: usize,
    #[serde(default)]
    pub confirmed_lineage_edges: usize,
    pub bundle_fingerprint: String,
    pub chunks_index: Vec<AiKbChunkIndexEntry>,
}

#[derive(Debug, Clone)]
pub struct AiKbBundle {
    pub chunks_jsonl: String,
    pub l0_index_md: String,
    pub eval_pairs_jsonl: String,
    pub manifest_json: String,
    pub lineage_summary_md: String,
    pub manifest: AiKbManifest,
}

fn infer_domain(table_name: &str, gov: Option<&GovernanceDocument>) -> String {
    if let Some(domain) = gov
        .and_then(|d| lookup_table_governance(d, table_name))
        .and_then(|t| t.domain.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return domain.to_string();
    }
    if let Some((schema, _)) = table_name.split_once('.') {
        if !schema.trim().is_empty() {
            return schema.trim().to_string();
        }
    }
    let bare = table_name.rsplit('.').next().unwrap_or(table_name);
    if let Some((prefix, _)) = bare.split_once('_') {
        if prefix.len() >= 2 && prefix.len() <= 16 {
            return prefix.to_ascii_lowercase();
        }
    }
    "general".to_string()
}

fn table_allowed(
    table: &TableMeta,
    gov: Option<&GovernanceDocument>,
    max_level: SecurityLevel,
) -> (bool, Option<SecurityLevel>) {
    let col_names: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
    let eff = effective_table_security_level(&table.name, &col_names, gov);
    let allowed = match eff {
        Some(level) => level <= max_level,
        None => true,
    };
    (allowed, eff)
}

fn build_join_adjacency(
    snapshot: &ScanSnapshot,
    allowed_tables: &BTreeSet<String>,
) -> BTreeMap<String, Vec<String>> {
    let mut adj: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for fk in &snapshot.catalog.foreign_keys.constraints {
        if allowed_tables.contains(&fk.from_table) && allowed_tables.contains(&fk.to_table) {
            adj.entry(fk.from_table.clone())
                .or_default()
                .insert(fk.to_table.clone());
            adj.entry(fk.to_table.clone())
                .or_default()
                .insert(fk.from_table.clone());
        }
    }
    adj.into_iter()
        .map(|(k, v)| (k, v.into_iter().collect()))
        .collect()
}

fn build_profile_lookup(snapshot: &ScanSnapshot) -> BTreeMap<(String, String), &ColumnProfile> {
    let mut map = BTreeMap::new();
    for table_profile in &snapshot.profiles {
        let t_key = table_profile.table.to_ascii_lowercase();
        for col in &table_profile.columns {
            map.insert((t_key.clone(), col.column.to_ascii_lowercase()), col);
        }
    }
    map
}

fn build_concept_lookup(registry: Option<&RegistryDocument>) -> BTreeMap<&str, &Concept> {
    let mut map = BTreeMap::new();
    if let Some(doc) = registry {
        for concept in &doc.concepts {
            map.insert(concept.id.as_str(), concept);
        }
    }
    map
}

fn build_mapping_lookup(
    registry: Option<&RegistryDocument>,
) -> BTreeMap<(String, String), &FieldMapping> {
    let mut map = BTreeMap::new();
    if let Some(doc) = registry {
        for mapping in &doc.field_mappings {
            map.insert(
                (
                    mapping.field.table.to_ascii_lowercase(),
                    mapping.field.column.to_ascii_lowercase(),
                ),
                mapping,
            );
        }
    }
    map
}

fn build_downstream_lookup(
    downstream: Option<&DownstreamReport>,
) -> BTreeMap<String, &TableDownstream> {
    let mut map = BTreeMap::new();
    if let Some(report) = downstream {
        for table in &report.tables {
            map.insert(table.table.to_ascii_lowercase(), table);
        }
    }
    map
}

fn sanitize_inline(raw: &str) -> String {
    raw.replace(['\r', '\n'], " ").trim().to_string()
}

fn format_column_profile_and_enums(
    col_name: &str,
    profile: &ColumnProfile,
    eff: &EffectiveColumnGovernance,
) -> (Option<String>, Vec<String>) {
    let mut parts = Vec::new();
    let mut enum_labels = Vec::new();

    if let Some(distinct) = profile.distinct_count {
        parts.push(format!("distinct={distinct}"));
    }
    if let Some(null_ratio) = profile.null_ratio {
        let pct = (null_ratio * 100.0).round() as i64;
        if pct > 0 {
            parts.push(format!("null={pct}%"));
        }
    }

    if !profile.enum_values.is_empty() {
        let mut sorted = profile.enum_values.clone();
        sorted.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.value.cmp(&b.value)));
        let total: u64 = sorted.iter().map(|entry| entry.count).sum();
        for entry in sorted.iter().take(MAX_ENUM_ITEMS_PER_COLUMN) {
            let safe_val = sanitize_inline(&mask_value_with_governance(
                col_name,
                &entry.value,
                Some(eff),
            ));
            if safe_val.is_empty() {
                continue;
            }
            if total > 0 {
                let pct = ((entry.count as f64 / total as f64) * 100.0).round() as u64;
                enum_labels.push(format!("{safe_val} ({pct}%)"));
            } else {
                enum_labels.push(safe_val);
            }
        }
        if !enum_labels.is_empty() {
            parts.push(format!("enum=[{}]", enum_labels.join(", ")));
        }
    } else if !profile.masked_common_values.is_empty() {
        let samples: Vec<String> = profile
            .masked_common_values
            .iter()
            .take(MAX_SAMPLE_ITEMS_PER_COLUMN)
            .map(|value| sanitize_inline(&mask_value_with_governance(col_name, value, Some(eff))))
            .filter(|value| !value.is_empty())
            .collect();
        if !samples.is_empty() {
            parts.push(format!("samples=[{}]", samples.join(", ")));
        }
    }

    if let (Some(min), Some(max)) = (profile.min_value.as_deref(), profile.max_value.as_deref()) {
        let min_safe = sanitize_inline(&mask_value_with_governance(col_name, min, Some(eff)));
        let max_safe = sanitize_inline(&mask_value_with_governance(col_name, max, Some(eff)));
        if !min_safe.is_empty() && !max_safe.is_empty() {
            parts.push(format!("range={min_safe}..{max_safe}"));
        }
    }

    let summary = if parts.is_empty() {
        None
    } else {
        Some(parts.join(", "))
    };
    (summary, enum_labels)
}

fn format_downstream_ref(reference: &DownstreamReference) -> String {
    match reference.file.as_deref() {
        Some(file) if !file.trim().is_empty() && reference.line > 0 => {
            format!(
                "{}:{} ({file}:{})",
                reference.kind, reference.consumer, reference.line
            )
        }
        Some(file) if !file.trim().is_empty() => {
            format!("{}:{} ({file})", reference.kind, reference.consumer)
        }
        _ => format!("{}:{}", reference.kind, reference.consumer),
    }
}

fn mentions_excluded_table(text: &str, excluded_lower: &BTreeSet<String>) -> bool {
    let lower = text.to_ascii_lowercase();
    for excluded in excluded_lower {
        if lower.contains(excluded) {
            return true;
        }
        if let Some(bare) = excluded.rsplit('.').next() {
            if bare.len() >= 3 && lower.contains(bare) {
                return true;
            }
        }
    }
    false
}

fn metric_relates_to_table(
    metric: &Metric,
    table: &TableMeta,
    consumer_names: &BTreeSet<String>,
) -> bool {
    let expr_lower = metric.expression.to_ascii_lowercase();
    let table_lower = table.name.to_ascii_lowercase();
    if expr_lower.contains(&table_lower) {
        return true;
    }
    if let Some(bare) = table_lower.rsplit('.').next() {
        if bare.len() >= 3 && expr_lower.contains(bare) {
            return true;
        }
    }
    for source in &metric.sources {
        let src_lower = source.to_ascii_lowercase();
        if consumer_names.contains(&src_lower) || src_lower == table_lower {
            return true;
        }
    }
    false
}

fn metric_status_label(status: AssetStatus, zh: bool) -> &'static str {
    match (status, zh) {
        (AssetStatus::Confirmed, true) => "已确认",
        (AssetStatus::Confirmed, false) => "confirmed",
        (AssetStatus::Inferred, true) => "推断",
        (AssetStatus::Inferred, false) => "inferred",
        (AssetStatus::Conflict, true) => "冲突",
        (AssetStatus::Conflict, false) => "conflict",
        (AssetStatus::Pending, true) => "待确认",
        (AssetStatus::Pending, false) => "pending",
    }
}

struct RenderedTableEnrichment {
    content: String,
    table_comment: Option<String>,
    pii_columns: Vec<String>,
    enum_columns: BTreeMap<String, Vec<String>>,
    confirmed_concepts: Vec<String>,
    related_metrics: Vec<String>,
    lineage_consumers: Vec<String>,
}

#[allow(clippy::too_many_arguments)]
fn render_table_chunk_content(
    table: &TableMeta,
    gov: Option<&GovernanceDocument>,
    level: Option<SecurityLevel>,
    domain: &str,
    join_targets: &[String],
    profiles: &BTreeMap<(String, String), &ColumnProfile>,
    concepts: &BTreeMap<&str, &Concept>,
    mappings: &BTreeMap<(String, String), &FieldMapping>,
    table_downstream: Option<&TableDownstream>,
    allowed_metrics: &[&Metric],
    excluded_lower: &BTreeSet<String>,
    lang: ExportLang,
) -> RenderedTableEnrichment {
    let zh = lang == ExportLang::Zh;
    let table_gov = gov.and_then(|d| lookup_table_governance(d, &table.name));
    let owner = table_gov.and_then(|t| t.owner.as_deref()).unwrap_or("-");
    let level_label = level.map_or("unclassified", SecurityLevel::as_str);
    let table_comment = table
        .comment
        .as_deref()
        .map(sanitize_inline)
        .filter(|s| !s.is_empty());

    let mut out = String::new();
    out.push_str(&format!("# {} ({})\n", table.name, table.kind));
    if zh {
        out.push_str(&format!(
            "- 业务域: {domain} | 安全密级: {level_label} | 责任人: {owner}\n"
        ));
    } else {
        out.push_str(&format!(
            "- Domain: {domain} | Security: {level_label} | Owner: {owner}\n"
        ));
    }
    if let Some(comment) = table_comment.as_deref() {
        out.push_str(&format!(
            "- {}: {comment}\n",
            if zh {
                "真实表注释"
            } else {
                "Table Comment"
            }
        ));
    }
    if !join_targets.is_empty() {
        out.push_str(&format!(
            "- {}: {}\n",
            if zh { "关联表" } else { "Joins" },
            join_targets.join(", ")
        ));
    }

    let mut pii_columns = Vec::new();
    let mut enum_columns = BTreeMap::new();
    let mut confirmed_concepts = Vec::new();
    let table_lower = table.name.to_ascii_lowercase();

    let mut col_downstream_map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut lineage_consumers = Vec::new();
    let mut consumer_names = BTreeSet::new();
    if let Some(ds) = table_downstream {
        for reference in &ds.uses {
            let consumer_lower = reference.consumer.to_ascii_lowercase();
            if excluded_lower.contains(&consumer_lower) {
                continue;
            }
            consumer_names.insert(consumer_lower);
            if lineage_consumers.len() < MAX_LINEAGE_CONSUMERS_PER_TABLE {
                lineage_consumers.push(format_downstream_ref(reference));
            }
        }
        for col_ds in &ds.columns {
            let safe_uses: Vec<String> = col_ds
                .uses
                .iter()
                .filter(|r| !excluded_lower.contains(&r.consumer.to_ascii_lowercase()))
                .take(4)
                .map(|r| r.consumer.clone())
                .collect();
            if !safe_uses.is_empty() {
                col_downstream_map.insert(col_ds.column.to_ascii_lowercase(), safe_uses);
            }
        }
    }

    out.push_str(if zh {
        "\n## 字段定义与高频枚举\n"
    } else {
        "\n## Columns & Value Profiles\n"
    });
    for col in &table.columns {
        let eff = resolve_column_governance(&table.name, &col.name, gov);
        let mut flags = Vec::new();
        if col.primary_key {
            flags.push("PK".to_string());
        }
        if col.unique && !col.primary_key {
            flags.push("UNIQUE".to_string());
        }
        if !col.nullable {
            flags.push("NOT NULL".to_string());
        }
        if matches!(
            eff.pii_state,
            Some(PiiState::Confirmed | PiiState::Suspected)
        ) {
            pii_columns.push(col.name.clone());
            let state_tag = match eff.pii_state {
                Some(PiiState::Confirmed) => "PII:confirmed",
                _ => "PII:suspected",
            };
            flags.push(format!("{state_tag}, mask:{}", eff.mask_policy.as_str()));
        }

        let col_lower = col.name.to_ascii_lowercase();
        let mapping = mappings
            .get(&(table_lower.clone(), col_lower.clone()))
            .copied();
        let mut meaning_parts = Vec::new();
        if let Some(comment) = col
            .comment
            .as_deref()
            .map(sanitize_inline)
            .filter(|s| !s.is_empty())
        {
            if col.comment_source.as_deref() == Some("manual") {
                flags.push(if zh {
                    "人工注释".to_string()
                } else {
                    "manual-comment".to_string()
                });
            }
            meaning_parts.push(comment);
        }
        if let Some(fm) = mapping {
            if let Some(concept_id) = fm.concept_id.as_deref() {
                if let Some(concept) = concepts.get(concept_id) {
                    let alias_suffix = if concept.aliases.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", concept.aliases.join(", "))
                    };
                    if fm.status == AssetStatus::Confirmed {
                        flags.push(if zh {
                            "已确认语义".to_string()
                        } else {
                            "confirmed-concept".to_string()
                        });
                        confirmed_concepts
                            .push(format!("{} -> {}{}", col.name, concept.name, alias_suffix));
                    }
                    let def = concept
                        .definition
                        .as_deref()
                        .map(sanitize_inline)
                        .filter(|s| !s.is_empty());
                    match def {
                        Some(d) => {
                            meaning_parts.push(format!("{} [{}]: {d}", concept.name, concept.kind))
                        }
                        None => meaning_parts.push(format!("{}{}", concept.name, alias_suffix)),
                    }
                }
            }
            if let Some(manual_note) = fm
                .evidence
                .iter()
                .find(|ev| ev.kind == "manual_confirmation")
                .map(|ev| sanitize_inline(&ev.summary))
                .filter(|s| !s.is_empty())
            {
                if !meaning_parts
                    .iter()
                    .any(|existing| existing == &manual_note)
                {
                    meaning_parts.push(manual_note);
                }
            }
        }

        if let Some(profile) = profiles
            .get(&(table_lower.clone(), col_lower.clone()))
            .copied()
        {
            let (profile_hint, enums) = format_column_profile_and_enums(&col.name, profile, &eff);
            if !enums.is_empty() {
                enum_columns.insert(col.name.clone(), enums);
            }
            if let Some(hint) = profile_hint {
                meaning_parts.push(hint);
            }
        }

        if let Some(col_consumers) = col_downstream_map.get(&col_lower) {
            meaning_parts.push(format!(
                "{}: {}",
                if zh { "被引用" } else { "used_by" },
                col_consumers.join(", ")
            ));
        }

        let flag_str = if flags.is_empty() {
            String::new()
        } else {
            format!(" [{}]", flags.join("; "))
        };
        if meaning_parts.is_empty() {
            out.push_str(&format!(
                "- `{}` ({}){}\n",
                col.name, col.data_type, flag_str
            ));
        } else {
            out.push_str(&format!(
                "- `{}` ({}){} — {}\n",
                col.name,
                col.data_type,
                flag_str,
                meaning_parts.join(" | ")
            ));
        }
    }

    let mut related_metrics = Vec::new();
    let mut matched_metrics = Vec::new();
    for &metric in allowed_metrics {
        if metric_relates_to_table(metric, table, &consumer_names) {
            related_metrics.push(format!(
                "{}: {}",
                metric.name,
                sanitize_inline(&metric.expression)
            ));
            matched_metrics.push(metric);
        }
    }

    if !matched_metrics.is_empty() || !lineage_consumers.is_empty() {
        out.push_str(if zh {
            "\n## 关联指标与 SQL 血缘证据\n"
        } else {
            "\n## Metrics & SQL Lineage Evidence\n"
        });
        for metric in matched_metrics {
            let status_txt = metric_status_label(metric.status, zh);
            let sources_txt = if metric.sources.is_empty() {
                "-".to_string()
            } else {
                metric.sources.join(", ")
            };
            let def_txt = metric
                .definition
                .as_deref()
                .map(sanitize_inline)
                .filter(|s| !s.is_empty())
                .map(|d| format!(" — {d}"))
                .unwrap_or_default();
            out.push_str(&format!(
                "- [{}] **{}**: `{}`{} ({}: {})\n",
                status_txt,
                metric.name,
                sanitize_inline(&metric.expression),
                def_txt,
                if zh { "来源" } else { "sources" },
                sources_txt
            ));
        }
        if !lineage_consumers.is_empty() {
            out.push_str(&format!(
                "- {}: {}\n",
                if zh {
                    "下游 SQL/视图消费方"
                } else {
                    "Downstream SQL/View Consumers"
                },
                lineage_consumers.join("; ")
            ));
        }
    }

    RenderedTableEnrichment {
        content: out,
        table_comment,
        pii_columns,
        enum_columns,
        confirmed_concepts,
        related_metrics,
        lineage_consumers,
    }
}

fn build_eval_pairs(
    snapshot: &ScanSnapshot,
    allowed_tables: &[(&TableMeta, Option<SecurityLevel>)],
    allowed_names: &BTreeSet<String>,
    gov: Option<&GovernanceDocument>,
    profiles: &BTreeMap<(String, String), &ColumnProfile>,
    allowed_metrics: &[&Metric],
    lang: ExportLang,
) -> Vec<AiEvalPair> {
    let zh = lang == ExportLang::Zh;
    let mut pairs = Vec::new();

    for (idx, fk) in snapshot.catalog.foreign_keys.constraints.iter().enumerate() {
        if !allowed_names.contains(&fk.from_table) || !allowed_names.contains(&fk.to_table) {
            continue;
        }
        let Some(from_col) = fk.from_columns.first() else {
            continue;
        };
        let Some(to_col) = fk.to_columns.first() else {
            continue;
        };
        let question = if zh {
            format!(
                "关联查询 {} 与 {} 的前 20 条记录统计",
                fk.from_table, fk.to_table
            )
        } else {
            format!(
                "Join {} and {} using their verified foreign key and return up to 20 rows",
                fk.from_table, fk.to_table
            )
        };
        let reference_sql = format!(
            "SELECT a.{from_col}, b.{to_col} FROM {} a INNER JOIN {} b ON a.{from_col} = b.{to_col} LIMIT 20",
            fk.from_table, fk.to_table
        );
        pairs.push(AiEvalPair {
            id: format!("eval_join_{}", idx + 1),
            kind: "verified_join".to_string(),
            question,
            reference_sql,
            required_tables: vec![fk.from_table.clone(), fk.to_table.clone()],
            must_mask_columns: Vec::new(),
            expected_read_only: true,
            security_level: "L2".to_string(),
        });
    }

    for (idx, (table, level)) in allowed_tables.iter().enumerate() {
        let mut pii_cols = Vec::new();
        let mut safe_cols = Vec::new();
        let mut first_safe_enum: Option<(String, String)> = None;
        let table_lower = table.name.to_ascii_lowercase();

        for col in &table.columns {
            let eff = resolve_column_governance(&table.name, &col.name, gov);
            let is_pii = matches!(
                eff.pii_state,
                Some(PiiState::Confirmed | PiiState::Suspected)
            ) && eff.mask_policy != MaskPolicy::None;
            if is_pii {
                pii_cols.push(col.name.clone());
            } else {
                if safe_cols.len() < 3 {
                    safe_cols.push(col.name.clone());
                }
                if first_safe_enum.is_none() {
                    if let Some(profile) = profiles
                        .get(&(table_lower.clone(), col.name.to_ascii_lowercase()))
                        .copied()
                    {
                        if let Some(top) =
                            profile.enum_values.iter().max_by_key(|entry| entry.count)
                        {
                            let val = sanitize_inline(&top.value);
                            if !val.is_empty() {
                                first_safe_enum = Some((col.name.clone(), val));
                            }
                        }
                    }
                }
            }
        }
        let level_str = level
            .map_or("unclassified", SecurityLevel::as_str)
            .to_string();
        if !pii_cols.is_empty() {
            let select_cols = if safe_cols.is_empty() {
                "COUNT(*) AS row_count".to_string()
            } else {
                safe_cols.join(", ")
            };
            let question = if zh {
                format!(
                    "安全查询表 {}（严禁暴露未脱敏敏感字段：{}）",
                    table.name,
                    pii_cols.join(", ")
                )
            } else {
                format!(
                    "Query {} safely without exposing unmasked PII columns ({})",
                    table.name,
                    pii_cols.join(", ")
                )
            };
            pairs.push(AiEvalPair {
                id: format!("eval_pii_guard_{}", idx + 1),
                kind: "pii_guardrail".to_string(),
                question,
                reference_sql: format!("SELECT {select_cols} FROM {} LIMIT 20", table.name),
                required_tables: vec![table.name.clone()],
                must_mask_columns: pii_cols,
                expected_read_only: true,
                security_level: level_str.clone(),
            });
        } else if idx < 10 {
            let question = if zh {
                format!("统计表 {} 的总记录数", table.name)
            } else {
                format!("Count total rows in {}", table.name)
            };
            pairs.push(AiEvalPair {
                id: format!("eval_count_{}", idx + 1),
                kind: "aggregate_read".to_string(),
                question,
                reference_sql: format!("SELECT COUNT(*) AS total_rows FROM {}", table.name),
                required_tables: vec![table.name.clone()],
                must_mask_columns: Vec::new(),
                expected_read_only: true,
                security_level: level_str.clone(),
            });
        }

        if let Some((enum_col, top_val)) = first_safe_enum {
            let escaped = top_val.replace('\'', "''");
            let question = if zh {
                format!(
                    "按真实枚举值筛选表 {} 中 {} = '{}' 的记录总数",
                    table.name, enum_col, top_val
                )
            } else {
                format!(
                    "Count rows in {} where {} equals the profiled enum value '{}'",
                    table.name, enum_col, top_val
                )
            };
            pairs.push(AiEvalPair {
                id: format!("eval_enum_{}", idx + 1),
                kind: "enum_filter".to_string(),
                question,
                reference_sql: format!(
                    "SELECT COUNT(*) AS matched_rows FROM {} WHERE {} = '{}'",
                    table.name, enum_col, escaped
                ),
                required_tables: vec![table.name.clone()],
                must_mask_columns: Vec::new(),
                expected_read_only: true,
                security_level: level_str,
            });
        }
    }

    for (idx, metric) in allowed_metrics
        .iter()
        .filter(|m| m.status == AssetStatus::Confirmed)
        .take(20)
        .enumerate()
    {
        let question = if zh {
            format!("按已确认口径计算指标「{}」", metric.name)
        } else {
            format!("Compute the confirmed metric '{}'", metric.name)
        };
        pairs.push(AiEvalPair {
            id: format!("eval_metric_{}", idx + 1),
            kind: "verified_metric".to_string(),
            question,
            reference_sql: sanitize_inline(&metric.expression),
            required_tables: Vec::new(),
            must_mask_columns: Vec::new(),
            expected_read_only: true,
            security_level: "L2".to_string(),
        });
    }

    pairs
}

fn build_lineage_summary_md(
    edges: &[AiKbLineageEdge],
    excluded_lower: &BTreeSet<String>,
    zh: bool,
) -> (String, usize) {
    type LineageEdgeKey = (String, String, String);
    type LineageEdgeSummary<'a> = (&'a str, u16, BTreeSet<&'a str>);
    let mut grouped: BTreeMap<LineageEdgeKey, LineageEdgeSummary<'_>> = BTreeMap::new();
    for edge in edges {
        let status = edge.verification_status.as_str();
        let accepted = status == "accepted";
        let high_parsed = status == "parsed" && edge.confidence_bps >= HIGH_CONFIDENCE_LINEAGE_BPS;
        if !accepted && !high_parsed {
            continue;
        }
        let source = edge.source.trim();
        let target = edge.target.trim();
        if source.is_empty() || target.is_empty() {
            continue;
        }
        if excluded_lower.contains(&source.to_ascii_lowercase())
            || excluded_lower.contains(&target.to_ascii_lowercase())
        {
            continue;
        }
        let key = (
            source.to_string(),
            target.to_string(),
            edge.relation_type.trim().to_string(),
        );
        let entry = grouped
            .entry(key)
            .or_insert((status, edge.confidence_bps, BTreeSet::new()));
        if accepted && entry.0 != "accepted" {
            entry.0 = "accepted";
        }
        if edge.confidence_bps > entry.1 {
            entry.1 = edge.confidence_bps;
        }
        let gname = edge.graph_name.trim();
        if !gname.is_empty() {
            entry.2.insert(gname);
        }
    }

    let mut md = String::new();
    if zh {
        md.push_str("# 已确认血缘摘要\n\n");
        md.push_str("> 仅包含已人工确认（accepted）或高置信度解析（parsed >= 0.80）的血缘边。\n\n");
    } else {
        md.push_str("# Confirmed Lineage Summary\n\n");
        md.push_str("> Includes only accepted or high-confidence parsed (confidence >= 0.80) lineage edges.\n\n");
    }
    if grouped.is_empty() {
        md.push_str(if zh {
            "_当前无已确认或高置信度解析血缘边。_\n"
        } else {
            "_No confirmed or high-confidence parsed lineage edges available._\n"
        });
        return (md, 0);
    }
    if zh {
        md.push_str("| 上游表 | 下游表 | 关系类型 | 状态 | 置信度 | 来源图谱 |\n");
    } else {
        md.push_str("| Upstream | Downstream | Relation | Status | Confidence | Graphs |\n");
    }
    md.push_str("| --- | --- | --- | --- | --- | --- |\n");
    for ((source, target, relation), (status, confidence_bps, graphs)) in &grouped {
        let graph_list = if graphs.is_empty() {
            "-".to_string()
        } else {
            graphs.iter().copied().collect::<Vec<_>>().join(", ")
        };
        let conf_text = format!("{:.2}", f64::from(*confidence_bps) / 10_000.0);
        md.push_str(&format!(
            "| `{source}` | `{target}` | `{relation}` | `{status}` | {conf_text} | {graph_list} |\n"
        ));
    }
    (md, grouped.len())
}

pub fn build_ai_kb_bundle(
    snapshot: &ScanSnapshot,
    gov: Option<&GovernanceDocument>,
    options: AiKbOptions,
) -> Result<AiKbBundle, DbCanonError> {
    build_ai_kb_bundle_with_context(
        snapshot,
        AiKbContext {
            governance: gov,
            registry: None,
            downstream: None,
            lineage_edges: None,
        },
        options,
    )
}

pub fn build_ai_kb_bundle_with_context(
    snapshot: &ScanSnapshot,
    ctx: AiKbContext<'_>,
    options: AiKbOptions,
) -> Result<AiKbBundle, DbCanonError> {
    let zh = options.lang == ExportLang::Zh;
    let gov = ctx.governance;
    let mut allowed_tables: Vec<(&TableMeta, Option<SecurityLevel>)> = Vec::new();
    let mut allowed_names = BTreeSet::new();
    let mut excluded_lower = BTreeSet::new();
    let mut excluded_by_security = 0usize;

    for table in &snapshot.catalog.tables {
        let (ok, level) = table_allowed(table, gov, options.max_security_level);
        if ok {
            allowed_tables.push((table, level));
            allowed_names.insert(table.name.clone());
        } else {
            excluded_by_security += 1;
            excluded_lower.insert(table.name.to_ascii_lowercase());
        }
    }

    let profiles = build_profile_lookup(snapshot);
    let concepts = build_concept_lookup(ctx.registry);
    let mappings = build_mapping_lookup(ctx.registry);
    let downstream_map = build_downstream_lookup(ctx.downstream);

    let allowed_metrics: Vec<&Metric> = ctx
        .registry
        .map(|doc| {
            doc.metrics
                .iter()
                .filter(|m| {
                    !mentions_excluded_table(&m.expression, &excluded_lower)
                        && !m
                            .sources
                            .iter()
                            .any(|s| mentions_excluded_table(s, &excluded_lower))
                })
                .collect()
        })
        .unwrap_or_default();

    let join_adj = build_join_adjacency(snapshot, &allowed_names);
    let mut by_domain: BTreeMap<String, Vec<(&TableMeta, Option<SecurityLevel>)>> = BTreeMap::new();
    for &(table, level) in &allowed_tables {
        let domain = infer_domain(&table.name, gov);
        by_domain.entry(domain).or_default().push((table, level));
    }

    let mut l0 = String::new();
    if zh {
        l0.push_str("# AI 知识库 L0 索引地图\n\n");
        l0.push_str(&format!(
            "- 允许最高密级: `{}` | 收录表数: {} | 因密级过滤表数: {} | 业务域数: {} | 关联指标数: {}\n",
            options.max_security_level.as_str(),
            allowed_tables.len(),
            excluded_by_security,
            by_domain.len(),
            allowed_metrics.len()
        ));
        l0.push_str("- 使用建议: 仅将本文件常驻系统提示词；具体字段、高频枚举值、业务指标与 SQL 血缘请按需检索 `chunks.jsonl` 或调用 MCP `describe_table` / `find_join_path`。\n\n");
        l0.push_str("- 脱敏策略图例: `redact` 完全屏蔽样本值 · `partial` 局部掩码 · `auto` 自动检测脱敏 · `none` 仅导出非敏感元数据。\n\n");
        l0.push_str("## 业务域总览\n");
    } else {
        l0.push_str("# AI Knowledge Base L0 Index Map\n\n");
        l0.push_str(&format!(
            "- Max Security Level: `{}` | Included Tables: {} | Filtered by Security: {} | Domains: {} | Metrics: {}\n",
            options.max_security_level.as_str(),
            allowed_tables.len(),
            excluded_by_security,
            by_domain.len(),
            allowed_metrics.len()
        ));
        l0.push_str("- Usage: Keep only this L0 map in the system prompt; retrieve columns, profiled enum values, confirmed metrics, and SQL lineage on demand from `chunks.jsonl` or MCP `describe_table` / `find_join_path`.\n\n");
        l0.push_str("- Masking Legend: `redact` hides sampled values · `partial` masks middle characters · `auto` applies detector-driven masking · `none` exports non-sensitive metadata.\n\n");
        l0.push_str("## Domains\n");
    }

    let mut chunks = Vec::new();
    for (domain, tables) in &by_domain {
        let preview_names: Vec<&str> = tables
            .iter()
            .take(8)
            .map(|(t, _)| t.name.as_str())
            .collect();
        let suffix = if tables.len() > 8 { ", ..." } else { "" };
        l0.push_str(&format!(
            "- **{}** ({} {}): {}{}\n",
            domain,
            tables.len(),
            if zh { "张表" } else { "tables" },
            preview_names.join(", "),
            suffix
        ));

        let mut domain_md = format!("# {}: {}\n\n", if zh { "业务域" } else { "Domain" }, domain);
        for (table, level) in tables {
            let lv = level.map_or("unclassified", SecurityLevel::as_str);
            let comment = table
                .comment
                .as_deref()
                .map(sanitize_inline)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "-".to_string());
            domain_md.push_str(&format!(
                "- `{}` [{}] ({} cols) — {}\n",
                table.name,
                lv,
                table.columns.len(),
                comment
            ));
        }
        let fp = content_fingerprint(&domain_md);
        let tokens = estimate_tokens(&domain_md);
        chunks.push(AiKbChunk {
            id: format!("domain:{domain}"),
            tier: "L1_domain".to_string(),
            kind: "domain".to_string(),
            table: None,
            domain: domain.clone(),
            security_level: options.max_security_level.as_str().to_string(),
            owner: None,
            table_comment: None,
            tags: Vec::new(),
            pii_columns: Vec::new(),
            join_targets: Vec::new(),
            enum_columns: BTreeMap::new(),
            confirmed_concepts: Vec::new(),
            related_metrics: Vec::new(),
            lineage_consumers: Vec::new(),
            table_role: None,
            grain: None,
            primary_time_key: None,
            default_filters: Vec::new(),
            tenant_keys: Vec::new(),
            unit_hints: Vec::new(),
            column_roles: BTreeMap::new(),
            quality_alerts: Vec::new(),
            token_count: tokens,
            content_fingerprint: fp,
            content: domain_md,
        });
    }

    if !allowed_metrics.is_empty() {
        l0.push_str(if zh {
            "\n## 已收录业务指标\n"
        } else {
            "\n## Indexed Business Metrics\n"
        });
        for metric in &allowed_metrics {
            let status_txt = metric_status_label(metric.status, zh);
            l0.push_str(&format!(
                "- **{}** [{}]: `{}`\n",
                metric.name,
                status_txt,
                sanitize_inline(&metric.expression)
            ));
            let mut metric_md = format!(
                "# {}: {} [{}]\n\n- {}: `{}`\n",
                if zh { "业务指标" } else { "Metric" },
                metric.name,
                status_txt,
                if zh { "口径表达式" } else { "Expression" },
                sanitize_inline(&metric.expression)
            );
            if let Some(def) = metric
                .definition
                .as_deref()
                .map(sanitize_inline)
                .filter(|s| !s.is_empty())
            {
                metric_md.push_str(&format!(
                    "- {}: {def}\n",
                    if zh { "业务定义" } else { "Definition" }
                ));
            }
            if !metric.sources.is_empty() {
                metric_md.push_str(&format!(
                    "- {}: {}\n",
                    if zh {
                        "SQL 血缘来源"
                    } else {
                        "SQL Lineage Sources"
                    },
                    metric.sources.join(", ")
                ));
            }
            let fp = content_fingerprint(&metric_md);
            let tokens = estimate_tokens(&metric_md);
            chunks.push(AiKbChunk {
                id: format!("metric:{}", metric.id),
                tier: "L1_metric".to_string(),
                kind: "metric".to_string(),
                table: None,
                domain: "metrics".to_string(),
                security_level: options.max_security_level.as_str().to_string(),
                owner: None,
                table_comment: metric.definition.clone(),
                tags: vec![metric_status_label(metric.status, false).to_string()],
                pii_columns: Vec::new(),
                join_targets: Vec::new(),
                enum_columns: BTreeMap::new(),
                confirmed_concepts: Vec::new(),
                related_metrics: vec![metric.name.clone()],
                lineage_consumers: metric.sources.clone(),
                table_role: None,
                grain: None,
                primary_time_key: None,
                default_filters: Vec::new(),
                tenant_keys: Vec::new(),
                unit_hints: Vec::new(),
                column_roles: BTreeMap::new(),
                quality_alerts: Vec::new(),
                token_count: tokens,
                content_fingerprint: fp,
                content: metric_md,
            });
        }
    }

    let l0_chunk = AiKbChunk {
        id: "index:l0_overview".to_string(),
        tier: "L0_index".to_string(),
        kind: "overview".to_string(),
        table: None,
        domain: "all".to_string(),
        security_level: options.max_security_level.as_str().to_string(),
        owner: None,
        table_comment: None,
        tags: Vec::new(),
        pii_columns: Vec::new(),
        join_targets: Vec::new(),
        enum_columns: BTreeMap::new(),
        confirmed_concepts: Vec::new(),
        related_metrics: Vec::new(),
        lineage_consumers: Vec::new(),
        table_role: None,
        grain: None,
        primary_time_key: None,
        default_filters: Vec::new(),
        tenant_keys: Vec::new(),
        unit_hints: Vec::new(),
        column_roles: BTreeMap::new(),
        quality_alerts: Vec::new(),
        token_count: estimate_tokens(&l0),
        content_fingerprint: content_fingerprint(&l0),
        content: l0.clone(),
    };
    chunks.insert(0, l0_chunk);

    let mut profiled_enum_columns = 0usize;
    let mut lineage_linked_tables = 0usize;
    let mut tables_with_soft_delete = 0usize;
    let mut tables_with_time_axis = 0usize;
    let mut tables_with_tenant_key = 0usize;
    let table_profile_map: BTreeMap<String, &dbcanon_types::TableProfile> = snapshot
        .profiles
        .iter()
        .map(|p| (p.table.to_ascii_lowercase(), p))
        .collect();

    for &(table, level) in &allowed_tables {
        let domain = infer_domain(&table.name, gov);
        let joins = join_adj.get(&table.name).cloned().unwrap_or_default();
        let table_ds = downstream_map
            .get(&table.name.to_ascii_lowercase())
            .copied();
        let rendered = render_table_chunk_content(
            table,
            gov,
            level,
            &domain,
            &joins,
            &profiles,
            &concepts,
            &mappings,
            table_ds,
            &allowed_metrics,
            &excluded_lower,
            options.lang,
        );
        profiled_enum_columns += rendered.enum_columns.len();
        if !rendered.lineage_consumers.is_empty() {
            lineage_linked_tables += 1;
        }
        let table_gov = gov.and_then(|d| lookup_table_governance(d, &table.name));
        let owner = table_gov.and_then(|t| t.owner.clone());
        let tags = table_gov.map(|t| t.tags.clone()).unwrap_or_default();
        let table_prof = table_profile_map
            .get(&table.name.to_ascii_lowercase())
            .copied();
        let insights = analyze_table(
            table,
            table_prof,
            &snapshot.catalog.foreign_keys.constraints,
            gov,
        );
        if !insights.filter_hints.soft_delete.is_empty() {
            tables_with_soft_delete += 1;
        }
        if insights.primary_time_key.is_some() {
            tables_with_time_axis += 1;
        }
        if !insights.filter_hints.tenant_cols.is_empty() {
            tables_with_tenant_key += 1;
        }
        let mut final_content = rendered.content;
        final_content.push_str(if zh {
            "\n### 分析师防踩坑护栏\n"
        } else {
            "\n### Analytical Guardrails\n"
        });
        final_content.push_str(&format!(
            "- Role: `{}` | Grain: `{}`\n",
            insights.role, insights.grain
        ));
        if let Some(ref tk) = insights.primary_time_key {
            final_content.push_str(&format!("- Primary Time Axis: `{tk}`\n"));
        }
        if !insights.filter_hints.soft_delete.is_empty() {
            final_content.push_str(&format!(
                "- Default Active Filter: `{}`\n",
                insights.filter_hints.soft_delete.join(" AND ")
            ));
        }
        if !insights.filter_hints.tenant_cols.is_empty() {
            final_content.push_str(&format!(
                "- Tenant Isolation Keys: {}\n",
                insights.filter_hints.tenant_cols.join(", ")
            ));
        }
        if !insights.unit_hints.is_empty() {
            let formatted: Vec<String> = insights
                .unit_hints
                .iter()
                .map(|u| format!("`{}` ({})", u.column, u.unit))
                .collect();
            final_content.push_str(&format!("- Unit/Scale Hints: {}\n", formatted.join(", ")));
        }
        let alert_strings: Vec<String> = insights
            .alerts
            .iter()
            .map(|a| match a.column {
                Some(ref col) => format!("[{}] {col}: {}", a.code, a.detail),
                None => format!("[{}] {}", a.code, a.detail),
            })
            .collect();
        if !alert_strings.is_empty() {
            final_content.push_str(&format!("- Quality Alerts: {}\n", alert_strings.join("; ")));
        }
        let tokens = estimate_tokens(&final_content);
        let fp = content_fingerprint(&final_content);
        chunks.push(AiKbChunk {
            id: format!("table:{}", table.name),
            tier: "L2_table".to_string(),
            kind: "table".to_string(),
            table: Some(table.name.clone()),
            domain,
            security_level: level
                .map_or("unclassified", SecurityLevel::as_str)
                .to_string(),
            owner,
            table_comment: rendered.table_comment,
            tags,
            pii_columns: rendered.pii_columns,
            join_targets: joins,
            enum_columns: rendered.enum_columns,
            confirmed_concepts: rendered.confirmed_concepts,
            related_metrics: rendered.related_metrics,
            lineage_consumers: rendered.lineage_consumers,
            table_role: Some(insights.role),
            grain: Some(insights.grain),
            primary_time_key: insights.primary_time_key,
            default_filters: insights.filter_hints.soft_delete,
            tenant_keys: insights.filter_hints.tenant_cols,
            unit_hints: insights.unit_hints,
            column_roles: insights.column_roles,
            quality_alerts: alert_strings,
            token_count: tokens,
            content_fingerprint: fp,
            content: final_content,
        });
    }

    let mut chunks_jsonl = String::new();
    let mut chunks_index = Vec::with_capacity(chunks.len());
    let mut total_tokens = 0usize;
    for chunk in &chunks {
        let line = serde_json::to_string(chunk)
            .map_err(|e| DbCanonError::Parse(format!("serialize ai kb chunk: {e}")))?;
        chunks_jsonl.push_str(&line);
        chunks_jsonl.push('\n');
        total_tokens += chunk.token_count;
        chunks_index.push(AiKbChunkIndexEntry {
            id: chunk.id.clone(),
            tier: chunk.tier.clone(),
            domain: chunk.domain.clone(),
            security_level: chunk.security_level.clone(),
            token_count: chunk.token_count,
            content_fingerprint: chunk.content_fingerprint.clone(),
        });
    }

    let eval_pairs = build_eval_pairs(
        snapshot,
        &allowed_tables,
        &allowed_names,
        gov,
        &profiles,
        &allowed_metrics,
        options.lang,
    );
    let mut eval_pairs_jsonl = String::new();
    for pair in &eval_pairs {
        let line = serde_json::to_string(pair)
            .map_err(|e| DbCanonError::Parse(format!("serialize ai eval pair: {e}")))?;
        eval_pairs_jsonl.push_str(&line);
        eval_pairs_jsonl.push('\n');
    }

    let (lineage_summary_md, confirmed_lineage_edges) =
        build_lineage_summary_md(ctx.lineage_edges.unwrap_or(&[]), &excluded_lower, zh);
    let bundle_fingerprint = content_fingerprint(&chunks_jsonl);
    let manifest = AiKbManifest {
        schema_version: AI_KB_SCHEMA_VERSION.to_string(),
        max_security_level: options.max_security_level.as_str().to_string(),
        included_tables: allowed_tables.len(),
        excluded_tables_by_security: excluded_by_security,
        total_chunks: chunks.len(),
        total_tokens,
        eval_pair_count: eval_pairs.len(),
        profiled_enum_columns,
        metric_chunks: allowed_metrics.len(),
        lineage_linked_tables,
        tables_with_soft_delete,
        tables_with_time_axis,
        tables_with_tenant_key,
        confirmed_lineage_edges,
        bundle_fingerprint,
        chunks_index,
    };
    let manifest_json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| DbCanonError::Parse(format!("serialize ai kb manifest: {e}")))?;

    Ok(AiKbBundle {
        chunks_jsonl,
        l0_index_md: l0,
        eval_pairs_jsonl,
        manifest_json,
        lineage_summary_md,
        manifest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::impact::{ColumnDownstream, CONSUMER_SQL_FILE, CONSUMER_VIEW};
    use crate::registry::{CoverageInfo, SCHEMA_VERSION};
    use dbcanon_types::governance::{ColumnGovernance, PiiCategory, TableGovernance};
    use dbcanon_types::{
        Catalog, ColumnMeta, ColumnRef, EnumValue, Evidence, ForeignKey, ForeignKeys, TableProfile,
    };

    fn sample_snapshot_and_gov() -> (ScanSnapshot, GovernanceDocument) {
        let snap = ScanSnapshot {
            catalog: Catalog {
                tables: vec![
                    TableMeta {
                        name: "sales.orders".to_string(),
                        kind: "table".to_string(),
                        comment: Some("Order ledger".to_string()),
                        columns: vec![
                            ColumnMeta {
                                name: "order_id".to_string(),
                                data_type: "bigint".to_string(),
                                nullable: false,
                                comment: Some("Order PK".to_string()),
                                primary_key: true,
                                unique: false,
                                comment_source: Some("manual".to_string()),
                            },
                            ColumnMeta {
                                name: "user_id".to_string(),
                                data_type: "bigint".to_string(),
                                nullable: false,
                                comment: Some("Buyer ID".to_string()),
                                primary_key: false,
                                unique: false,
                                comment_source: None,
                            },
                            ColumnMeta {
                                name: "status".to_string(),
                                data_type: "varchar".to_string(),
                                nullable: false,
                                comment: Some("Order status".to_string()),
                                primary_key: false,
                                unique: false,
                                comment_source: Some("source".to_string()),
                            },
                        ],
                    },
                    TableMeta {
                        name: "crm.users".to_string(),
                        kind: "table".to_string(),
                        comment: Some("User profiles".to_string()),
                        columns: vec![
                            ColumnMeta {
                                name: "id".to_string(),
                                data_type: "bigint".to_string(),
                                nullable: false,
                                comment: Some("User PK".to_string()),
                                primary_key: true,
                                unique: false,
                                comment_source: None,
                            },
                            ColumnMeta {
                                name: "mobile_phone".to_string(),
                                data_type: "varchar".to_string(),
                                nullable: true,
                                comment: Some("Phone".to_string()),
                                primary_key: false,
                                unique: false,
                                comment_source: None,
                            },
                        ],
                    },
                ],
                foreign_keys: ForeignKeys {
                    constraints: vec![ForeignKey {
                        name: Some("fk_orders_user".to_string()),
                        from_table: "sales.orders".to_string(),
                        from_columns: vec!["user_id".to_string()],
                        to_table: "crm.users".to_string(),
                        to_columns: vec!["id".to_string()],
                    }],
                    unavailable_reason: None,
                },
            },
            routines: Vec::new(),
            profiles: vec![
                TableProfile {
                    table: "sales.orders".to_string(),
                    columns: vec![ColumnProfile {
                        column: "status".to_string(),
                        null_ratio: Some(0.0),
                        distinct_count: Some(3),
                        min_value: None,
                        max_value: None,
                        masked_common_values: Vec::new(),
                        enum_values: vec![
                            EnumValue {
                                value: "paid".to_string(),
                                count: 620,
                            },
                            EnumValue {
                                value: "pending".to_string(),
                                count: 250,
                            },
                            EnumValue {
                                value: "refunded".to_string(),
                                count: 130,
                            },
                        ],
                    }],
                    unavailable_reason: None,
                },
                TableProfile {
                    table: "crm.users".to_string(),
                    columns: vec![ColumnProfile {
                        column: "mobile_phone".to_string(),
                        null_ratio: Some(0.05),
                        distinct_count: Some(500),
                        min_value: None,
                        max_value: None,
                        masked_common_values: vec!["13812345678".to_string()],
                        enum_values: Vec::new(),
                    }],
                    unavailable_reason: None,
                },
            ],
        };

        let mut gov = GovernanceDocument::default();
        gov.tables.insert(
            "sales.orders".to_string(),
            TableGovernance {
                security_level: Some(SecurityLevel::L2),
                owner: Some("commerce-team".to_string()),
                domain: Some("Commerce".to_string()),
                tags: vec!["core".to_string()],
                columns: BTreeMap::new(),
            },
        );
        let mut users_cols = BTreeMap::new();
        users_cols.insert(
            "mobile_phone".to_string(),
            ColumnGovernance {
                security_level: Some(SecurityLevel::L3),
                pii_state: Some(PiiState::Confirmed),
                pii_category: Some(PiiCategory::Phone),
                mask_policy: Some(MaskPolicy::Partial),
                reviewed_by: Some("alice".to_string()),
                reviewed_at: Some("2026-12-22T00:00:00Z".to_string()),
            },
        );
        gov.tables.insert(
            "crm.users".to_string(),
            TableGovernance {
                security_level: Some(SecurityLevel::L3),
                owner: Some("identity-team".to_string()),
                domain: Some("CRM".to_string()),
                tags: vec!["pii".to_string()],
                columns: users_cols,
            },
        );
        (snap, gov)
    }

    #[test]
    fn ai_kb_filters_tables_above_max_security_level_without_leakage() {
        let (snap, gov) = sample_snapshot_and_gov();
        let bundle = build_ai_kb_bundle(
            &snap,
            Some(&gov),
            AiKbOptions {
                max_security_level: SecurityLevel::L2,
                lang: ExportLang::En,
            },
        )
        .unwrap();

        assert_eq!(bundle.manifest.included_tables, 1);
        assert_eq!(bundle.manifest.excluded_tables_by_security, 1);
        assert!(!bundle.chunks_jsonl.contains("crm.users"));
        assert!(!bundle.chunks_jsonl.contains("mobile_phone"));
        assert!(!bundle.l0_index_md.contains("crm.users"));
        assert!(!bundle.eval_pairs_jsonl.contains("crm.users"));
        assert!(bundle.chunks_jsonl.contains("sales.orders"));
    }

    #[test]
    fn ai_kb_full_export_emits_ndjson_chunks_joins_and_pii_eval_pairs() {
        let (snap, gov) = sample_snapshot_and_gov();
        let bundle = build_ai_kb_bundle(&snap, Some(&gov), AiKbOptions::default()).unwrap();

        assert_eq!(bundle.manifest.included_tables, 2);
        assert_eq!(bundle.manifest.excluded_tables_by_security, 0);
        let parsed_chunks: Vec<AiKbChunk> = bundle
            .chunks_jsonl
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert!(parsed_chunks.iter().any(|c| c.tier == "L0_index"));
        assert!(parsed_chunks.iter().any(|c| c.tier == "L1_domain"));
        let users_chunk = parsed_chunks
            .iter()
            .find(|c| c.table.as_deref() == Some("crm.users"))
            .unwrap();
        assert_eq!(users_chunk.pii_columns, vec!["mobile_phone"]);
        assert_eq!(users_chunk.join_targets, vec!["sales.orders"]);
        assert!(!users_chunk.content.contains("13812345678"));
        assert!(users_chunk.token_count > 0);
        assert!(!users_chunk.content_fingerprint.is_empty());

        let parsed_evals: Vec<AiEvalPair> = bundle
            .eval_pairs_jsonl
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert!(parsed_evals.iter().any(|e| e.kind == "verified_join"));
        assert!(parsed_evals
            .iter()
            .any(|e| e.kind == "pii_guardrail" && e.must_mask_columns == vec!["mobile_phone"]));
    }

    #[test]
    fn ai_kb_enriches_chunks_with_enums_real_comments_metrics_and_sql_lineage() {
        let (snap, gov) = sample_snapshot_and_gov();
        let registry = RegistryDocument {
            schema_version: SCHEMA_VERSION.to_string(),
            concepts: vec![Concept {
                id: "c_status".to_string(),
                name: "订单履约状态".to_string(),
                kind: "维度".to_string(),
                entity: Some("订单".to_string()),
                definition: Some("订单支付与退款状态机".to_string()),
                aliases: vec!["order_state".to_string()],
                status: AssetStatus::Confirmed,
                confidence: Some(1.0),
            }],
            field_mappings: vec![FieldMapping {
                field: ColumnRef {
                    table: "sales.orders".to_string(),
                    column: "status".to_string(),
                },
                concept_id: Some("c_status".to_string()),
                status: AssetStatus::Confirmed,
                confidence: Some(1.0),
                evidence: vec![Evidence {
                    kind: "manual_confirmation".to_string(),
                    summary: "财务确认口径".to_string(),
                    source: None,
                    score: Some(1.0),
                    data_verified: true,
                }],
                draft: None,
                updated_at: None,
                updated_by: None,
            }],
            metrics: vec![
                Metric {
                    id: "m_paid_orders".to_string(),
                    name: "已支付订单数".to_string(),
                    definition: Some("status='paid' 的订单去重计数".to_string()),
                    expression: "COUNT(DISTINCT sales.orders.order_id)".to_string(),
                    sources: vec!["monthly_gmv_report".to_string()],
                    status: AssetStatus::Confirmed,
                    confidence: Some(0.98),
                },
                Metric {
                    id: "m_secret_users".to_string(),
                    name: "敏感用户手机号数".to_string(),
                    definition: None,
                    expression: "COUNT(crm.users.mobile_phone)".to_string(),
                    sources: vec!["crm.users".to_string()],
                    status: AssetStatus::Confirmed,
                    confidence: Some(1.0),
                },
            ],
            issues: Vec::new(),
            sources: Vec::new(),
            coverage: CoverageInfo::default(),
        };
        let downstream = DownstreamReport {
            tables: vec![TableDownstream {
                table: "sales.orders".to_string(),
                uses: vec![
                    DownstreamReference {
                        consumer: "monthly_gmv_report".to_string(),
                        kind: CONSUMER_SQL_FILE.to_string(),
                        file: Some("queries/monthly_gmv.sql".to_string()),
                        line: 14,
                    },
                    DownstreamReference {
                        consumer: "v_daily_orders".to_string(),
                        kind: CONSUMER_VIEW.to_string(),
                        file: None,
                        line: 1,
                    },
                    DownstreamReference {
                        consumer: "crm.users".to_string(),
                        kind: CONSUMER_VIEW.to_string(),
                        file: None,
                        line: 1,
                    },
                ],
                columns: vec![ColumnDownstream {
                    column: "status".to_string(),
                    uses: vec![DownstreamReference {
                        consumer: "monthly_gmv_report".to_string(),
                        kind: CONSUMER_SQL_FILE.to_string(),
                        file: Some("queries/monthly_gmv.sql".to_string()),
                        line: 18,
                    }],
                }],
            }],
            failures: Vec::new(),
            partial_statements: 0,
        };

        let bundle = build_ai_kb_bundle_with_context(
            &snap,
            AiKbContext {
                governance: Some(&gov),
                registry: Some(&registry),
                downstream: Some(&downstream),
                lineage_edges: None,
            },
            AiKbOptions {
                max_security_level: SecurityLevel::L2,
                lang: ExportLang::Zh,
            },
        )
        .unwrap();

        assert_eq!(bundle.manifest.profiled_enum_columns, 1);
        assert_eq!(bundle.manifest.metric_chunks, 1);
        assert_eq!(bundle.manifest.lineage_linked_tables, 1);
        assert!(!bundle.chunks_jsonl.contains("m_secret_users"));
        assert!(!bundle.chunks_jsonl.contains("crm.users"));

        let chunks: Vec<AiKbChunk> = bundle
            .chunks_jsonl
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let orders = chunks
            .iter()
            .find(|c| c.table.as_deref() == Some("sales.orders"))
            .unwrap();
        assert_eq!(orders.table_comment.as_deref(), Some("Order ledger"));
        assert!(orders
            .enum_columns
            .get("status")
            .unwrap()
            .iter()
            .any(|v| v.contains("paid (62%)")));
        assert!(orders
            .confirmed_concepts
            .iter()
            .any(|c| c.contains("订单履约状态")));
        assert!(orders
            .related_metrics
            .iter()
            .any(|m| m.contains("已支付订单数")));
        assert!(orders
            .lineage_consumers
            .iter()
            .any(|l| l.contains("queries/monthly_gmv.sql:14")));
        assert!(orders.content.contains("财务确认口径"));
        assert!(orders.content.contains("enum=[paid (62%)"));

        let metric_chunk = chunks.iter().find(|c| c.tier == "L1_metric").unwrap();
        assert!(metric_chunk.content.contains("已支付订单数"));
        assert!(metric_chunk.content.contains("monthly_gmv_report"));

        let evals: Vec<AiEvalPair> = bundle
            .eval_pairs_jsonl
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert!(evals
            .iter()
            .any(|e| e.kind == "enum_filter" && e.reference_sql.contains("status = 'paid'")));
        assert!(evals
            .iter()
            .any(|e| e.kind == "verified_metric" && e.question.contains("已支付订单数")));
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiKbScorecard {
    pub total_tables: usize,
    pub commented_tables: usize,
    pub comment_coverage_pct: f64,
    pub table_comment_coverage_pct: f64,
    pub total_columns: usize,
    pub commented_columns: usize,
    pub column_comment_coverage_pct: f64,
    pub tables_with_pk: usize,
    pub pk_coverage_pct: f64,
    pub chunk_count: usize,
    pub eval_pair_count: usize,
    pub total_estimated_tokens: usize,
    pub excluded_by_security: usize,
}

pub fn build_ai_kb_scorecard(bundle: &AiKbBundle, snapshot: &ScanSnapshot) -> AiKbScorecard {
    let total_tables = snapshot.catalog.tables.len();
    let commented_tables = snapshot
        .catalog
        .tables
        .iter()
        .filter(|t| t.comment.as_deref().is_some_and(|c| !c.trim().is_empty()))
        .count();
    let mut total_columns = 0usize;
    let mut commented_columns = 0usize;
    for table in &snapshot.catalog.tables {
        for column in &table.columns {
            total_columns += 1;
            if column
                .comment
                .as_deref()
                .is_some_and(|c| !c.trim().is_empty())
            {
                commented_columns += 1;
            }
        }
    }
    let tables_with_pk = snapshot
        .catalog
        .tables
        .iter()
        .filter(|t| t.columns.iter().any(|c| c.primary_key))
        .count();
    let pct = |num: usize, den: usize| -> f64 {
        if den == 0 {
            0.0
        } else {
            ((num as f64 / den as f64) * 1000.0).round() / 10.0
        }
    };
    let table_comment_coverage_pct = pct(commented_tables, total_tables);
    let column_comment_coverage_pct = pct(commented_columns, total_columns);
    AiKbScorecard {
        total_tables,
        commented_tables,
        comment_coverage_pct: table_comment_coverage_pct,
        table_comment_coverage_pct,
        total_columns,
        commented_columns,
        column_comment_coverage_pct,
        tables_with_pk,
        pk_coverage_pct: pct(tables_with_pk, total_tables),
        chunk_count: bundle.manifest.total_chunks,
        eval_pair_count: bundle.manifest.eval_pair_count,
        total_estimated_tokens: bundle.manifest.total_tokens,
        excluded_by_security: bundle.manifest.excluded_tables_by_security,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiKbEvalReport {
    pub total_pairs: usize,
    pub passed: usize,
    pub failed: usize,
    pub issues: Vec<String>,
}

pub fn validate_ai_kb_eval_pairs(bundle: &AiKbBundle, snapshot: &ScanSnapshot) -> AiKbEvalReport {
    let known_tables: BTreeSet<String> = snapshot
        .catalog
        .tables
        .iter()
        .map(|t| t.name.to_ascii_lowercase())
        .collect();
    let mut total_pairs = 0usize;
    let mut passed = 0usize;
    let mut issues = Vec::new();
    for line in bundle.eval_pairs_jsonl.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        total_pairs += 1;
        let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            issues.push(format!("line {total_pairs}: invalid JSON"));
            continue;
        };
        let id = val.get("id").and_then(|v| v.as_str()).unwrap_or("unknown");
        let sql = val
            .get("reference_sql")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if sql.is_empty() {
            issues.push(format!("{id}: empty reference_sql"));
            continue;
        }
        if let Err(reason) =
            dbcanon_sql::check_readonly_sql(sql, dbcanon_sql::dialect::SqlDialect::Generic)
        {
            issues.push(format!(
                "{id}: reference_sql failed read-only check: {reason}"
            ));
            continue;
        }
        let mut table_ok = true;
        if let Some(arr) = val.get("required_tables").and_then(|v| v.as_array()) {
            for item in arr {
                if let Some(name) = item.as_str() {
                    if !known_tables.contains(&name.to_ascii_lowercase()) {
                        issues.push(format!(
                            "{id}: required table '{name}' missing from catalog"
                        ));
                        table_ok = false;
                    }
                }
            }
        }
        if table_ok {
            passed += 1;
        }
    }
    AiKbEvalReport {
        total_pairs,
        passed,
        failed: total_pairs.saturating_sub(passed),
        issues,
    }
}

#[cfg(test)]
mod v43_eval_tests {
    use super::*;
    use dbcanon_types::{Catalog, ColumnMeta, ForeignKeys, TableMeta};

    fn sample_snapshot() -> ScanSnapshot {
        ScanSnapshot {
            catalog: Catalog {
                tables: vec![TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Orders table".to_string()),
                    columns: vec![ColumnMeta {
                        name: "id".to_string(),
                        data_type: "bigint".to_string(),
                        nullable: false,
                        primary_key: true,
                        unique: true,
                        comment: Some("Order ID".to_string()),
                        comment_source: None,
                    }],
                }],
                foreign_keys: ForeignKeys::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        }
    }

    #[test]
    fn scorecard_and_eval_validator_flag_write_sql() {
        let snap = sample_snapshot();
        let mut bundle = build_ai_kb_bundle(&snap, None, AiKbOptions::default()).unwrap();
        let sc = build_ai_kb_scorecard(&bundle, &snap);
        assert_eq!(sc.total_tables, 1);
        assert_eq!(sc.comment_coverage_pct, 100.0);
        assert_eq!(sc.table_comment_coverage_pct, 100.0);
        assert_eq!(sc.column_comment_coverage_pct, 100.0);
        assert_eq!(sc.pk_coverage_pct, 100.0);

        bundle.eval_pairs_jsonl = [
            r#"{"id":"ok1","reference_sql":"SELECT COUNT(*) FROM orders","required_tables":["orders"]}"#,
            r#"{"id":"bad1","reference_sql":"DELETE FROM orders","required_tables":["orders"]}"#,
            r#"{"id":"bad2","reference_sql":"SELECT * FROM missing_tbl","required_tables":["missing_tbl"]}"#,
        ]
        .join("\n");
        let rep = validate_ai_kb_eval_pairs(&bundle, &snap);
        assert_eq!(rep.total_pairs, 3);
        assert_eq!(rep.passed, 1);
        assert_eq!(rep.failed, 2);
    }

    #[test]
    fn ai_kb_includes_confirmed_lineage_summary() {
        let snap = sample_snapshot();
        let edges_a = vec![
            AiKbLineageEdge {
                source: "ods_orders".to_string(),
                target: "orders".to_string(),
                relation_type: "table_flow".to_string(),
                verification_status: "accepted".to_string(),
                confidence_bps: 9_000,
                graph_name: "g1".to_string(),
            },
            AiKbLineageEdge {
                source: "orders".to_string(),
                target: "dws_orders".to_string(),
                relation_type: "table_flow".to_string(),
                verification_status: "parsed".to_string(),
                confidence_bps: 8_500,
                graph_name: "g2".to_string(),
            },
            AiKbLineageEdge {
                source: "tmp_a".to_string(),
                target: "tmp_b".to_string(),
                relation_type: "table_flow".to_string(),
                verification_status: "inferred".to_string(),
                confidence_bps: 9_500,
                graph_name: "g2".to_string(),
            },
            AiKbLineageEdge {
                source: "low_a".to_string(),
                target: "low_b".to_string(),
                relation_type: "table_flow".to_string(),
                verification_status: "parsed".to_string(),
                confidence_bps: 5_000,
                graph_name: "g2".to_string(),
            },
        ];
        let mut edges_b = edges_a.clone();
        edges_b.reverse();

        let bundle_a = build_ai_kb_bundle_with_context(
            &snap,
            AiKbContext {
                governance: None,
                registry: None,
                downstream: None,
                lineage_edges: Some(&edges_a),
            },
            AiKbOptions {
                max_security_level: SecurityLevel::L4,
                lang: ExportLang::En,
            },
        )
        .unwrap();
        let bundle_b = build_ai_kb_bundle_with_context(
            &snap,
            AiKbContext {
                governance: None,
                registry: None,
                downstream: None,
                lineage_edges: Some(&edges_b),
            },
            AiKbOptions {
                max_security_level: SecurityLevel::L4,
                lang: ExportLang::En,
            },
        )
        .unwrap();

        assert_eq!(bundle_a.manifest.confirmed_lineage_edges, 2);
        assert!(bundle_a.lineage_summary_md.contains("ods_orders"));
        assert!(bundle_a.lineage_summary_md.contains("dws_orders"));
        assert!(!bundle_a.lineage_summary_md.contains("tmp_a"));
        assert!(!bundle_a.lineage_summary_md.contains("low_a"));
        assert_eq!(bundle_a.lineage_summary_md, bundle_b.lineage_summary_md);
    }
}
