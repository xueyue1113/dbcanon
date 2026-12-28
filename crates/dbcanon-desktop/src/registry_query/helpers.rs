use std::collections::{HashMap, HashSet};

use dbcanon_export::registry::RegistryDocument;
use dbcanon_types::{AssetStatus, Concept, FieldMapping, Issue, Metric};

const ACTIONABLE_KINDS: &[&str] = &["metric_conflict", "same_comment_different_data"];
const GOV_KINDS: &[&str] = &[
    "metric_conflict",
    "same_comment_different_data",
    "same_name_different_meaning",
];
use super::types::*;

pub(super) fn column_index(registry: &RegistryDocument) -> HashMap<String, Vec<usize>> {
    let mut index: HashMap<String, Vec<usize>> = HashMap::new();
    for (position, mapping) in registry.field_mappings.iter().enumerate() {
        index
            .entry(mapping.field.column.trim().to_string())
            .or_default()
            .push(position);
    }
    index
}

pub(super) fn status_str(status: AssetStatus) -> &'static str {
    match status {
        AssetStatus::Confirmed => "Confirmed",
        AssetStatus::Inferred => "Inferred",
        AssetStatus::Conflict => "Conflict",
        AssetStatus::Pending => "Pending",
    }
}

pub(super) fn is_resolved(status: AssetStatus) -> bool {
    matches!(status, AssetStatus::Confirmed)
}

pub(super) fn name_skeleton(name: &str) -> String {
    name.chars()
        .filter(|ch| !ch.is_ascii_digit() && *ch != '_' && *ch != '-' && *ch != ' ' && *ch != '.')
        .flat_map(|ch| ch.to_lowercase())
        .collect()
}

pub(super) fn reference_rank(status: &str) -> u8 {
    match status {
        "confirmed" => 0,
        "prefill" => 1,
        "suggest" => 2,
        _ => 3,
    }
}

pub(super) fn meaning_for_members(members: &[&FieldMapping]) -> String {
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

pub(super) fn kind_text(kind: &str, zh: bool) -> String {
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

pub(super) fn severity_text(severity: &str, zh: bool) -> String {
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

pub(super) fn severity_rank(severity: &str) -> i64 {
    match severity.trim().to_lowercase().as_str() {
        "critical" => 4,
        "high" => 3,
        "medium" | "warn" => 2,
        "low" => 1,
        "info" => 0,
        _ => 0,
    }
}

pub(super) fn sev_mute(severity: &str) -> bool {
    let key = severity.trim().to_lowercase();
    key == "low" || key == "info"
}

pub(super) fn token_text(issue: &Issue) -> String {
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

pub(super) fn chars_len(value: &str) -> usize {
    value.chars().count()
}

pub(super) fn parse_stated_number(value: &str) -> Option<usize> {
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

pub(super) fn stated_table_count(issue: &Issue) -> usize {
    for entry in &issue.evidence {
        if let Some(value) = parse_stated_number(&entry.summary) {
            if value > 0 && value < 10000 {
                return value;
            }
        }
    }
    0
}

pub(super) struct MappingProj {
    pub(super) table: String,
    pub(super) column: String,
    pub(super) concept_id: Option<String>,
}

pub(super) fn names_l(tokens: &str, label_l: &str, ident_l: &str) -> bool {
    (chars_len(label_l) >= 2 && tokens.contains(label_l))
        || (chars_len(ident_l) >= 2 && tokens.contains(ident_l))
}

pub(super) fn metric_for_pre<'a>(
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

pub(super) fn concept_for_pre<'a>(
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

pub(super) fn scope_count_from(tokens: &str, stated: usize, ml: &[MappingProj]) -> usize {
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

pub(super) fn source_token(issue: &Issue) -> String {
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

pub(super) fn name_parts(value: &str) -> Vec<String> {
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

pub(super) fn issue_tables_from<'a>(tokens: &str, ml: &'a [MappingProj]) -> Vec<&'a str> {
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

pub(super) fn concept_from_tables_from(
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

pub(super) fn compose_heading(
    subject: &str,
    table: &str,
    count: usize,
    kind: &str,
    zh: bool,
) -> String {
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

pub(super) fn suggestion_note(issue: &Issue, zh: bool) -> String {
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

pub(super) fn first_meaningful_evidence(issue: &Issue) -> String {
    issue
        .evidence
        .iter()
        .find(|entry| !entry.summary.trim().is_empty())
        .map(|entry| entry.summary.trim().to_string())
        .unwrap_or_else(|| "证据没有文字摘要".to_string())
}

pub(super) fn collect_sources(issue: &Issue) -> usize {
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

pub(super) fn sql_from_evidence(issue: &Issue) -> Option<String> {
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

pub(super) fn build_issue_facts(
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

pub(super) fn scope_label(scope: usize, zh: bool) -> String {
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

pub(super) fn deferred_set(deferred: &[String]) -> HashSet<String> {
    deferred.iter().cloned().collect()
}

pub(super) fn is_deferred(set: &HashSet<String>, kind: &str, key: &str) -> bool {
    set.contains(&format!("{kind}:{key}"))
}

pub(super) fn mapping_key(mapping: &FieldMapping) -> String {
    format!("{}.{}", mapping.field.table, mapping.field.column)
}

pub(super) fn matches_term(term: &str, values: &[&str]) -> bool {
    let needle = term.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    values
        .iter()
        .any(|value| value.to_lowercase().contains(&needle))
}

pub(super) fn option_str(value: Option<&String>) -> &str {
    value.map(|inner| inner.as_str()).unwrap_or("")
}

pub(super) fn capture_field_name(summary: &str) -> Option<String> {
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

pub(super) fn source_comment(mapping: &FieldMapping) -> String {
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

pub(super) fn source_comment_wording(mapping: &FieldMapping) -> String {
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

pub(super) fn group_comment(mapping: &FieldMapping) -> String {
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

pub(super) fn group_status(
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

pub(super) fn count_concept_groups(mappings: &[FieldMapping]) -> usize {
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
