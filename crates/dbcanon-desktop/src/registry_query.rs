use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use dbcanon_export::registry::{CoverageEntry, RegistryDocument};
use dbcanon_types::{AssetStatus, Concept, Evidence, FieldDraftState, FieldMapping, Issue, Metric};
use serde::Serialize;
use serde_json::Value;

const ACTIONABLE_KINDS: &[&str] = &["metric_conflict", "same_comment_different_data"];
const GOV_KINDS: &[&str] = &[
    "metric_conflict",
    "same_comment_different_data",
    "same_name_different_meaning",
];
const LOW_THRESHOLD: f32 = 0.6;
const BATCH_THRESHOLD: f32 = 0.8;

#[derive(Debug, Clone, Serialize, Default)]
pub struct HiddenCounts {
    pub ambiguous_name: usize,
    pub parse_uncovered: usize,
    pub resolved: usize,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct CoverageSummary {
    pub covered_tables: Vec<String>,
    pub uncovered: Vec<CoverageEntry>,
    pub failures: Vec<CoverageEntry>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct SourceSummary {
    pub name: String,
    pub status: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct SnapshotCount {
    pub tables: usize,
    pub views: usize,
    pub routines: usize,
    pub profiles: usize,
    pub sql_files: usize,
    pub failed_sql_files: usize,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RegistrySummary {
    pub status: String,
    pub message: String,
    pub project_root: String,
    pub db_type: Option<String>,
    pub has_snapshot: bool,
    pub total_fields: usize,
    pub confirmed: usize,
    pub pending: usize,
    pub batchable: usize,
    pub must_decide: usize,
    pub low_count: usize,
    pub decision_count: usize,
    pub concepts_total: usize,
    pub mappings_total: usize,
    pub metrics_total: usize,
    pub issues_total: usize,
    pub actionable_total: usize,
    pub concept_groups: usize,
    pub hidden: HiddenCounts,
    pub coverage: CoverageSummary,
    pub sources: Vec<SourceSummary>,
    pub ignored_groups: usize,
    pub ignored_fields: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<SnapshotCount>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_facets: Option<GroupFacets>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RowMember {
    pub table: String,
    pub column: String,
    pub concept_id: Option<String>,
    pub status: String,
    pub confidence: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RowView {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft: Option<FieldDraftState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caliber: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translation_pending: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meanings: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meaning_forms: Option<Vec<RowMeaning>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment_forms: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chip_mute: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sev: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sev_mute: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recommendation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rec_concept_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub concept_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metric_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expression: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sources: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence_summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sql: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sql_unavailable_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<Vec<Evidence>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub members: Option<Vec<RowMember>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RegistryPage {
    pub view: String,
    pub offset: usize,
    pub limit: usize,
    pub matched: usize,
    pub total: usize,
    pub rows: Vec<RowView>,
}

#[derive(Debug, Clone)]
struct IssueFacts {
    actionable: bool,
    gov: bool,
    group: &'static str,
    heading_zh: String,
    heading_en: String,
    table: String,
    subject: String,
    sev_mute: bool,
    sev_zh: String,
    sev_en: String,
    suggestion_zh: String,
    suggestion_en: String,
    scope: usize,
    evidence_summary: String,
    evidence_count: usize,
    source_count: usize,
    sql: Option<String>,
    sql_unavailable_reason: Option<String>,
    metric_id: Option<String>,
    title_actionable: String,
    description_zh: String,
    description_en: String,
    severity_rank: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct GroupRow {
    pub name: String,
    #[serde(skip)]
    pub search: String,
    pub field_count: usize,
    pub table_count: usize,
    pub status: String,
    pub caliber: String,
    pub translation_pending: bool,
    pub suggestion: String,
    pub meanings: usize,
    pub meaning_forms: Vec<RowMeaning>,
    pub comment_forms: usize,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RowMeaning {
    pub forms: Vec<String>,
    pub fields: usize,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ViewContext<'a> {
    pub deferred: &'a [String],
    pub lang: &'a str,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct GroupFacets {
    pub all_groups: usize,
    pub prefill_groups: usize,
    pub prefill_fields: usize,
    pub all_fields: usize,
    pub conflict_groups: usize,
    pub conflict_fields: usize,
    pub suggest_groups: usize,
    pub suggest_fields: usize,
    pub none_groups: usize,
    pub none_fields: usize,
    pub ignored_groups: usize,
    pub ignored_fields: usize,
    pub confirmed_groups: usize,
    pub confirmed_fields: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClusterGroup {
    pub name: String,
    pub field_count: usize,
    pub table_count: usize,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SimilarCluster {
    pub key: String,
    pub fields: usize,
    pub groups: Vec<ClusterGroup>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SimilarReference {
    pub name: String,
    pub status: String,
    pub meaning: String,
    pub field_count: usize,
    pub table_count: usize,
}

#[derive(Debug, Clone)]
pub struct RegistryIndex {
    registry: Arc<RegistryDocument>,
    issues: Vec<IssueFacts>,
    total_fields: usize,
    confirmed: usize,
    batchable: usize,
    low_count: usize,
    decision_count: usize,
    actionable_total: usize,
    hidden: HiddenCounts,
    concept_groups: usize,
    ignored_field_count: usize,
    groups: Vec<GroupRow>,
    columns: HashMap<String, Vec<usize>>,
}

fn column_index(registry: &RegistryDocument) -> HashMap<String, Vec<usize>> {
    let mut index: HashMap<String, Vec<usize>> = HashMap::new();
    for (position, mapping) in registry.field_mappings.iter().enumerate() {
        index
            .entry(mapping.field.column.trim().to_string())
            .or_default()
            .push(position);
    }
    index
}

fn status_str(status: AssetStatus) -> &'static str {
    match status {
        AssetStatus::Confirmed => "Confirmed",
        AssetStatus::Inferred => "Inferred",
        AssetStatus::Conflict => "Conflict",
        AssetStatus::Pending => "Pending",
    }
}

fn is_resolved(status: AssetStatus) -> bool {
    matches!(status, AssetStatus::Confirmed)
}

fn name_skeleton(name: &str) -> String {
    name.chars()
        .filter(|ch| !ch.is_ascii_digit() && *ch != '_' && *ch != '-' && *ch != ' ' && *ch != '.')
        .flat_map(|ch| ch.to_lowercase())
        .collect()
}

fn reference_rank(status: &str) -> u8 {
    match status {
        "confirmed" => 0,
        "prefill" => 1,
        "suggest" => 2,
        _ => 3,
    }
}

fn meaning_for_members(members: &[&FieldMapping]) -> String {
    for mapping in members {
        if let Some(text) = mapping
            .evidence
            .iter()
            .find(|entry| entry.kind == "manual_confirmation")
            .map(|entry| entry.summary.trim())
            .filter(|text| !text.is_empty())
        {
            return text.to_string();
        }
    }
    for mapping in members {
        let text = group_comment(mapping);
        if !text.is_empty() {
            return text;
        }
    }
    for mapping in members {
        if let Some(text) = mapping
            .draft
            .as_ref()
            .and_then(|draft| draft.comment.as_deref())
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            return text.to_string();
        }
    }
    for mapping in members {
        let text = source_comment_wording(mapping);
        if !text.is_empty() {
            return text;
        }
    }
    String::new()
}

fn kind_text(kind: &str, zh: bool) -> String {
    let zh_label = match kind {
        "metric_conflict" => Some("指标口径冲突"),
        "same_comment_different_data" => Some("注释一致但数据不一致"),
        "same_name_different_meaning" => Some("同名不同含义"),
        "sql_parse_failure" => Some("解析未覆盖"),
        "missing_mapping" => Some("字段缺少映射"),
        "semantic_mismatch" => Some("取值待核对"),
        _ => None,
    };
    let en_label = match kind {
        "metric_conflict" => Some("Metric definition conflict"),
        "same_comment_different_data" => Some("Same comment, different data"),
        "same_name_different_meaning" => Some("Same column name, different meaning"),
        "missing_mapping" => Some("Missing field mapping"),
        "sql_parse_failure" => Some("SQL parse uncovered"),
        "semantic_mismatch" => Some("Value check needed"),
        _ => None,
    };
    if zh {
        zh_label
            .map(|value| value.to_string())
            .unwrap_or_else(|| kind.replace('_', " "))
    } else {
        en_label
            .map(|value| value.to_string())
            .unwrap_or_else(|| kind.replace('_', " "))
    }
}

fn severity_text(severity: &str, zh: bool) -> String {
    let key = severity.trim().to_lowercase();
    if zh {
        match key.as_str() {
            "critical" => "严重",
            "high" => "高",
            "medium" | "warn" => "中",
            "low" | "info" => "低",
            _ => "中",
        }
        .to_string()
    } else {
        match key.as_str() {
            "critical" => "Critical",
            "high" => "High",
            "medium" | "warn" => "Medium",
            "low" | "info" => "Low",
            _ => "Medium",
        }
        .to_string()
    }
}

fn severity_rank(severity: &str) -> i64 {
    match severity.trim().to_lowercase().as_str() {
        "critical" => 4,
        "high" => 3,
        "medium" | "warn" => 2,
        "low" => 1,
        "info" => 0,
        _ => 0,
    }
}

fn sev_mute(severity: &str) -> bool {
    let key = severity.trim().to_lowercase();
    key == "low" || key == "info"
}

fn token_text(issue: &Issue) -> String {
    let mut parts: Vec<String> = Vec::new();
    parts.push(issue.source.clone().unwrap_or_default());
    parts.push(issue.kind.clone());
    for entry in &issue.evidence {
        parts.push(entry.summary.clone());
        parts.push(entry.source.clone().unwrap_or_default());
        parts.push(entry.kind.clone());
    }
    parts.join(" ").to_lowercase()
}

fn chars_len(value: &str) -> usize {
    value.chars().count()
}

fn parse_stated_number(value: &str) -> Option<usize> {
    let chars: Vec<char> = value.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        if chars[index].is_ascii_digit() {
            let start = index;
            while index < chars.len() && chars[index].is_ascii_digit() {
                index += 1;
            }
            let number: String = chars[start..index].iter().collect();
            let mut cursor = index;
            while cursor < chars.len() && chars[cursor].is_whitespace() {
                cursor += 1;
            }
            let rest: String = chars[cursor..].iter().collect::<String>().to_lowercase();
            if rest.starts_with("张表") || rest.starts_with("个表") || rest.starts_with("table")
            {
                if let Ok(parsed) = number.parse::<usize>() {
                    return Some(parsed);
                }
            }
        } else {
            index += 1;
        }
    }
    None
}

fn stated_table_count(issue: &Issue) -> usize {
    for entry in &issue.evidence {
        if let Some(value) = parse_stated_number(&entry.summary) {
            if value > 0 && value < 10000 {
                return value;
            }
        }
    }
    0
}

struct MappingProj {
    table: String,
    column: String,
    concept_id: Option<String>,
}

fn names_l(tokens: &str, label_l: &str, ident_l: &str) -> bool {
    (chars_len(label_l) >= 2 && tokens.contains(label_l))
        || (chars_len(ident_l) >= 2 && tokens.contains(ident_l))
}

fn metric_for_pre<'a>(
    tokens: &str,
    metrics_lower: &[(String, String)],
    metrics: &'a [Metric],
) -> Option<&'a Metric> {
    metrics_lower
        .iter()
        .enumerate()
        .find_map(|(index, (name_l, id_l))| {
            if names_l(tokens, name_l, id_l) {
                metrics.get(index)
            } else {
                None
            }
        })
}

fn concept_for_pre<'a>(
    tokens: &str,
    concepts_lower: &[(String, String)],
    concepts: &'a [Concept],
) -> Option<&'a Concept> {
    concepts_lower
        .iter()
        .enumerate()
        .find_map(|(index, (name_l, id_l))| {
            if names_l(tokens, name_l, id_l) {
                concepts.get(index)
            } else {
                None
            }
        })
}

fn scope_count_from(tokens: &str, stated: usize, ml: &[MappingProj]) -> usize {
    if stated > 0 {
        return stated;
    }
    let mut tables: HashSet<&str> = HashSet::new();
    for proj in ml {
        if proj.table.is_empty() {
            continue;
        }
        if tokens.contains(proj.table.as_str())
            || (chars_len(&proj.column) >= 3 && tokens.contains(proj.column.as_str()))
        {
            tables.insert(proj.table.as_str());
        }
    }
    tables.len()
}

fn source_token(issue: &Issue) -> String {
    let mut candidates: Vec<String> = Vec::new();
    candidates.push(issue.source.clone().unwrap_or_default());
    for entry in &issue.evidence {
        candidates.push(entry.source.clone().unwrap_or_default());
    }
    for candidate in &candidates {
        let value = candidate.trim();
        if !value.is_empty() && !value.contains('/') && !value.contains('.') {
            return value.to_string();
        }
    }
    for candidate in &candidates {
        let value = candidate.trim();
        if !value.is_empty() {
            return value.to_string();
        }
    }
    String::new()
}

fn name_parts(value: &str) -> Vec<String> {
    value
        .trim()
        .to_lowercase()
        .split(|character| {
            character == '_' || character == '-' || character == '.' || character == '/'
        })
        .filter(|part| chars_len(part) >= 3)
        .map(|part| part.to_string())
        .collect()
}

fn issue_tables_from<'a>(tokens: &str, ml: &'a [MappingProj]) -> Vec<&'a str> {
    let mut tables: HashSet<&str> = HashSet::new();
    for proj in ml {
        if !proj.table.is_empty() && tokens.contains(proj.table.as_str()) {
            tables.insert(proj.table.as_str());
        }
    }
    let mut result: Vec<&str> = tables.into_iter().collect();
    result.sort();
    result
}

fn concept_from_tables_from(
    tokens: &str,
    concepts: &[Concept],
    concept_parts: &HashMap<String, Vec<String>>,
    ml: &[MappingProj],
) -> Option<Concept> {
    let tables = issue_tables_from(tokens, ml);
    if tables.is_empty() {
        return None;
    }
    let mut scores: HashMap<&str, i64> = HashMap::new();
    for table in &tables {
        let table: &str = table;
        let table_parts = name_parts(table);
        for proj in ml {
            if proj.table.as_str() != table {
                continue;
            }
            let Some(concept_id) = &proj.concept_id else {
                continue;
            };
            if !concepts.iter().any(|item| &item.id == concept_id) {
                continue;
            }
            let entry = scores.entry(concept_id.as_str()).or_insert(0);
            if chars_len(&proj.column) >= 3 && tokens.contains(proj.column.as_str()) {
                *entry += 2;
            }
            if let Some(parts) = concept_parts.get(concept_id) {
                if parts.iter().any(|part| table_parts.contains(part)) {
                    *entry += 2;
                }
            }
        }
    }
    let mut best_id: Option<&str> = None;
    let mut best_score = 0i64;
    let mut tied = false;
    for (id, score) in &scores {
        if *score <= 0 {
            continue;
        }
        if *score > best_score {
            best_id = Some(id);
            best_score = *score;
            tied = false;
        } else if *score == best_score {
            tied = true;
        }
    }
    let best_id = best_id?;
    if tied {
        return None;
    }
    concepts.iter().find(|item| item.id == best_id).cloned()
}

fn compose_heading(subject: &str, table: &str, count: usize, kind: &str, zh: bool) -> String {
    if !subject.is_empty() {
        if count > 0 {
            return if zh {
                format!("{subject} · {count} 张表口径不一致")
            } else {
                format!("{subject} · {count} tables disagree")
            };
        }
        return format!("{} · {}", subject, kind_text(kind, zh));
    }
    let tail = if !table.is_empty() {
        table.to_string()
    } else if zh {
        "来源待补".to_string()
    } else {
        "source unknown".to_string()
    };
    format!("{} · {}", kind_text(kind, zh), tail)
}

fn suggestion_note(issue: &Issue, zh: bool) -> String {
    let lower_needles = ["comment", "note", "annotation", "注释"];
    let note = issue.evidence.iter().find(|entry| {
        if entry.summary.trim().is_empty() {
            return false;
        }
        let haystack = format!("{} {}", entry.kind, entry.summary).to_lowercase();
        lower_needles.iter().any(|needle| haystack.contains(needle))
    });
    if let Some(entry) = note {
        if zh {
            return format!("以源注释为准：{}", entry.summary.trim());
        }
        return format!("Follow the source comment: {}", entry.summary.trim());
    }
    if zh {
        "建议先核对源注释".to_string()
    } else {
        "Check the source comment first".to_string()
    }
}

fn first_meaningful_evidence(issue: &Issue) -> String {
    issue
        .evidence
        .iter()
        .find(|entry| !entry.summary.trim().is_empty())
        .map(|entry| entry.summary.trim().to_string())
        .unwrap_or_else(|| "证据没有文字摘要".to_string())
}

fn collect_sources(issue: &Issue) -> usize {
    let mut sources: HashSet<String> = HashSet::new();
    for entry in &issue.evidence {
        if let Some(source) = &entry.source {
            if !source.trim().is_empty() {
                sources.insert(source.trim().to_string());
            }
        }
    }
    if let Some(source) = &issue.source {
        if !source.trim().is_empty() {
            sources.insert(source.trim().to_string());
        }
    }
    sources.len()
}

fn sql_from_evidence(issue: &Issue) -> Option<String> {
    for entry in &issue.evidence {
        let value = entry.summary.trim();
        let lower = value.to_lowercase();
        if !(lower.starts_with("select") || lower.starts_with("with")) {
            continue;
        }
        let mut has_trailing = false;
        if let Some(index) = value
            .char_indices()
            .find(|(_, character)| *character == ';' || *character == '；')
        {
            let after: String = value[index.0 + index.1.len_utf8()..].chars().collect();
            if after.chars().any(|character| !character.is_whitespace()) {
                has_trailing = true;
            }
        }
        if has_trailing {
            continue;
        }
        let cleaned = value
            .trim_end_matches(|character: char| {
                character == ';' || character == '；' || character.is_whitespace()
            })
            .to_string();
        if chars_len(&cleaned) <= 400 {
            return Some(cleaned);
        }
    }
    None
}

fn build_issue_facts(
    issue: &Issue,
    registry: &RegistryDocument,
    ml: &[MappingProj],
    concepts_lower: &[(String, String)],
    metrics_lower: &[(String, String)],
    concept_parts: &HashMap<String, Vec<String>>,
) -> IssueFacts {
    let resolved = is_resolved(issue.status);
    let actionable = ACTIONABLE_KINDS.contains(&issue.kind.as_str()) && !resolved;
    let gov = GOV_KINDS.contains(&issue.kind.as_str()) && !resolved;
    let group = if issue.kind == "metric_conflict" {
        "metric"
    } else {
        "family"
    };
    let tokens = token_text(issue);
    let metric = metric_for_pre(&tokens, metrics_lower, &registry.metrics);
    let concept = concept_for_pre(&tokens, concepts_lower, &registry.concepts);
    let subject = metric
        .map(|item| item.name.trim().to_string())
        .filter(|value| !value.is_empty())
        .or_else(|| {
            concept
                .map(|item| item.name.trim().to_string())
                .filter(|value| !value.is_empty())
        })
        .or_else(|| {
            concept_from_tables_from(&tokens, &registry.concepts, concept_parts, ml)
                .map(|item| item.name.trim().to_string())
                .filter(|value| !value.is_empty())
        })
        .unwrap_or_default();
    let table = source_token(issue);
    let scope = scope_count_from(&tokens, stated_table_count(issue), ml);
    let heading_zh = compose_heading(&subject, &table, scope, &issue.kind, true);
    let heading_en = compose_heading(&subject, &table, scope, &issue.kind, false);
    let definition = metric
        .and_then(|item| item.definition.clone())
        .or_else(|| concept.and_then(|item| item.definition.clone()))
        .unwrap_or_default();
    let definition = definition.trim().to_string();
    let (suggestion_zh, suggestion_en) = if !definition.is_empty() {
        (definition.clone(), definition)
    } else {
        (suggestion_note(issue, true), suggestion_note(issue, false))
    };
    let evidence_summary = first_meaningful_evidence(issue);
    let evidence_count = issue.evidence.len();
    let source_count = collect_sources(issue);
    let sql = sql_from_evidence(issue).or_else(|| {
        metric.and_then(|item| {
            if item.expression.trim().is_empty() {
                None
            } else {
                Some(item.expression.trim().to_string())
            }
        })
    });
    let table_name = metric
        .and_then(|item| {
            item.sources
                .iter()
                .find(|source| !source.contains('/') && !source.contains('.'))
                .cloned()
        })
        .unwrap_or_default();
    let sql_unavailable_reason = if sql.is_none() {
        if !table_name.is_empty() {
            Some(format!(
                "尚未生成可验证 SQL；可先用 {table_name} 新建查询。"
            ))
        } else {
            Some("当前证据没有可生成的只读 SQL，请在查询页手动编写。".to_string())
        }
    } else {
        None
    };
    let title_actionable = metric
        .map(|item| item.name.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| {
            issue
                .id
                .strip_prefix("issue_")
                .or_else(|| issue.id.strip_prefix("issue-"))
                .unwrap_or(&issue.id)
                .to_string()
        });
    let description_zh = if issue.kind == "metric_conflict" {
        format!("{title_actionable} 在不同来源中出现口径不一致，需要先确认使用哪一种定义。")
    } else {
        format!("{title_actionable} 的注释一致但数据表现不同，需要回到查询中比对明细。")
    };
    let description_en = if issue.kind == "metric_conflict" {
        format!("{title_actionable} has inconsistent definitions across sources; decide which one is canonical.")
    } else {
        format!("{title_actionable} shares a comment but the data differs; compare the details in a query.")
    };
    IssueFacts {
        actionable,
        gov,
        group,
        heading_zh,
        heading_en,
        table,
        subject,
        sev_mute: sev_mute(&issue.severity),
        sev_zh: severity_text(&issue.severity, true),
        sev_en: severity_text(&issue.severity, false),
        suggestion_zh,
        suggestion_en,
        scope,
        evidence_summary,
        evidence_count,
        source_count,
        sql,
        sql_unavailable_reason,
        metric_id: metric.map(|item| item.id.clone()),
        title_actionable,
        description_zh,
        description_en,
        severity_rank: severity_rank(&issue.severity),
    }
}

fn scope_label(scope: usize, zh: bool) -> String {
    if scope > 0 {
        if zh {
            format!("{scope} 张表")
        } else {
            format!("{scope} tables")
        }
    } else if zh {
        "字段族".to_string()
    } else {
        "field family".to_string()
    }
}

fn deferred_set(deferred: &[String]) -> HashSet<String> {
    deferred.iter().cloned().collect()
}

fn is_deferred(set: &HashSet<String>, kind: &str, key: &str) -> bool {
    set.contains(&format!("{kind}:{key}"))
}

fn mapping_key(mapping: &FieldMapping) -> String {
    format!("{}.{}", mapping.field.table, mapping.field.column)
}

fn matches_term(term: &str, values: &[&str]) -> bool {
    let needle = term.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    values
        .iter()
        .any(|value| value.to_lowercase().contains(&needle))
}

fn option_str(value: Option<&String>) -> &str {
    value.map(|inner| inner.as_str()).unwrap_or("")
}

fn capture_field_name(summary: &str) -> Option<String> {
    let marker = "字段名";
    let start = summary.find(marker)? + marker.len();
    let rest = summary[start..].trim_start();
    let name: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

fn source_comment(mapping: &FieldMapping) -> String {
    let hit = mapping.evidence.iter().find(|entry| {
        let kind = entry.kind.to_lowercase();
        kind.contains("comment") || entry.kind.contains("注释")
    });
    let summary = hit.map(|entry| entry.summary.trim()).unwrap_or("");
    if summary.is_empty() || summary.contains("数据特征缺失") {
        return String::new();
    }
    summary.to_string()
}

fn source_comment_wording(mapping: &FieldMapping) -> String {
    if let Some(draft) = &mapping.draft {
        if draft.rule == "source_comment" || draft.rule == "english_echo" {
            let text = draft.comment.as_deref().unwrap_or("").trim();
            if !text.is_empty() {
                return text.to_string();
            }
        }
    }
    source_comment(mapping)
}

fn group_comment(mapping: &FieldMapping) -> String {
    if let Some(draft) = &mapping.draft {
        if draft.state == "prefill" {
            let text = draft.comment.as_deref().unwrap_or("").trim();
            if !text.is_empty() {
                return text.to_string();
            }
        }
    }
    let hit = mapping.evidence.iter().find(|entry| {
        let kind = entry.kind.to_lowercase();
        kind.contains("comment") || entry.kind.contains("注释")
    });
    let summary = hit.map(|entry| entry.summary.trim()).unwrap_or("");
    if summary.is_empty() || summary.contains("数据特征缺失") {
        return String::new();
    }
    let normalized: String = summary
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || (*c as u32) >= 0x4E00 && (*c as u32) <= 0x9FA5)
        .collect();
    let column_norm: String = mapping
        .field
        .column
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if !normalized.is_empty() && normalized == column_norm {
        return String::new();
    }
    summary.to_string()
}

fn group_status(
    members: &[&FieldMapping],
    facts: usize,
    pending_translation: bool,
    suggestion: bool,
    conflict: bool,
    ignored: bool,
) -> &'static str {
    if !members.is_empty() && members.iter().all(|m| m.status == AssetStatus::Confirmed) {
        return "confirmed";
    }
    if ignored {
        return "ignored";
    }
    if conflict {
        return "conflict";
    }
    if !members.is_empty() && facts == members.len() {
        return "prefill";
    }
    if facts > 0 || pending_translation || suggestion {
        return "suggest";
    }
    "none"
}

impl RegistryIndex {
    pub fn build(registry: Arc<RegistryDocument>) -> Self {
        Self::build_with_ignored(registry, &BTreeSet::new())
    }

    pub fn build_with_ignored(registry: Arc<RegistryDocument>, ignored: &BTreeSet<String>) -> Self {
        let ml: Vec<MappingProj> = registry
            .field_mappings
            .iter()
            .map(|mapping| MappingProj {
                table: mapping.field.table.trim().to_lowercase(),
                column: mapping.field.column.trim().to_lowercase(),
                concept_id: mapping.concept_id.clone(),
            })
            .collect();
        let concepts_lower: Vec<(String, String)> = registry
            .concepts
            .iter()
            .map(|concept| {
                (
                    concept.name.trim().to_lowercase(),
                    concept.id.trim().to_lowercase(),
                )
            })
            .collect();
        let metrics_lower: Vec<(String, String)> = registry
            .metrics
            .iter()
            .map(|metric| {
                (
                    metric.name.trim().to_lowercase(),
                    metric.id.trim().to_lowercase(),
                )
            })
            .collect();
        let concept_parts: HashMap<String, Vec<String>> = registry
            .concepts
            .iter()
            .map(|concept| {
                (
                    concept.id.clone(),
                    name_parts(&format!("{} {}", concept.id, concept.name)),
                )
            })
            .collect();
        let issues: Vec<IssueFacts> = registry
            .issues
            .iter()
            .map(|issue| {
                build_issue_facts(
                    issue,
                    &registry,
                    &ml,
                    &concepts_lower,
                    &metrics_lower,
                    &concept_parts,
                )
            })
            .collect();
        let total_fields = registry.field_mappings.len();
        let confirmed = registry
            .field_mappings
            .iter()
            .filter(|mapping| mapping.status == AssetStatus::Confirmed)
            .count();
        let mut batchable = 0usize;
        let mut low_count = 0usize;
        for mapping in &registry.field_mappings {
            if mapping.status == AssetStatus::Confirmed {
                continue;
            }
            let Some(concept_id) = &mapping.concept_id else {
                continue;
            };
            if concept_id.is_empty() {
                continue;
            }
            let Some(confidence) = mapping.confidence else {
                continue;
            };
            if confidence >= BATCH_THRESHOLD {
                batchable += 1;
            } else if confidence < LOW_THRESHOLD {
                low_count += 1;
            }
        }
        let issue_items = issues.iter().filter(|fact| fact.gov).count();
        let decision_count = issue_items + low_count;
        let actionable_total = issues.iter().filter(|fact| fact.actionable).count();
        let ambiguous_name = registry
            .issues
            .iter()
            .filter(|issue| issue.kind == "same_name_different_meaning")
            .count();
        let parse_uncovered = registry
            .issues
            .iter()
            .filter(|issue| issue.kind == "sql_parse_failure")
            .count();
        let resolved = registry
            .issues
            .iter()
            .filter(|issue| is_resolved(issue.status))
            .count();
        let concept_groups = count_concept_groups(&registry.field_mappings);
        let mut conflict_names: HashSet<String> = HashSet::new();
        for issue in &registry.issues {
            if dbcanon_core::issue::is_resolved(issue) {
                continue;
            }
            if let Some(entry) = issue.evidence.first() {
                if let Some(captured) = capture_field_name(&entry.summary) {
                    conflict_names.insert(captured);
                }
            }
        }
        let mut concept_text: HashMap<String, String> = HashMap::new();
        for concept in &registry.concepts {
            let mut parts = vec![concept.name.clone()];
            parts.extend(concept.aliases.iter().cloned());
            concept_text.insert(concept.id.clone(), parts.join(" ").to_lowercase());
        }
        let mut group_map: HashMap<String, (String, Vec<&FieldMapping>)> = HashMap::new();
        for mapping in &registry.field_mappings {
            let name = mapping.field.column.trim().to_string();
            let entry = group_map
                .entry(name.clone())
                .or_insert_with(|| (name, Vec::new()));
            entry.1.push(mapping);
        }
        let mut ignored_field_count = 0usize;
        let mut groups: Vec<GroupRow> = group_map
            .into_iter()
            .map(|(name, (display, members))| {
                let facts = members
                    .iter()
                    .filter(|m| {
                        !group_comment(m).is_empty()
                            && m.draft
                                .as_ref()
                                .map(|d| d.state == "prefill")
                                .unwrap_or(false)
                    })
                    .count();
                let mut wording_set: HashSet<String> = HashSet::new();
                let mut translation_pending = false;
                let mut suggestion = String::new();
                for mapping in &members {
                    let wording = source_comment_wording(mapping);
                    if !wording.is_empty() {
                        wording_set.insert(wording);
                    }
                    if let Some(draft) = &mapping.draft {
                        if draft.state == "translation_pending" {
                            translation_pending = true;
                        }
                        if draft.state == "suggestion" {
                            if let Some(text) = draft.comment.as_deref().map(str::trim) {
                                if !text.is_empty() && suggestion.is_empty() {
                                    suggestion = text.to_string();
                                }
                            }
                        }
                    }
                }
                let comment_forms = wording_set.len();
                let comments: Vec<String> = members
                    .iter()
                    .map(|m| {
                        let wording = source_comment_wording(m);
                        if wording.is_empty() {
                            source_comment(m)
                        } else {
                            wording
                        }
                    })
                    .collect();
                let merged_meanings =
                    dbcanon_core::concept::merged_meaning_groups(&name, &comments);
                let meaning_forms: Vec<RowMeaning> = merged_meanings
                    .iter()
                    .map(|group| RowMeaning {
                        forms: group.forms.clone(),
                        fields: group.indices.len(),
                    })
                    .collect();
                let tables: HashSet<&str> =
                    members.iter().map(|m| m.field.table.as_str()).collect();
                let judged_tables: HashSet<&str> = merged_meanings
                    .iter()
                    .flat_map(|group| group.indices.iter())
                    .filter_map(|index| members.get(*index))
                    .map(|m| m.field.table.as_str())
                    .collect();
                let status = group_status(
                    &members,
                    facts,
                    translation_pending,
                    !suggestion.is_empty(),
                    conflict_names.contains(&name),
                    ignored.contains(&name.trim().to_lowercase()),
                )
                .to_string();
                if status == "ignored" {
                    ignored_field_count += members
                        .iter()
                        .filter(|m| m.status != AssetStatus::Confirmed)
                        .count();
                }
                let caliber = members
                    .iter()
                    .filter(|m| {
                        m.draft
                            .as_ref()
                            .map(|d| d.state == "prefill")
                            .unwrap_or(false)
                    })
                    .find_map(|m| {
                        let text = group_comment(m);
                        (!text.is_empty()).then_some(text)
                    })
                    .unwrap_or_default();
                let caliber_empty = caliber.is_empty();
                let mut search_parts: Vec<String> = vec![
                    display.to_lowercase(),
                    caliber.to_lowercase(),
                    suggestion.to_lowercase(),
                ];
                for member in &members {
                    search_parts.push(group_comment(member).to_lowercase());
                    if let Some(concept_id) = &member.concept_id {
                        if let Some(text) = concept_text.get(concept_id) {
                            search_parts.push(text.clone());
                        }
                    }
                }
                GroupRow {
                    name: display,
                    search: search_parts.join(" "),
                    field_count: members.len(),
                    table_count: if status == "conflict" {
                        judged_tables.len()
                    } else {
                        tables.len()
                    },
                    status,
                    caliber,
                    translation_pending: translation_pending && caliber_empty,
                    suggestion,
                    meanings: meaning_forms.len(),
                    meaning_forms,
                    comment_forms,
                }
            })
            .collect();
        groups.sort_by(|left, right| {
            right
                .field_count
                .cmp(&left.field_count)
                .then(left.name.cmp(&right.name))
        });
        let columns = column_index(&registry);
        Self {
            registry,
            issues,
            total_fields,
            confirmed,
            batchable,
            low_count,
            decision_count,
            actionable_total,
            hidden: HiddenCounts {
                ambiguous_name,
                parse_uncovered,
                resolved,
            },
            concept_groups,
            ignored_field_count,
            groups,
            columns,
        }
    }

    pub fn facet_groups(&self, facet: &str, limit: usize) -> Vec<(String, String)> {
        self.groups
            .iter()
            .filter(|group| group.status == facet)
            .take(limit)
            .map(|group| {
                let meaning = if facet == "suggest" {
                    if !group.suggestion.trim().is_empty() {
                        group.suggestion.clone()
                    } else {
                        group.caliber.clone()
                    }
                } else if !group.caliber.trim().is_empty() {
                    group.caliber.clone()
                } else {
                    group.suggestion.clone()
                };
                (group.name.clone(), meaning)
            })
            .collect()
    }

    pub fn count_facet(&self, facet: &str) -> usize {
        self.groups
            .iter()
            .filter(|group| group.status == facet)
            .count()
    }

    pub fn summary(
        &self,
        status: &str,
        message: &str,
        project_root: &str,
        db_type: Option<String>,
        has_snapshot: bool,
        snapshot: Option<SnapshotCount>,
    ) -> RegistrySummary {
        let unconfirmed = self.total_fields - self.confirmed;
        let open_issues = self
            .registry
            .issues
            .iter()
            .filter(|issue| !is_resolved(issue.status))
            .count();
        let pending = (unconfirmed.saturating_sub(self.ignored_field_count)) + open_issues;
        let must_decide = pending.saturating_sub(self.batchable);
        let ignored_groups = self
            .groups
            .iter()
            .filter(|group| group.status == "ignored")
            .count();
        let ignored_fields: usize = self
            .groups
            .iter()
            .filter(|group| group.status == "ignored")
            .map(|group| group.field_count)
            .sum();
        let coverage = &self.registry.coverage;
        let sources = self
            .registry
            .sources
            .iter()
            .map(|source| SourceSummary {
                name: source.name.clone(),
                status: source.status.clone(),
                note: source.note.clone(),
            })
            .collect();
        RegistrySummary {
            status: status.to_string(),
            message: message.to_string(),
            project_root: project_root.to_string(),
            db_type,
            has_snapshot,
            total_fields: self.total_fields,
            confirmed: self.confirmed,
            pending,
            batchable: self.batchable,
            must_decide,
            low_count: self.low_count,
            decision_count: self.decision_count,
            concepts_total: self.registry.concepts.len(),
            mappings_total: self.total_fields,
            metrics_total: self.registry.metrics.len(),
            issues_total: self.registry.issues.len(),
            actionable_total: self.actionable_total,
            concept_groups: self.concept_groups,
            hidden: self.hidden.clone(),
            coverage: CoverageSummary {
                covered_tables: coverage.covered_tables.clone(),
                uncovered: coverage.uncovered.clone(),
                failures: coverage.failures.clone(),
            },
            sources,
            ignored_groups,
            ignored_fields,
            snapshot,
            group_facets: Some(self.group_facets()),
        }
    }

    pub fn group_facets(&self) -> GroupFacets {
        let mut facets = GroupFacets::default();
        for group in &self.groups {
            facets.all_groups += 1;
            facets.all_fields += group.field_count;
            match group.status.as_str() {
                "conflict" => {
                    facets.conflict_groups += 1;
                    facets.conflict_fields += group.field_count;
                }
                "confirmed" => {
                    facets.confirmed_groups += 1;
                    facets.confirmed_fields += group.field_count;
                }
                "prefill" => {
                    facets.prefill_groups += 1;
                    facets.prefill_fields += group.field_count;
                }
                "suggest" => {
                    facets.suggest_groups += 1;
                    facets.suggest_fields += group.field_count;
                }
                "none" => {
                    facets.none_groups += 1;
                    facets.none_fields += group.field_count;
                }
                "ignored" => {
                    facets.ignored_groups += 1;
                    facets.ignored_fields += group.field_count;
                }
                _ => {}
            }
        }
        facets
    }

    fn facet_matches(status: &str, facet: &str) -> bool {
        if facet.is_empty() || facet == "all" {
            return true;
        }
        status == facet || (facet == "prefill" && status == "conflict")
    }

    pub fn facet_group_names(&self, facet: &str) -> Vec<String> {
        self.groups
            .iter()
            .filter(|group| Self::facet_matches(&group.status, facet))
            .map(|group| group.name.clone())
            .collect()
    }

    pub fn similar_clusters(&self, facet: &str) -> Vec<SimilarCluster> {
        let mut buckets: HashMap<String, Vec<&GroupRow>> = HashMap::new();
        for group in &self.groups {
            if !Self::facet_matches(&group.status, facet) {
                continue;
            }
            if group.status == "confirmed" || group.status == "ignored" {
                continue;
            }
            let key = name_skeleton(&group.name);
            if key.chars().count() < 3 {
                continue;
            }
            buckets.entry(key).or_default().push(group);
        }
        let mut clusters: Vec<SimilarCluster> = buckets
            .into_iter()
            .filter(|(_, groups)| groups.len() > 1)
            .map(|(key, mut groups)| {
                groups.sort_by(|left, right| {
                    right
                        .field_count
                        .cmp(&left.field_count)
                        .then(left.name.cmp(&right.name))
                });
                let fields = groups.iter().map(|group| group.field_count).sum();
                SimilarCluster {
                    key,
                    fields,
                    groups: groups
                        .into_iter()
                        .map(|group| ClusterGroup {
                            name: group.name.clone(),
                            field_count: group.field_count,
                            table_count: group.table_count,
                            status: group.status.clone(),
                        })
                        .collect(),
                }
            })
            .collect();
        clusters.sort_by(|left, right| {
            right
                .groups
                .len()
                .cmp(&left.groups.len())
                .then(right.fields.cmp(&left.fields))
                .then(left.key.cmp(&right.key))
        });
        clusters
    }

    pub fn similar_references(&self, column: &str) -> Vec<SimilarReference> {
        let skeleton = name_skeleton(column);
        if skeleton.chars().count() < 3 {
            return Vec::new();
        }
        let own = column.trim().to_lowercase();
        let mut refs: Vec<SimilarReference> = Vec::new();
        for group in &self.groups {
            if group.name.trim().to_lowercase() == own {
                continue;
            }
            if !matches!(group.status.as_str(), "confirmed" | "prefill" | "suggest") {
                continue;
            }
            if name_skeleton(&group.name) != skeleton {
                continue;
            }
            let Some(indexes) = self.columns.get(group.name.trim()) else {
                continue;
            };
            let members: Vec<&FieldMapping> = indexes
                .iter()
                .filter_map(|index| self.registry.field_mappings.get(*index))
                .collect();
            let meaning = meaning_for_members(&members);
            if meaning.is_empty() {
                continue;
            }
            refs.push(SimilarReference {
                name: group.name.clone(),
                status: group.status.clone(),
                meaning,
                field_count: group.field_count,
                table_count: group.table_count,
            });
        }
        refs.sort_by(|left, right| {
            reference_rank(&left.status)
                .cmp(&reference_rank(&right.status))
                .then(right.field_count.cmp(&left.field_count))
                .then(left.name.cmp(&right.name))
        });
        refs.truncate(8);
        refs
    }

    pub fn page(
        &self,
        view: &str,
        q: &str,
        facet: &str,
        offset: usize,
        limit: usize,
        context: ViewContext<'_>,
    ) -> RegistryPage {
        let zh = context.lang == "zh";
        let deferred = deferred_set(context.deferred);
        match view {
            "groups" => self.page_groups(q, facet, offset, limit),
            "group_members" => self.page_group_members(q, offset, limit),
            "concepts" => self.page_concepts(q, offset, limit),
            "mappings" => self.page_mappings(q, offset, limit),
            "metrics" => self.page_metrics(q, offset, limit),
            "issues" => self.page_issues(q, offset, limit, zh),
            "today" => self.page_today(q, offset, limit, &deferred, zh),
            "gov_decision" | "gov_batch" | "gov_all" | "gov_concepts" => {
                self.page_governance(view, q, offset, limit, &deferred, zh)
            }
            _ => RegistryPage {
                view: view.to_string(),
                offset,
                limit,
                matched: 0,
                total: 0,
                rows: Vec::new(),
            },
        }
    }

    fn page_concepts(&self, q: &str, offset: usize, limit: usize) -> RegistryPage {
        let total = self.registry.concepts.len();
        let filtered: Vec<&Concept> = self
            .registry
            .concepts
            .iter()
            .filter(|concept| {
                matches_term(
                    q,
                    &[
                        concept.name.as_str(),
                        concept.id.as_str(),
                        concept.kind.as_str(),
                        option_str(concept.entity.as_ref()),
                        option_str(concept.definition.as_ref()),
                        status_str(concept.status),
                    ],
                )
            })
            .collect();
        let matched = filtered.len();
        let rows: Vec<RowView> = filtered
            .iter()
            .skip(offset)
            .take(limit)
            .map(|concept| RowView {
                key: Some(concept.id.clone()),
                kind: Some("concept".to_string()),
                id: Some(concept.id.clone()),
                name: Some(concept.name.clone()),
                entity: concept.entity.clone(),
                kind_text: Some(concept.kind.clone()),
                status: Some(status_str(concept.status).to_string()),
                confidence: concept.confidence,
                ..Default::default()
            })
            .collect();
        RegistryPage {
            view: "concepts".to_string(),
            offset,
            limit,
            matched,
            total,
            rows,
        }
    }

    fn page_groups(&self, q: &str, facet: &str, offset: usize, limit: usize) -> RegistryPage {
        let needle = q.trim().to_lowercase();
        let wanted = facet.trim();
        let filtered: Vec<&GroupRow> = self
            .groups
            .iter()
            .filter(|group| {
                wanted.is_empty()
                    || wanted == "all"
                    || group.status == wanted
                    || (wanted == "prefill" && group.status == "conflict")
            })
            .filter(|group| {
                if needle.is_empty() {
                    return true;
                }
                group.name.contains(&needle) || group.search.contains(&needle)
            })
            .collect();
        let matched = filtered.len();
        let rows: Vec<RowView> = filtered
            .iter()
            .skip(offset)
            .take(limit)
            .map(|group| RowView {
                key: Some(group.name.clone()),
                kind: Some("group".to_string()),
                name: Some(group.name.clone()),
                status: Some(group.status.clone()),
                table_count: Some(group.table_count),
                field_count: Some(group.field_count),
                caliber: Some(group.caliber.clone()),
                translation_pending: Some(group.translation_pending),
                suggestion: Some(group.suggestion.clone()),
                meanings: Some(group.meanings),
                meaning_forms: Some(group.meaning_forms.clone()),
                comment_forms: Some(group.comment_forms),
                ..Default::default()
            })
            .collect();
        RegistryPage {
            view: "groups".to_string(),
            offset,
            limit,
            matched,
            total: self.groups.len(),
            rows,
        }
    }

    fn page_group_members(&self, q: &str, offset: usize, limit: usize) -> RegistryPage {
        let name = q.trim();
        let empty: Vec<usize> = Vec::new();
        let hits = self.columns.get(name).unwrap_or(&empty);
        let matched = hits.len();
        let rows: Vec<RowView> = hits
            .iter()
            .skip(offset)
            .take(limit)
            .filter_map(|position| self.registry.field_mappings.get(*position))
            .map(|mapping| RowView {
                key: Some(mapping_key(mapping)),
                kind: Some("member".to_string()),
                table: Some(mapping.field.table.clone()),
                column: Some(mapping.field.column.clone()),
                concept_id: mapping.concept_id.clone(),
                draft: mapping.draft.clone(),
                status: Some(status_str(mapping.status).to_string()),
                confidence: mapping.confidence,
                evidence_count: Some(mapping.evidence.len()),
                evidence: Some(mapping.evidence.clone()),
                ..Default::default()
            })
            .collect();
        RegistryPage {
            view: "group_members".to_string(),
            offset,
            limit,
            matched,
            total: matched,
            rows,
        }
    }

    fn page_mappings(&self, q: &str, offset: usize, limit: usize) -> RegistryPage {
        let total = self.registry.field_mappings.len();
        let filtered: Vec<&FieldMapping> = self
            .registry
            .field_mappings
            .iter()
            .filter(|mapping| {
                let mut values: Vec<&str> = vec![
                    mapping.field.table.as_str(),
                    mapping.field.column.as_str(),
                    option_str(mapping.concept_id.as_ref()),
                    status_str(mapping.status),
                ];
                for entry in &mapping.evidence {
                    values.push(entry.summary.as_str());
                }
                matches_term(q, &values)
            })
            .collect();
        let matched = filtered.len();
        let rows: Vec<RowView> = filtered
            .iter()
            .skip(offset)
            .take(limit)
            .map(|mapping| RowView {
                key: Some(mapping_key(mapping)),
                kind: Some("mapping".to_string()),
                table: Some(mapping.field.table.clone()),
                column: Some(mapping.field.column.clone()),
                concept_id: mapping.concept_id.clone(),
                draft: mapping.draft.clone(),
                status: Some(status_str(mapping.status).to_string()),
                confidence: mapping.confidence,
                evidence_count: Some(mapping.evidence.len()),
                evidence: Some(mapping.evidence.clone()),
                ..Default::default()
            })
            .collect();
        RegistryPage {
            view: "mappings".to_string(),
            offset,
            limit,
            matched,
            total,
            rows,
        }
    }

    fn page_metrics(&self, q: &str, offset: usize, limit: usize) -> RegistryPage {
        let total = self.registry.metrics.len();
        let filtered: Vec<&Metric> = self
            .registry
            .metrics
            .iter()
            .filter(|metric| {
                let mut values: Vec<&str> = vec![
                    metric.id.as_str(),
                    metric.name.as_str(),
                    metric.expression.as_str(),
                    option_str(metric.definition.as_ref()),
                    status_str(metric.status),
                ];
                for source in &metric.sources {
                    values.push(source.as_str());
                }
                matches_term(q, &values)
            })
            .collect();
        let matched = filtered.len();
        let rows: Vec<RowView> = filtered
            .iter()
            .skip(offset)
            .take(limit)
            .map(|metric| RowView {
                key: Some(metric.id.clone()),
                kind: Some("metric".to_string()),
                id: Some(metric.id.clone()),
                name: Some(metric.name.clone()),
                expression: Some(metric.expression.clone()),
                sources: Some(metric.sources.clone()),
                status: Some(status_str(metric.status).to_string()),
                confidence: metric.confidence,
                ..Default::default()
            })
            .collect();
        RegistryPage {
            view: "metrics".to_string(),
            offset,
            limit,
            matched,
            total,
            rows,
        }
    }

    fn page_issues(&self, q: &str, offset: usize, limit: usize, zh: bool) -> RegistryPage {
        let total = self.registry.issues.len();
        let filtered: Vec<&Issue> = self
            .registry
            .issues
            .iter()
            .filter(|issue| {
                let mut values: Vec<&str> = vec![
                    issue.id.as_str(),
                    issue.kind.as_str(),
                    issue.severity.as_str(),
                    status_str(issue.status),
                    option_str(issue.source.as_ref()),
                ];
                for entry in &issue.evidence {
                    values.push(entry.summary.as_str());
                }
                matches_term(q, &values)
            })
            .collect();
        let matched = filtered.len();
        let rows: Vec<RowView> = filtered
            .iter()
            .skip(offset)
            .take(limit)
            .map(|issue| RowView {
                key: Some(issue.id.clone()),
                kind: Some("issue".to_string()),
                id: Some(issue.id.clone()),
                kind_text: Some(kind_text(&issue.kind, zh)),
                severity: Some(issue.severity.clone()),
                status: Some(status_str(issue.status).to_string()),
                table: issue.source.clone(),
                evidence_count: Some(issue.evidence.len()),
                evidence: Some(issue.evidence.clone()),
                ..Default::default()
            })
            .collect();
        RegistryPage {
            view: "issues".to_string(),
            offset,
            limit,
            matched,
            total,
            rows,
        }
    }

    fn today_row(&self, index: usize, zh: bool) -> Option<RowView> {
        let issue = self.registry.issues.get(index)?;
        let fact = self.issues.get(index)?;
        Some(RowView {
            key: Some(issue.id.clone()),
            kind: Some("actionable".to_string()),
            id: Some(issue.id.clone()),
            title: Some(fact.title_actionable.clone()),
            description: Some(if zh {
                fact.description_zh.clone()
            } else {
                fact.description_en.clone()
            }),
            subject: Some(fact.subject.clone()),
            table: Some(fact.table.clone()),
            sev: Some(if zh {
                fact.sev_zh.clone()
            } else {
                fact.sev_en.clone()
            }),
            sev_mute: Some(fact.sev_mute),
            severity: Some(issue.severity.clone()),
            evidence_summary: Some(fact.evidence_summary.clone()),
            evidence_count: Some(fact.evidence_count),
            source_count: Some(fact.source_count),
            sql: fact.sql.clone(),
            sql_unavailable_reason: fact.sql_unavailable_reason.clone(),
            metric_id: fact.metric_id.clone(),
            recommendation: Some(if zh {
                fact.suggestion_zh.clone()
            } else {
                fact.suggestion_en.clone()
            }),
            evidence: Some(issue.evidence.clone()),
            ..Default::default()
        })
    }

    fn page_today(
        &self,
        q: &str,
        offset: usize,
        limit: usize,
        deferred: &HashSet<String>,
        zh: bool,
    ) -> RegistryPage {
        let mut entries: Vec<(usize, &IssueFacts, &Issue)> = Vec::new();
        for (index, issue) in self.registry.issues.iter().enumerate() {
            let fact = &self.issues[index];
            if !fact.actionable {
                continue;
            }
            if is_deferred(deferred, "issue", &issue.id) {
                continue;
            }
            if !q.trim().is_empty() {
                let needle = q.trim().to_lowercase();
                let haystack = format!(
                    "{} {} {}",
                    if zh {
                        &fact.heading_zh
                    } else {
                        &fact.heading_en
                    },
                    fact.evidence_summary,
                    if zh {
                        &fact.suggestion_zh
                    } else {
                        &fact.suggestion_en
                    }
                )
                .to_lowercase();
                if !haystack.contains(&needle) {
                    continue;
                }
            }
            entries.push((index, fact, issue));
        }
        entries.sort_by(|left, right| {
            right
                .1
                .severity_rank
                .cmp(&left.1.severity_rank)
                .then(right.1.evidence_count.cmp(&left.1.evidence_count))
                .then_with(|| {
                    let left_title = if zh {
                        &left.1.heading_zh
                    } else {
                        &left.1.heading_en
                    };
                    let right_title = if zh {
                        &right.1.heading_zh
                    } else {
                        &right.1.heading_en
                    };
                    left_title.cmp(right_title)
                })
        });
        let total = entries.len();
        let matched = entries.len();
        let rows: Vec<RowView> = entries
            .iter()
            .skip(offset)
            .take(limit)
            .filter_map(|(index, _, _)| self.today_row(*index, zh))
            .collect();
        RegistryPage {
            view: "today".to_string(),
            offset,
            limit,
            matched,
            total,
            rows,
        }
    }

    fn issue_governance_row(
        &self,
        index: usize,
        deferred: &HashSet<String>,
        zh: bool,
    ) -> Option<RowView> {
        let issue = self.registry.issues.get(index)?;
        let fact = self.issues.get(index)?;
        let title = if zh {
            fact.heading_zh.clone()
        } else {
            fact.heading_en.clone()
        };
        let table = if !fact.table.is_empty() && !title.contains(&fact.table) {
            Some(fact.table.clone())
        } else {
            None
        };
        let summary = format!(
            "{} · {} {}",
            scope_label(fact.scope, zh),
            fact.evidence_count,
            if zh { "条证据" } else { "evidence" }
        );
        let row = RowView {
            key: Some(issue.id.clone()),
            kind: Some("issue".to_string()),
            group: Some(fact.group.to_string()),
            id: Some(issue.id.clone()),
            title: Some(title),
            chip: Some(kind_text(&issue.kind, zh)),
            chip_mute: Some(false),
            table,
            summary: Some(summary),
            sev: Some(if zh {
                fact.sev_zh.clone()
            } else {
                fact.sev_en.clone()
            }),
            sev_mute: Some(fact.sev_mute),
            severity: Some(issue.severity.clone()),
            recommendation: Some(if zh {
                fact.suggestion_zh.clone()
            } else {
                fact.suggestion_en.clone()
            }),
            rec_concept_id: None,
            confidence: None,
            evidence_count: Some(fact.evidence_count),
            evidence: Some(issue.evidence.clone()),
            status: Some(status_str(issue.status).to_string()),
            ..Default::default()
        };
        if is_deferred(deferred, "issue", &issue.id) {
            None
        } else {
            Some(row)
        }
    }

    fn mapping_governance_row(
        &self,
        mapping: &FieldMapping,
        group: &str,
        zh: bool,
        concept_name: &dyn Fn(&str) -> String,
    ) -> RowView {
        let key = mapping_key(mapping);
        let concept_label = mapping
            .concept_id
            .as_ref()
            .map(|id| concept_name(id))
            .unwrap_or_else(|| {
                if zh {
                    "未归类".to_string()
                } else {
                    "Unmapped".to_string()
                }
            });
        let confidence = mapping.confidence.unwrap_or(0.0);
        let chip_label = if group == "batch" {
            if zh { "可批量" } else { "Batch-able" }.to_string()
        } else if zh {
            "低置信度".to_string()
        } else {
            "Low confidence".to_string()
        };
        RowView {
            key: Some(format!("mapping:{key}")),
            kind: Some("mapping".to_string()),
            group: Some(group.to_string()),
            table: Some(mapping.field.table.clone()),
            column: Some(mapping.field.column.clone()),
            title: Some(key),
            chip: Some(chip_label),
            chip_mute: Some(true),
            summary: Some(format!("{concept_label} · {confidence:.2}")),
            recommendation: Some(concept_label),
            rec_concept_id: mapping.concept_id.clone(),
            concept_id: mapping.concept_id.clone(),
            confidence: mapping.confidence,
            sev: Some(String::new()),
            sev_mute: Some(false),
            evidence: Some(mapping.evidence.clone()),
            evidence_count: Some(mapping.evidence.len()),
            status: Some(status_str(mapping.status).to_string()),
            ..Default::default()
        }
    }

    fn is_low(mapping: &FieldMapping) -> bool {
        if mapping.status == AssetStatus::Confirmed {
            return false;
        }
        let Some(concept_id) = &mapping.concept_id else {
            return false;
        };
        if concept_id.is_empty() {
            return false;
        }
        match mapping.confidence {
            Some(confidence) => confidence < LOW_THRESHOLD,
            None => false,
        }
    }

    fn is_batch(mapping: &FieldMapping) -> bool {
        if mapping.status == AssetStatus::Confirmed {
            return false;
        }
        let Some(concept_id) = &mapping.concept_id else {
            return false;
        };
        if concept_id.is_empty() {
            return false;
        }
        matches!(mapping.confidence, Some(confidence) if confidence >= BATCH_THRESHOLD)
    }

    fn page_governance(
        &self,
        view: &str,
        q: &str,
        offset: usize,
        limit: usize,
        deferred: &HashSet<String>,
        zh: bool,
    ) -> RegistryPage {
        let concept_name = |id: &str| -> String {
            self.registry
                .concepts
                .iter()
                .find(|concept| concept.id == id)
                .map(|concept| concept.name.clone())
                .unwrap_or_else(|| id.to_string())
        };
        if view == "gov_concepts" {
            return self.page_concept_groups(q, offset, limit, deferred, zh);
        }
        let mut rows: Vec<RowView> = Vec::new();
        let include_issues = view != "gov_batch";
        let include_batch = view == "gov_batch" || view == "gov_all";
        let include_low = view == "gov_decision" || view == "gov_all";
        if include_issues {
            let mut family: Vec<RowView> = Vec::new();
            let mut metric: Vec<RowView> = Vec::new();
            for (index, fact) in self.issues.iter().enumerate() {
                if !fact.gov {
                    continue;
                }
                if let Some(row) = self.issue_governance_row(index, deferred, zh) {
                    if row.group.as_deref() == Some("metric") {
                        metric.push(row);
                    } else {
                        family.push(row);
                    }
                }
            }
            rows.extend(family);
            rows.extend(metric);
        }
        if include_low {
            let mut count = 0usize;
            for mapping in &self.registry.field_mappings {
                if count >= 300 {
                    break;
                }
                if !Self::is_low(mapping) {
                    continue;
                }
                if is_deferred(deferred, "mapping", &mapping_key(mapping)) {
                    continue;
                }
                rows.push(self.mapping_governance_row(mapping, "low", zh, &concept_name));
                count += 1;
            }
        }
        if include_batch {
            let mut count = 0usize;
            for mapping in &self.registry.field_mappings {
                if count >= 300 {
                    break;
                }
                if !Self::is_batch(mapping) {
                    continue;
                }
                if is_deferred(deferred, "mapping", &mapping_key(mapping)) {
                    continue;
                }
                rows.push(self.mapping_governance_row(mapping, "batch", zh, &concept_name));
                count += 1;
            }
        }
        if !q.trim().is_empty() {
            let needle = q.trim().to_lowercase();
            rows.retain(|row| {
                let haystack = format!(
                    "{} {} {} {}",
                    row.title.clone().unwrap_or_default(),
                    row.summary.clone().unwrap_or_default(),
                    row.recommendation.clone().unwrap_or_default(),
                    row.chip.clone().unwrap_or_default()
                )
                .to_lowercase();
                haystack.contains(&needle)
            });
        }
        let total = rows.len();
        let matched = rows.len();
        let rows: Vec<RowView> = rows.into_iter().skip(offset).take(limit).collect();
        RegistryPage {
            view: view.to_string(),
            offset,
            limit,
            matched,
            total,
            rows,
        }
    }

    fn page_concept_groups(
        &self,
        q: &str,
        offset: usize,
        limit: usize,
        _deferred: &HashSet<String>,
        zh: bool,
    ) -> RegistryPage {
        let mut order: Vec<String> = Vec::new();
        let mut groups: HashMap<String, Vec<&FieldMapping>> = HashMap::new();
        for mapping in &self.registry.field_mappings {
            if mapping.status == AssetStatus::Confirmed {
                continue;
            }
            let Some(concept_id) = &mapping.concept_id else {
                continue;
            };
            if concept_id.is_empty() {
                continue;
            }
            if !groups.contains_key(concept_id) {
                order.push(concept_id.clone());
            }
            groups.entry(concept_id.clone()).or_default().push(mapping);
        }
        let mut entries: Vec<(String, Vec<&FieldMapping>)> = order
            .into_iter()
            .map(|concept_id| {
                let items = groups.remove(&concept_id).unwrap_or_default();
                (concept_id, items)
            })
            .collect();
        entries.sort_by_key(|left| std::cmp::Reverse(left.1.len()));
        if !q.trim().is_empty() {
            let needle = q.trim().to_lowercase();
            entries.retain(|(concept_id, _)| {
                concept_id.to_lowercase().contains(&needle)
                    || self
                        .registry
                        .concepts
                        .iter()
                        .find(|concept| concept.id == *concept_id)
                        .map(|concept| concept.name.to_lowercase().contains(&needle))
                        .unwrap_or(false)
            });
        }
        let total = entries.len();
        let matched = entries.len();
        let rows: Vec<RowView> = entries
            .iter()
            .skip(offset)
            .take(limit)
            .map(|(concept_id, items)| {
                let name = self
                    .registry
                    .concepts
                    .iter()
                    .find(|concept| concept.id == *concept_id)
                    .map(|concept| concept.name.clone())
                    .unwrap_or_else(|| concept_id.clone());
                let members: Vec<RowMember> = items
                    .iter()
                    .map(|mapping| RowMember {
                        table: mapping.field.table.clone(),
                        column: mapping.field.column.clone(),
                        concept_id: mapping.concept_id.clone(),
                        status: status_str(mapping.status).to_string(),
                        confidence: mapping.confidence,
                    })
                    .collect();
                RowView {
                    key: Some(format!("concept:{concept_id}")),
                    kind: Some("concept_group".to_string()),
                    group: Some("concept".to_string()),
                    id: Some(concept_id.clone()),
                    concept_id: Some(concept_id.clone()),
                    title: Some(name),
                    subtitle: Some(format!(
                        "{} {}",
                        items.len(),
                        if zh { "个字段" } else { "fields" }
                    )),
                    summary: Some(format!(
                        "{} {}",
                        items.len(),
                        if zh { "个字段" } else { "fields" }
                    )),
                    evidence_count: Some(items.len()),
                    members: Some(members),
                    ..Default::default()
                }
            })
            .collect();
        RegistryPage {
            view: "gov_concepts".to_string(),
            offset,
            limit,
            matched,
            total,
            rows,
        }
    }

    pub fn detail(
        &self,
        kind: &str,
        table: Option<&str>,
        column: Option<&str>,
        id: Option<&str>,
    ) -> Value {
        match kind {
            "concept" => {
                let target = id.unwrap_or_default();
                self.registry
                    .concepts
                    .iter()
                    .find(|concept| concept.id == target)
                    .map(|concept| serde_json::to_value(concept).unwrap_or(Value::Null))
                    .unwrap_or(Value::Null)
            }
            "mapping" => {
                let wanted_table = table.unwrap_or_default();
                let wanted_column = column.unwrap_or_default();
                self.registry
                    .field_mappings
                    .iter()
                    .find(|mapping| {
                        mapping.field.table == wanted_table && mapping.field.column == wanted_column
                    })
                    .map(|mapping| serde_json::to_value(mapping).unwrap_or(Value::Null))
                    .unwrap_or(Value::Null)
            }
            "metric" => {
                let target = id.unwrap_or_default();
                self.registry
                    .metrics
                    .iter()
                    .find(|metric| metric.id == target)
                    .map(|metric| serde_json::to_value(metric).unwrap_or(Value::Null))
                    .unwrap_or(Value::Null)
            }
            "issue" => {
                let target = id.unwrap_or_default();
                self.registry
                    .issues
                    .iter()
                    .find(|issue| issue.id == target)
                    .map(|issue| serde_json::to_value(issue).unwrap_or(Value::Null))
                    .unwrap_or(Value::Null)
            }
            _ => Value::Null,
        }
    }
}

fn count_concept_groups(mappings: &[FieldMapping]) -> usize {
    let mut groups: HashSet<String> = HashSet::new();
    for mapping in mappings {
        if mapping.status == AssetStatus::Confirmed {
            continue;
        }
        if let Some(concept_id) = &mapping.concept_id {
            if !concept_id.is_empty() {
                groups.insert(concept_id.clone());
            }
        }
    }
    groups.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{AssetStatus, ColumnRef};

    fn ev(summary: &str) -> Evidence {
        Evidence {
            kind: "sql".to_string(),
            summary: summary.to_string(),
            source: Some("core".to_string()),
            score: None,
            data_verified: false,
        }
    }

    fn sample() -> RegistryDocument {
        let mut doc = RegistryDocument::new();
        doc.concepts.push(Concept {
            id: "c_amount".to_string(),
            name: "订单金额".to_string(),
            kind: "measure".to_string(),
            entity: None,
            definition: Some("含税金额".to_string()),
            aliases: Vec::new(),
            status: AssetStatus::Inferred,
            confidence: Some(0.9),
        });
        for index in 0..10 {
            doc.field_mappings.push(FieldMapping {
                field: ColumnRef {
                    table: format!("t{index}"),
                    column: "amount".to_string(),
                },
                concept_id: if index < 6 {
                    Some("c_amount".to_string())
                } else {
                    None
                },
                status: if index < 3 {
                    AssetStatus::Confirmed
                } else {
                    AssetStatus::Inferred
                },
                confidence: Some(if index % 2 == 0 { 0.9 } else { 0.5 }),
                evidence: Vec::new(),
                draft: None,
                updated_at: None,
                updated_by: None,
            });
        }
        doc.metrics.push(Metric {
            id: "m_gmv".to_string(),
            name: "成交总额".to_string(),
            definition: None,
            expression: "SUM(amount)".to_string(),
            sources: vec!["t0".to_string()],
            status: AssetStatus::Inferred,
            confidence: None,
        });
        doc.issues.push(Issue {
            id: "issue_a".to_string(),
            kind: "same_name_different_meaning".to_string(),
            severity: "high".to_string(),
            evidence: vec![ev("t0 and t1 disagree in meaning")],
            status: AssetStatus::Pending,
            source: Some("core".to_string()),
        });
        doc.issues.push(Issue {
            id: "issue_b".to_string(),
            kind: "metric_conflict".to_string(),
            severity: "high".to_string(),
            evidence: vec![ev("成交总额 has two definitions")],
            status: AssetStatus::Pending,
            source: Some("core".to_string()),
        });
        doc
    }

    fn view_context() -> ViewContext<'static> {
        ViewContext {
            deferred: &[],
            lang: "zh",
        }
    }

    #[test]
    fn summary_counts_full_registry() {
        let index = RegistryIndex::build(Arc::new(sample()));
        let summary = index.summary("ready", "", "/tmp", None, false, None);
        assert_eq!(summary.total_fields, 10);
        assert_eq!(summary.confirmed, 3);
        assert_eq!(summary.mappings_total, 10);
        assert_eq!(summary.concepts_total, 1);
        assert_eq!(summary.metrics_total, 1);
        assert_eq!(summary.issues_total, 2);
        assert_eq!(summary.actionable_total, 1);
        assert_eq!(summary.pending, 9);
    }

    #[test]
    fn mapping_page_filters_over_full_data() {
        let index = RegistryIndex::build(Arc::new(sample()));
        let page = index.page("mappings", "t3", "", 0, 50, view_context());
        assert_eq!(page.total, 10);
        assert_eq!(page.matched, 1);
        assert_eq!(page.rows.len(), 1);
        assert_eq!(page.rows[0].table.as_deref(), Some("t3"));
    }

    #[test]
    fn mapping_page_offset_slices_window() {
        let index = RegistryIndex::build(Arc::new(sample()));
        let first = index.page("mappings", "", "", 0, 4, view_context());
        assert_eq!(first.matched, 10);
        assert_eq!(first.rows.len(), 4);
        let second = index.page("mappings", "", "", 4, 4, view_context());
        assert_eq!(second.rows.len(), 4);
        assert_ne!(first.rows[0].key, second.rows[0].key);
    }

    #[test]
    fn governance_page_contains_issues() {
        let index = RegistryIndex::build(Arc::new(sample()));
        let page = index.page("gov_decision", "", "", 0, 50, view_context());
        assert!(page.matched >= 2);
        assert!(page
            .rows
            .iter()
            .any(|row| row.kind.as_deref() == Some("issue")));
    }

    #[test]
    fn detail_returns_full_issue() {
        let index = RegistryIndex::build(Arc::new(sample()));
        let value = index.detail("issue", None, None, Some("issue_a"));
        assert_eq!(
            value.get("id").and_then(|item| item.as_str()),
            Some("issue_a")
        );
        assert!(value.get("evidence").is_some());
    }

    #[test]
    fn groups_view_paginates_by_field_name_and_computes_status() {
        let mut doc = RegistryDocument::new();
        for (table, comment) in [("ods_member", "会员编号"), ("dwd_order", "会员编号")] {
            doc.field_mappings.push(FieldMapping {
                field: ColumnRef {
                    table: table.to_string(),
                    column: "member_code".to_string(),
                },
                concept_id: Some("c1".to_string()),
                status: AssetStatus::Inferred,
                confidence: None,
                evidence: Vec::new(),
                draft: Some(FieldDraftState {
                    state: "prefill".to_string(),
                    rule: "source_comment".to_string(),
                    comment: Some(comment.to_string()),
                    prefill: true,
                    needs_translation: false,
                }),
                updated_at: None,
                updated_by: None,
            });
        }
        for (table, comment) in [("ads_x", "所属部门"), ("dwd_y", "付款方式")] {
            doc.field_mappings.push(FieldMapping {
                field: ColumnRef {
                    table: table.to_string(),
                    column: "create_time".to_string(),
                },
                concept_id: None,
                status: AssetStatus::Inferred,
                confidence: None,
                evidence: Vec::new(),
                draft: Some(FieldDraftState {
                    state: "prefill".to_string(),
                    rule: "source_comment".to_string(),
                    comment: Some(comment.to_string()),
                    prefill: true,
                    needs_translation: false,
                }),
                updated_at: None,
                updated_by: None,
            });
        }
        doc.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "dwd_z".to_string(),
                column: "note".to_string(),
            },
            concept_id: None,
            status: AssetStatus::Inferred,
            confidence: None,
            evidence: Vec::new(),
            draft: None,
            updated_at: None,
            updated_by: None,
        });
        doc.issues.push(Issue {
            id: "issue_sndm".to_string(),
            kind: "same_name_different_meaning".to_string(),
            severity: "medium".to_string(),
            evidence: vec![ev(
                "字段名 create_time 在 ads_x 注释为 所属部门 在 dwd_y 注释为 付款方式",
            )],
            status: AssetStatus::Pending,
            source: Some("core".to_string()),
        });
        let index = RegistryIndex::build(Arc::new(doc));
        let page = index.page("groups", "", "", 0, 50, view_context());
        assert_eq!(page.total, 3);
        assert_eq!(page.matched, 3);
        let by_name = |name: &str| {
            page.rows
                .iter()
                .find(|row| row.name.as_deref() == Some(name))
                .cloned()
                .unwrap_or_else(|| panic!("group {name} missing"))
        };
        let member = by_name("member_code");
        assert_eq!(member.status.as_deref(), Some("prefill"));
        assert_eq!(member.field_count, Some(2));
        assert_eq!(member.table_count, Some(2));
        assert_eq!(member.caliber.as_deref(), Some("会员编号"));
        let conflict = by_name("create_time");
        assert_eq!(conflict.status.as_deref(), Some("conflict"));
        assert_eq!(conflict.meanings, Some(2));
        let forms = conflict.meaning_forms.expect("meaning forms");
        assert_eq!(forms.len(), 2);
        assert!(forms
            .iter()
            .all(|form| form.fields == 1 && !form.forms.is_empty()));
        let none = by_name("note");
        assert_eq!(none.status.as_deref(), Some("none"));
        let summary = index.summary("ready", "", "root", Some("doris".to_string()), false, None);
        let facets = summary.group_facets.expect("group facets");
        assert_eq!(facets.all_groups, 3);
        assert_eq!(facets.all_fields, 5);
        assert_eq!(facets.conflict_groups, 1);
        assert_eq!(facets.conflict_fields, 2);
        assert_eq!(facets.prefill_groups, 1);
        assert_eq!(facets.prefill_fields, 2);
        assert_eq!(facets.confirmed_groups, 0);
        assert_eq!(facets.suggest_groups, 0);
        assert_eq!(facets.none_groups, 1);
        let search = index.page("groups", "会员编号", "", 0, 50, view_context());
        assert_eq!(search.matched, 1);
        let by_comment = index.page("groups", "note", "", 0, 50, view_context());
        assert_eq!(by_comment.matched, 1);
        assert_eq!(by_comment.rows[0].name.as_deref(), Some("note"));
        let second = index.page("groups", "", "", 2, 1, view_context());
        assert_eq!(second.rows.len(), 1);
        assert_eq!(second.rows.len(), 1);
    }

    #[test]
    fn ignored_groups_leave_pending_facets_and_can_be_clustered() {
        let mut doc = RegistryDocument::new();
        let mut push = |table: &str, column: &str, comment: Option<&str>| {
            doc.field_mappings.push(FieldMapping {
                field: ColumnRef {
                    table: table.to_string(),
                    column: column.to_string(),
                },
                concept_id: None,
                status: AssetStatus::Inferred,
                confidence: None,
                evidence: Vec::new(),
                draft: comment.map(|text| FieldDraftState {
                    state: "prefill".to_string(),
                    rule: "source_comment".to_string(),
                    comment: Some(text.to_string()),
                    prefill: true,
                    needs_translation: false,
                }),
                updated_at: None,
                updated_by: None,
            });
        };
        push("ods_member", "member_code", Some("会员编号"));
        push("dwd_order", "member_code", Some("会员编号"));
        push("ads_x", "pay_amount_30d", None);
        push("ads_y", "pay_amount_60d", None);
        push("dwd_z", "note", None);
        let mut ignored = BTreeSet::new();
        ignored.insert("member_code".to_string());
        ignored.insert("note".to_string());
        let index = RegistryIndex::build_with_ignored(Arc::new(doc), &ignored);
        let ignored_page = index.page("groups", "", "ignored", 0, 50, view_context());
        assert_eq!(ignored_page.matched, 2);
        let names: HashSet<&str> = ignored_page
            .rows
            .iter()
            .filter_map(|row| row.name.as_deref())
            .collect();
        assert!(names.contains("member_code"));
        assert!(names.contains("note"));
        let none_page = index.page("groups", "", "none", 0, 50, view_context());
        assert_eq!(none_page.matched, 2);
        let summary = index.summary("ready", "", "root", None, false, None);
        let facets = summary.group_facets.expect("facets");
        assert_eq!(facets.ignored_groups, 2);
        assert_eq!(facets.ignored_fields, 3);
        assert_eq!(facets.prefill_groups, 0);
        assert_eq!(facets.none_groups, 2);
        assert_eq!(summary.ignored_groups, 2);
        assert_eq!(summary.ignored_fields, 3);
        assert_eq!(summary.pending, 2);
        assert_eq!(
            index.facet_group_names("ignored"),
            vec!["member_code".to_string(), "note".to_string()]
        );
        let clusters = index.similar_clusters("none");
        assert_eq!(clusters.len(), 1);
        assert_eq!(clusters[0].key, "payamountd");
        assert_eq!(clusters[0].groups.len(), 2);
        assert!(index.similar_clusters("ignored").is_empty());
    }

    #[test]
    fn similar_references_collect_meaning_from_sibling_groups() {
        let mut doc = RegistryDocument::new();
        doc.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "ads_a".to_string(),
                column: "pay_amount_30d".to_string(),
            },
            concept_id: None,
            status: AssetStatus::Inferred,
            confidence: None,
            evidence: Vec::new(),
            draft: Some(FieldDraftState {
                state: "prefill".to_string(),
                rule: "source_comment".to_string(),
                comment: Some("近30天支付金额".to_string()),
                prefill: true,
                needs_translation: false,
            }),
            updated_at: None,
            updated_by: None,
        });
        doc.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "ads_b".to_string(),
                column: "pay_amount_60d".to_string(),
            },
            concept_id: None,
            status: AssetStatus::Inferred,
            confidence: None,
            evidence: Vec::new(),
            draft: None,
            updated_at: None,
            updated_by: None,
        });
        doc.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "ads_c".to_string(),
                column: "pay_amount_365d".to_string(),
            },
            concept_id: Some("c_pay".to_string()),
            status: AssetStatus::Confirmed,
            confidence: None,
            evidence: vec![Evidence {
                kind: "manual_confirmation".to_string(),
                summary: "近一年支付金额".to_string(),
                source: Some("manual".to_string()),
                score: None,
                data_verified: false,
            }],
            draft: None,
            updated_at: None,
            updated_by: None,
        });
        let index = RegistryIndex::build(Arc::new(doc));
        let refs = index.similar_references("pay_amount_60d");
        assert_eq!(refs.len(), 2);
        assert_eq!(refs[0].name, "pay_amount_365d");
        assert_eq!(refs[0].status, "confirmed");
        assert_eq!(refs[0].meaning, "近一年支付金额");
        assert_eq!(refs[1].name, "pay_amount_30d");
        assert_eq!(refs[1].meaning, "近30天支付金额");
        assert!(index.similar_references("note").is_empty());
        assert!(index.similar_references("id").is_empty());
    }
}
