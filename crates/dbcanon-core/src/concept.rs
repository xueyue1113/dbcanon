use std::collections::{HashMap, HashSet};

use dbcanon_types::{
    AssetStatus, Catalog, ColumnProfile, ColumnRef, Concept, DbCanonError, Evidence, FieldMapping,
    Issue, Metric, TableProfile,
};
use serde::{Deserialize, Serialize};

use crate::semantics::{
    classify_comment, compatible, field_class, is_verified_translation_pair, SemanticClass,
};

const GENERIC_WORDS: [&str; 11] = [
    "金额",
    "状态",
    "类型",
    "备注",
    "创建",
    "更新",
    "时间",
    "名称",
    "日期",
    "创建时间",
    "更新时间",
];
const STRUCTURAL_WORDS: [&str; 1] = ["编号"];

const ALIAS_LIMIT: usize = 16;

pub const CONFIDENCE_DATA_MATCHED: f32 = 0.8;
pub const CONFIDENCE_DATA_UNKNOWN: f32 = 0.5;
pub const CONFIDENCE_CONFLICT: f32 = 0.2;
pub const CONFIDENCE_GENERIC_ONLY: f32 = 0.1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Annotation {
    pub comment: Option<String>,
    pub aliases: Vec<String>,
}

pub type AnnotationMap = HashMap<(String, String), Annotation>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ConceptAnalysisReport {
    pub concepts: Vec<Concept>,
    pub field_mappings: Vec<FieldMapping>,
    pub issues: Vec<Issue>,
    #[serde(default)]
    pub metrics: Vec<Metric>,
    pub uncovered: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManualConfirmation {
    pub field: ColumnRef,
    pub concept_id: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DataVerdict {
    Compatible,
    Unknown,
    Conflict,
}

struct FieldFacts {
    field: ColumnRef,
    comment: Option<String>,
    normalized_comment: Option<String>,
    words: Vec<String>,
    eligible: bool,
    class: SemanticClass,
    aliases: Vec<String>,
    profile: Option<ColumnProfile>,
}

pub fn analyze_concepts(
    catalog: &Catalog,
    profiles: &[TableProfile],
    annotations: &AnnotationMap,
) -> ConceptAnalysisReport {
    let mut report = ConceptAnalysisReport::default();
    report.notes.push(
        "通用注释(金额/状态/类型/备注/创建/更新/时间/名称/日期)已降权, 不单独触发自动合并"
            .to_string(),
    );
    report.notes.push(
        "合并受语义类约束: 人/日期/编码/金额/数量/状态/组织/地点等不同语义类不并入同一概念"
            .to_string(),
    );
    report
        .notes
        .push("只有文字证据时映射保持待确认, 不自动确认".to_string());
    report
        .notes
        .push("数据特征缺失时标记未知, 不视为已验证".to_string());
    report.notes.push(
        "注释相同但数据特征明显冲突的字段生成 same_comment_different_data 问题且不合并".to_string(),
    );

    let mut profile_by_table: HashMap<&str, &TableProfile> = HashMap::new();
    for p in profiles {
        profile_by_table.insert(p.table.as_str(), p);
    }

    let mut facts: Vec<FieldFacts> = Vec::new();
    for table in &catalog.tables {
        match profile_by_table.get(table.name.as_str()) {
            None => report
                .uncovered
                .push(format!("profile_missing:{}", table.name)),
            Some(p) => {
                if let Some(reason) = &p.unavailable_reason {
                    report
                        .uncovered
                        .push(format!("profile_unavailable:{}:{}", table.name, reason));
                }
            }
        }
        for col in &table.columns {
            let key = (table.name.clone(), col.name.clone());
            let mut comment = col.comment.clone();
            let mut aliases: Vec<String> = Vec::new();
            if let Some(a) = annotations.get(&key) {
                if a.comment.is_some() {
                    comment = a.comment.clone();
                }
                aliases.extend(a.aliases.iter().cloned());
            }
            let normalized_comment = comment.as_ref().map(|c| normalize_comment(c));
            let words = words_of_name(&col.name);
            let comment_eligible = normalized_comment
                .as_ref()
                .map(|c| !c.is_empty() && !is_generic_comment(c))
                .unwrap_or(false);
            let word_eligible = has_entity_word(&words);
            let profile = profile_by_table
                .get(table.name.as_str())
                .and_then(|p| p.columns.iter().find(|c| c.column == col.name).cloned());
            if !comment_eligible && !word_eligible {
                report
                    .uncovered
                    .push(format!("no_text_evidence:{}.{}", table.name, col.name));
            }
            let class = field_class(comment.as_deref(), &col.name);
            facts.push(FieldFacts {
                field: ColumnRef {
                    table: table.name.clone(),
                    column: col.name.clone(),
                },
                comment,
                normalized_comment,
                words,
                eligible: comment_eligible || word_eligible,
                class,
                aliases,
                profile,
            });
        }
    }

    let n = facts.len();
    let mut parent: Vec<usize> = (0..n).collect();
    let mut key_groups: HashMap<(String, SemanticClass), usize> = HashMap::new();
    let mut comment_groups: HashMap<(String, SemanticClass), usize> = HashMap::new();
    for (i, fact) in facts.iter().enumerate() {
        if !fact.eligible {
            continue;
        }
        if has_entity_word(&fact.words) {
            let key = (group_key(&fact.words), fact.class);
            let entry = key_groups.entry(key).or_insert(i);
            union(&mut parent, i, *entry);
        }
        if let Some(c) = fact.normalized_comment.clone() {
            if !c.is_empty() && !is_generic_comment(&c) {
                let entry = comment_groups.entry((c, fact.class)).or_insert(i);
                union(&mut parent, i, *entry);
            }
        }
    }

    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, fact) in facts.iter().enumerate() {
        if !fact.eligible {
            continue;
        }
        groups.entry(find(&parent, i)).or_default().push(i);
    }

    let mut conflict_pairs: Vec<(usize, usize, String)> = Vec::new();
    let mut by_comment: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, fact) in facts.iter().enumerate() {
        if let Some(c) = fact.normalized_comment.as_deref() {
            if !c.is_empty() {
                by_comment.entry(c).or_default().push(i);
            }
        }
    }
    for idxs in by_comment.values() {
        collect_group_conflicts(&facts, idxs, true, &mut conflict_pairs);
    }
    for idxs in groups.values() {
        collect_group_conflicts(&facts, idxs, false, &mut conflict_pairs);
    }

    let mut conflicted: Vec<bool> = vec![false; n];
    for (index, (a, b, detail)) in conflict_pairs.iter().enumerate() {
        conflicted[*a] = true;
        conflicted[*b] = true;
        report.issues.push(Issue {
            id: format!("issue_same_comment_different_data_{}", index + 1),
            kind: "same_comment_different_data".to_string(),
            severity: "high".to_string(),
            evidence: vec![Evidence {
                kind: "data_features".to_string(),
                summary: format!(
                    "{} 与 {}: {}",
                    field_label(&facts[*a].field),
                    field_label(&facts[*b].field),
                    detail
                ),
                source: None,
                score: Some(CONFIDENCE_CONFLICT),
                data_verified: true,
            }],
            status: AssetStatus::Conflict,
            source: Some("concept_analysis".to_string()),
        });
    }

    let mut group_ids: Vec<Option<String>> = vec![None; n];
    let mut used_concept_ids: HashSet<String> = HashSet::new();
    let root_order: Vec<usize> = {
        let mut roots: Vec<usize> = groups.keys().copied().collect();
        roots.sort();
        roots
    };
    for root in root_order {
        let idxs = &groups[&root];
        let members: Vec<usize> = idxs.iter().copied().filter(|i| !conflicted[*i]).collect();
        let group_has_conflict = members.len() != idxs.len();
        if members.is_empty() {
            continue;
        }
        let canonical = canonical_name(&facts, &members);
        let mut group_words: Vec<String> = Vec::new();
        for i in &members {
            for w in &facts[*i].words {
                if !group_words.contains(w) {
                    group_words.push(w.clone());
                }
            }
        }
        let concept_id = unique_concept_id(&canonical, &group_words, &mut used_concept_ids);
        let concept_class = classify_comment(&canonical);
        let mut aliases: Vec<String> = Vec::new();
        for i in &members {
            if let Some(c) = &facts[*i].comment {
                if !aliases.contains(c) && c != &canonical && alias_allowed(concept_class, c) {
                    aliases.push(c.clone());
                }
            }
            for a in &facts[*i].aliases {
                if !aliases.contains(a) && a != &canonical && alias_allowed(concept_class, a) {
                    aliases.push(a.clone());
                }
            }
        }
        aliases.truncate(ALIAS_LIMIT);
        let all_matched = members.iter().all(|i| facts[*i].profile.is_some());
        let (concept_status, confidence) = if group_has_conflict {
            (AssetStatus::Conflict, CONFIDENCE_CONFLICT)
        } else if all_matched {
            (AssetStatus::Inferred, CONFIDENCE_DATA_MATCHED)
        } else {
            (AssetStatus::Inferred, CONFIDENCE_DATA_UNKNOWN)
        };
        report.concepts.push(Concept {
            id: concept_id.clone(),
            name: canonical,
            kind: "concept".to_string(),
            entity: None,
            definition: None,
            aliases,
            status: concept_status,
            confidence: Some(confidence),
        });
        for i in &members {
            group_ids[*i] = Some(concept_id.clone());
        }
    }

    for i in 0..n {
        let f = &facts[i];
        let mut evidence: Vec<Evidence> = Vec::new();
        if !f.words.is_empty() {
            evidence.push(Evidence {
                kind: "name_tokens".to_string(),
                summary: f.words.join("|"),
                source: Some(format!("{}.{}", f.field.table, f.field.column)),
                score: Some(0.6),
                data_verified: false,
            });
        }
        if let Some(c) = f.normalized_comment.clone() {
            if !c.is_empty() {
                evidence.push(Evidence {
                    kind: "comment".to_string(),
                    summary: c,
                    source: Some(format!("{}.{}", f.field.table, f.field.column)),
                    score: Some(0.6),
                    data_verified: false,
                });
            }
        }
        let (mapping_status, mapping_confidence) = if conflicted[i] {
            evidence.push(Evidence {
                kind: "data_features".to_string(),
                summary: "数据特征冲突, 未合并".to_string(),
                source: None,
                score: Some(CONFIDENCE_CONFLICT),
                data_verified: true,
            });
            (AssetStatus::Conflict, Some(CONFIDENCE_CONFLICT))
        } else if group_ids[i].is_some() {
            let has_profile = f.profile.is_some();
            evidence.push(data_evidence(f.profile.as_ref(), has_profile));
            let conf = if has_profile {
                CONFIDENCE_DATA_MATCHED
            } else {
                CONFIDENCE_DATA_UNKNOWN
            };
            (AssetStatus::Inferred, Some(conf))
        } else if f
            .normalized_comment
            .as_ref()
            .map(|c| is_generic_comment(c))
            .unwrap_or(false)
        {
            evidence.push(Evidence {
                kind: "generic_comment".to_string(),
                summary: format!(
                    "通用注释已降权: {}",
                    f.normalized_comment.clone().unwrap_or_default()
                ),
                source: None,
                score: Some(CONFIDENCE_GENERIC_ONLY),
                data_verified: false,
            });
            (AssetStatus::Pending, Some(CONFIDENCE_GENERIC_ONLY))
        } else {
            (AssetStatus::Pending, None)
        };
        report.field_mappings.push(FieldMapping {
            field: f.field.clone(),
            concept_id: group_ids[i].clone(),
            status: mapping_status,
            confidence: mapping_confidence,
            evidence,
            draft: None,
            updated_at: None,
            updated_by: None,
        });
    }

    let mut same_name_issue_count = 0usize;
    let mut same_name_groups: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, fact) in facts.iter().enumerate() {
        same_name_groups
            .entry(fact.field.column.as_str())
            .or_default()
            .push(i);
    }
    let mut group_names: Vec<&str> = same_name_groups.keys().copied().collect();
    group_names.sort();
    for name in group_names {
        let idxs = &same_name_groups[name];
        if idxs.len() < 2 {
            continue;
        }
        let comments: Vec<String> = idxs
            .iter()
            .map(|i| {
                facts[*i]
                    .comment
                    .clone()
                    .unwrap_or_else(|| facts[*i].normalized_comment.clone().unwrap_or_default())
            })
            .collect();
        let meanings: Vec<(String, Vec<usize>)> = merged_meaning_groups(name, &comments)
            .into_iter()
            .map(|group| {
                (
                    group.key,
                    group
                        .indices
                        .iter()
                        .map(|p| idxs[*p])
                        .collect::<Vec<usize>>(),
                )
            })
            .collect();
        if meanings.len() < 2 {
            continue;
        }
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        for left in 0..meanings.len() {
            for right in (left + 1)..meanings.len() {
                for ia in &meanings[left].1 {
                    for ib in &meanings[right].1 {
                        if group_ids[*ia].is_some() && group_ids[*ia] == group_ids[*ib] {
                            continue;
                        }
                        pairs.push((*ia, *ib));
                    }
                }
            }
        }
        if pairs.is_empty() {
            continue;
        }
        let mut field_count = 0usize;
        let mut tables: HashSet<&str> = HashSet::new();
        for (_, members) in &meanings {
            field_count += members.len();
            for i in members {
                tables.insert(facts[*i].field.table.as_str());
            }
        }
        let mut evidence: Vec<Evidence> = Vec::new();
        evidence.push(Evidence {
            kind: "summary".to_string(),
            summary: format!(
                "字段名 {}：{} 个字段、{} 个表、{} 种含义、{} 个字段对",
                name,
                field_count,
                tables.len(),
                meanings.len(),
                pairs.len()
            ),
            source: None,
            score: Some(0.6),
            data_verified: false,
        });
        for (_, members) in &meanings {
            let sample = field_label(&facts[members[0]].field);
            let mut raws: Vec<String> = Vec::new();
            let mut seen_forms: Vec<&str> = Vec::new();
            for i in members {
                let form = facts[*i].normalized_comment.as_deref().unwrap_or("");
                if seen_forms.contains(&form) {
                    continue;
                }
                seen_forms.push(form);
                raws.push(
                    facts[*i]
                        .comment
                        .clone()
                        .unwrap_or_else(|| form.to_string()),
                );
            }
            let raw = raws.join("」/「");
            evidence.push(Evidence {
                kind: "comment".to_string(),
                summary: format!("含义「{}」：{} 个字段（如 {}）", raw, members.len(), sample),
                source: Some(sample),
                score: Some(0.6),
                data_verified: false,
            });
        }
        for (ia, ib) in &pairs {
            let left = field_label(&facts[*ia].field);
            let right = field_label(&facts[*ib].field);
            let left_comment = facts[*ia].comment.clone().unwrap_or_default();
            let right_comment = facts[*ib].comment.clone().unwrap_or_default();
            evidence.push(Evidence {
                kind: "field_pair".to_string(),
                summary: format!(
                    "{}（{}）↔ {}（{}）",
                    left, left_comment, right, right_comment
                ),
                source: Some(left),
                score: Some(0.5),
                data_verified: false,
            });
        }
        same_name_issue_count += 1;
        report.issues.push(Issue {
            id: format!(
                "issue_same_name_different_meaning_{}",
                same_name_issue_count
            ),
            kind: "same_name_different_meaning".to_string(),
            severity: "medium".to_string(),
            evidence,
            status: AssetStatus::Pending,
            source: Some("concept_analysis".to_string()),
        });
    }

    report
}

pub fn apply_manual_confirmations(
    report: &mut ConceptAnalysisReport,
    confirmations: &[ManualConfirmation],
) -> Vec<String> {
    let mut applied = Vec::new();
    for c in confirmations {
        let mut found = false;
        for m in report.field_mappings.iter_mut() {
            if m.field == c.field {
                m.status = AssetStatus::Confirmed;
                m.concept_id = Some(c.concept_id.clone());
                m.confidence = None;
                m.evidence.push(Evidence {
                    kind: "manual_confirmation".to_string(),
                    summary: c.note.clone().unwrap_or_else(|| "人工确认".to_string()),
                    source: Some("manual".to_string()),
                    score: None,
                    data_verified: false,
                });
                found = true;
            }
        }
        for concept in report.concepts.iter_mut() {
            if concept.id == c.concept_id {
                concept.status = AssetStatus::Confirmed;
                concept.confidence = None;
            }
        }
        if found {
            applied.push(format!("confirmed:{}:{}", c.field.table, c.field.column));
        } else {
            applied.push(format!(
                "field_not_found:{}:{}",
                c.field.table, c.field.column
            ));
        }
    }
    applied
}

pub fn apply_manual_confirmations_atomic(
    report: &mut ConceptAnalysisReport,
    confirmations: &[ManualConfirmation],
) -> Result<Vec<String>, DbCanonError> {
    if confirmations.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "no confirmations given".to_string(),
        ));
    }
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut missing: Vec<String> = Vec::new();
    let mut unknown_concept: Vec<String> = Vec::new();
    for confirmation in confirmations {
        let table = confirmation.field.table.trim();
        let column = confirmation.field.column.trim();
        if table.is_empty() || column.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "confirmation field is empty".to_string(),
            ));
        }
        if confirmation.concept_id.trim().is_empty() {
            return Err(DbCanonError::InvalidInput(format!(
                "confirmation concept id is empty for {}.{}",
                table, column
            )));
        }
        if !seen.insert((table.to_string(), column.to_string())) {
            return Err(DbCanonError::InvalidInput(format!(
                "duplicate confirmation for {}.{}",
                table, column
            )));
        }
        if !report
            .field_mappings
            .iter()
            .any(|mapping| mapping.field.table == table && mapping.field.column == column)
        {
            missing.push(format!("{}.{}", table, column));
        }
        if !report
            .concepts
            .iter()
            .any(|concept| concept.id == confirmation.concept_id.trim())
        {
            unknown_concept.push(confirmation.concept_id.trim().to_string());
        }
    }
    if !missing.is_empty() {
        return Err(DbCanonError::InvalidInput(format!(
            "field mapping not found: {}",
            missing.join(", ")
        )));
    }
    if !unknown_concept.is_empty() {
        unknown_concept.sort();
        unknown_concept.dedup();
        return Err(DbCanonError::InvalidInput(format!(
            "concept not found: {}",
            unknown_concept.join(", ")
        )));
    }
    Ok(apply_manual_confirmations(report, confirmations))
}

pub fn merge_preserving_confirmed(
    report: &mut ConceptAnalysisReport,
    previous: &ConceptAnalysisReport,
) -> Vec<String> {
    let mut merged = Vec::new();
    for prev in &previous.field_mappings {
        if prev.status != AssetStatus::Confirmed {
            continue;
        }
        let mut found = false;
        for m in report.field_mappings.iter_mut() {
            if m.field == prev.field {
                found = true;
                let was_confirmed = m.status == AssetStatus::Confirmed;
                m.status = AssetStatus::Confirmed;
                m.concept_id = prev.concept_id.clone();
                m.confidence = None;
                for ev in &prev.evidence {
                    if ev.kind == "manual_confirmation"
                        && !m.evidence.iter().any(|existing| {
                            existing.kind == ev.kind && existing.summary == ev.summary
                        })
                    {
                        m.evidence.push(ev.clone());
                    }
                }
                if !m.evidence.iter().any(|existing| {
                    existing.kind == "manual_confirmation" && existing.summary.contains("二次扫描")
                }) {
                    m.evidence.push(Evidence {
                        kind: "manual_confirmation".to_string(),
                        summary: "二次扫描保留人工确认结果".to_string(),
                        source: Some("manual".to_string()),
                        score: None,
                        data_verified: false,
                    });
                }
                if !was_confirmed {
                    merged.push(format!(
                        "preserved:{}:{}",
                        prev.field.table, prev.field.column
                    ));
                }
            }
        }
        if !found {
            merged.push(format!(
                "field_gone:{}:{}",
                prev.field.table, prev.field.column
            ));
        }
    }
    let referenced_concepts: HashSet<String> = report
        .field_mappings
        .iter()
        .filter(|mapping| mapping.status == AssetStatus::Confirmed)
        .filter_map(|mapping| mapping.concept_id.clone())
        .collect();
    for prev in &previous.concepts {
        if prev.status != AssetStatus::Confirmed {
            continue;
        }
        if let Some(concept) = report.concepts.iter_mut().find(|c| c.id == prev.id) {
            concept.status = AssetStatus::Confirmed;
            concept.confidence = None;
            if prev.definition.is_some() {
                concept.definition = prev.definition.clone();
            }
            if prev.entity.is_some() && concept.entity.is_none() {
                concept.entity = prev.entity.clone();
            }
            for alias in &prev.aliases {
                if !concept.aliases.contains(alias) && alias != &concept.name {
                    concept.aliases.push(alias.clone());
                }
            }
        } else if referenced_concepts.contains(&prev.id) {
            report.concepts.push(prev.clone());
        }
    }
    merged
}

fn union(parent: &mut [usize], a: usize, b: usize) {
    let ra = find(parent, a);
    let rb = find(parent, b);
    if ra != rb {
        parent[ra] = rb;
    }
}

fn find(parent: &[usize], mut x: usize) -> usize {
    while parent[x] != x {
        x = parent[x];
    }
    x
}

fn unique_concept_id(canonical: &str, words: &[String], used: &mut HashSet<String>) -> String {
    let base = format!("concept_{}", canonical);
    if used.insert(base.clone()) {
        return base;
    }
    let mut suffix_words: Vec<&str> = words.iter().map(|s| s.as_str()).collect();
    suffix_words.sort();
    let suffix = suffix_words.join("_");
    let mut candidate = format!("{}_{}", base, suffix);
    let mut sequence = 2usize;
    while !used.insert(candidate.clone()) {
        candidate = format!("{}_{}_{}", base, suffix, sequence);
        sequence += 1;
    }
    candidate
}

fn split_name(name: &str) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut prev_lower = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            let upper = ch.is_ascii_uppercase();
            if !cur.is_empty() && upper && prev_lower {
                tokens.push(std::mem::take(&mut cur).to_ascii_lowercase());
            }
            cur.push(ch);
            prev_lower = ch.is_ascii_lowercase();
        } else if !cur.is_empty() {
            tokens.push(std::mem::take(&mut cur).to_ascii_lowercase());
            prev_lower = false;
        }
    }
    if !cur.is_empty() {
        tokens.push(cur.to_ascii_lowercase());
    }
    tokens
}

fn word_of(token: &str) -> Option<&'static str> {
    match token {
        "cust" | "customer" | "kh" | "client" | "kehu" | "user" | "usr" | "yh" => Some("客户"),
        "amt" | "amount" | "je" | "money" | "fee" | "price" | "total" => Some("金额"),
        "no" | "num" | "number" | "id" | "code" | "bh" | "sn" | "seq" | "xh" | "bianhao"
        | "key" => Some("编号"),
        "name" | "mc" | "mingcheng" | "title" | "label" => Some("名称"),
        "status" | "state" | "flag" | "zt" | "zhuangtai" => Some("状态"),
        "type" | "typ" | "category" | "kind" | "lx" | "leixing" => Some("类型"),
        "remark" | "note" | "memo" | "comment" | "bz" | "beizhu" | "desc" | "description" => {
            Some("备注")
        }
        "created" | "create" | "ctime" | "cjsj" => Some("创建"),
        "updated" | "update" | "utime" | "gxsj" => Some("更新"),
        "time" | "date" | "dt" | "ts" | "timestamp" | "sj" | "rq" | "at" | "day" => Some("时间"),
        _ => None,
    }
}

fn words_of_name(name: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for token in split_name(name) {
        let w = word_of(&token).map(|s| s.to_string()).unwrap_or(token);
        if !words.contains(&w) {
            words.push(w);
        }
    }
    words
}

const GENERIC_IDENTIFIER_NAMES: [&str; 3] = ["id", "pk", "主键"];

const GENERIC_IDENTIFIER_COMMENTS: [&str; 11] = [
    "主键",
    "主键id",
    "自增id",
    "id",
    "自增id唯一标识",
    "明细id",
    "明细表自增id",
    "记录id",
    "反馈唯一id",
    "唯一主键uuid",
    "计划结果表主键id",
];

fn is_generic_identifier_name(name: &str) -> bool {
    let normalized = normalize_comment(name);
    GENERIC_IDENTIFIER_NAMES
        .iter()
        .any(|candidate| normalize_comment(candidate) == normalized)
}

fn is_generic_identifier_comment(normalized: &str) -> bool {
    GENERIC_IDENTIFIER_COMMENTS.contains(&normalized)
}

pub struct MergedMeaning {
    pub key: String,
    pub forms: Vec<String>,
    pub indices: Vec<usize>,
}

pub fn merged_meaning_groups(name: &str, comments: &[String]) -> Vec<MergedMeaning> {
    let mut order: Vec<String> = Vec::new();
    let mut buckets: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, comment) in comments.iter().enumerate() {
        let normalized = normalize_comment(comment);
        if normalized.is_empty() || is_generic_comment(&normalized) {
            continue;
        }
        if !buckets.contains_key(&normalized) {
            order.push(normalized.clone());
        }
        buckets.entry(normalized).or_default().push(index);
    }
    let meanings: Vec<(String, Vec<usize>)> = order
        .into_iter()
        .map(|key| {
            let indices = buckets.remove(&key).unwrap_or_default();
            (key, indices)
        })
        .collect();
    merge_meanings(name, meanings)
        .into_iter()
        .map(|(key, indices)| {
            let mut forms: Vec<String> = Vec::new();
            for i in &indices {
                let raw = comments[*i].clone();
                if !forms.contains(&raw) {
                    forms.push(raw);
                }
            }
            MergedMeaning {
                key,
                forms,
                indices,
            }
        })
        .collect()
}

pub fn merge_meanings(
    name: &str,
    meanings: Vec<(String, Vec<usize>)>,
) -> Vec<(String, Vec<usize>)> {
    let count = meanings.len();
    let mut parent: Vec<usize> = (0..count).collect();
    let generic_identifier = is_generic_identifier_name(name);
    for left in 0..count {
        for right in (left + 1)..count {
            let same_identifier = generic_identifier
                && is_generic_identifier_comment(&meanings[left].0)
                && is_generic_identifier_comment(&meanings[right].0);
            if same_identifier
                || is_verified_translation_pair(&meanings[left].0, &meanings[right].0)
            {
                union(&mut parent, left, right);
            }
        }
    }
    let mut merged: Vec<(String, Vec<usize>)> = Vec::new();
    let mut root_slot: HashMap<usize, usize> = HashMap::new();
    for (index, (key, members)) in meanings.into_iter().enumerate() {
        let root = find(&parent, index);
        match root_slot.get(&root) {
            Some(slot) => merged[*slot].1.extend(members),
            None => {
                root_slot.insert(root, merged.len());
                merged.push((key, members));
            }
        }
    }
    merged
}

fn normalize_comment(c: &str) -> String {
    c.chars()
        .filter(|ch| ch.is_alphanumeric())
        .map(|ch| {
            if ch.is_ascii_alphabetic() {
                ch.to_ascii_lowercase()
            } else {
                ch
            }
        })
        .collect()
}

fn is_generic_word(w: &str) -> bool {
    GENERIC_WORDS.contains(&w)
}

fn is_structural_word(w: &str) -> bool {
    STRUCTURAL_WORDS.contains(&w)
}

fn is_generic_comment(normalized: &str) -> bool {
    GENERIC_WORDS.contains(&normalized)
}

fn has_entity_word(words: &[String]) -> bool {
    words
        .iter()
        .any(|w| !is_generic_word(w) && !is_structural_word(w))
}

fn group_key(words: &[String]) -> String {
    let mut sorted: Vec<&str> = words.iter().map(|s| s.as_str()).collect();
    sorted.sort();
    sorted.join("|")
}

fn collect_group_conflicts(
    facts: &[FieldFacts],
    idxs: &[usize],
    same_comment_only: bool,
    out: &mut Vec<(usize, usize, String)>,
) {
    if idxs.len() < 2 {
        return;
    }
    for a in 0..idxs.len() {
        for b in (a + 1)..idxs.len() {
            let ia = idxs[a];
            let ib = idxs[b];
            if same_comment_only {
                let ca = facts[ia].normalized_comment.as_deref().unwrap_or("");
                let cb = facts[ib].normalized_comment.as_deref().unwrap_or("");
                if ca.is_empty() || ca != cb {
                    continue;
                }
            } else {
                let ca = facts[ia].normalized_comment.as_deref().unwrap_or("");
                let cb = facts[ib].normalized_comment.as_deref().unwrap_or("");
                if !ca.is_empty() && ca == cb {
                    continue;
                }
            }
            let (verdict, detail) = compare_profiles(&facts[ia].profile, &facts[ib].profile);
            if verdict == DataVerdict::Conflict {
                out.push((ia, ib, detail));
            }
        }
    }
}

fn canonical_name(facts: &[FieldFacts], members: &[usize]) -> String {
    let mut order: Vec<(&str, usize, String)> = Vec::new();
    for i in members {
        if let Some(nc) = facts[*i].normalized_comment.as_deref() {
            if nc.is_empty() || is_generic_comment(nc) {
                continue;
            }
            let raw = facts[*i].comment.clone().unwrap_or_default();
            if let Some(entry) = order.iter_mut().find(|(k, _, _)| *k == nc) {
                entry.1 += 1;
            } else {
                order.push((nc, 1, raw));
            }
        }
    }
    if let Some(best) = order.iter().max_by_key(|(_, count, _)| *count) {
        return best.2.clone();
    }
    let mut words: Vec<String> = Vec::new();
    for i in members {
        for w in &facts[*i].words {
            if !words.contains(w) {
                words.push(w.clone());
            }
        }
    }
    words.retain(|w| !is_generic_word(w) && !is_structural_word(w));
    if words.is_empty() {
        for i in members {
            for w in &facts[*i].words {
                if !words.contains(w) {
                    words.push(w.clone());
                }
            }
        }
    }
    words.join("")
}

fn alias_allowed(concept_class: SemanticClass, alias: &str) -> bool {
    compatible(concept_class, classify_comment(alias))
}

fn field_label(f: &ColumnRef) -> String {
    format!("{}.{}", f.table, f.column)
}

fn data_evidence(profile: Option<&ColumnProfile>, verified: bool) -> Evidence {
    let summary = match profile {
        None => "数据特征缺失, 标记未知".to_string(),
        Some(p) => {
            let distinct = p
                .distinct_count
                .map(|d| d.to_string())
                .unwrap_or_else(|| "未知".to_string());
            let null = p
                .null_ratio
                .map(|r| format!("{:.2}", r))
                .unwrap_or_else(|| "未知".to_string());
            let min = p.min_value.clone().unwrap_or_else(|| "未知".to_string());
            let max = p.max_value.clone().unwrap_or_else(|| "未知".to_string());
            format!(
                "distinct={} null_ratio={} min={} max={}",
                distinct, null, min, max
            )
        }
    };
    Evidence {
        kind: "data_features".to_string(),
        summary,
        source: None,
        score: None,
        data_verified: verified,
    }
}

fn compare_profiles(a: &Option<ColumnProfile>, b: &Option<ColumnProfile>) -> (DataVerdict, String) {
    let (pa, pb) = match (a, b) {
        (Some(x), Some(y)) => (x, y),
        _ => return (DataVerdict::Unknown, "数据特征缺失".to_string()),
    };
    let mut conflicts: Vec<String> = Vec::new();
    let mut comparable = 0usize;
    if let (Some(da), Some(db)) = (pa.distinct_count, pb.distinct_count) {
        comparable += 1;
        let lo = da.min(db).max(1);
        let hi = da.max(db);
        if hi >= lo.saturating_mul(10) {
            conflicts.push(format!("distinct {} vs {}", da, db));
        }
    }
    if let (Some(na), Some(nb)) = (pa.null_ratio, pb.null_ratio) {
        comparable += 1;
        if (na - nb).abs() > 0.3 {
            conflicts.push(format!("null_ratio {:.2} vs {:.2}", na, nb));
        }
    }
    if let (Some(ma), Some(mb)) = (pa.min_value.as_deref(), pb.min_value.as_deref()) {
        if let (Some(fa), Some(fb)) = (ma.parse::<f64>().ok(), mb.parse::<f64>().ok()) {
            comparable += 1;
            let maxa = pa
                .max_value
                .as_deref()
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(fa);
            let maxb = pb
                .max_value
                .as_deref()
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(fb);
            if maxa < fb || maxb < fa {
                conflicts.push(format!(
                    "范围[{} {}]与[{} {}]不相交",
                    ma,
                    pa.max_value.as_deref().unwrap_or(""),
                    mb,
                    pb.max_value.as_deref().unwrap_or("")
                ));
            }
        }
    }
    if !conflicts.is_empty() {
        (DataVerdict::Conflict, conflicts.join("; "))
    } else if comparable > 0 {
        (DataVerdict::Compatible, "数据特征相符".to_string())
    } else {
        (DataVerdict::Unknown, "数据特征不可比".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{ColumnMeta, TableMeta};

    fn col(name: &str, ty: &str, comment: &str) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: ty.to_string(),
            nullable: true,
            comment: Some(comment.to_string()),
            primary_key: false,
            unique: false,
            comment_source: None,
        }
    }

    fn profile(
        _table: &str,
        column: &str,
        distinct: u64,
        null_ratio: f64,
        min: &str,
        max: &str,
    ) -> ColumnProfile {
        ColumnProfile {
            column: column.to_string(),
            null_ratio: Some(null_ratio),
            distinct_count: Some(distinct),
            min_value: Some(min.to_string()),
            max_value: Some(max.to_string()),
            masked_common_values: Vec::new(),
            enum_values: Vec::new(),
        }
    }

    fn messy_catalog() -> Catalog {
        Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "customers".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        col("cust_id", "BIGINT", "客户编号"),
                        col("cust_name", "VARCHAR", "客户名称"),
                        col("status", "INT", "状态"),
                        col("created_at", "DATETIME", "创建时间"),
                    ],
                },
                TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        col("customer_no", "BIGINT", "客户ID"),
                        col("amount", "DECIMAL", "金额"),
                        col("status", "INT", "状态"),
                        col("created_at", "DATETIME", "创建时间"),
                    ],
                },
                TableMeta {
                    name: "order_refunds".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        col("kh_id", "BIGINT", "会员编号"),
                        col("amount", "DECIMAL", "金额"),
                        col("status", "INT", "状态"),
                        col("created_at", "DATETIME", "创建时间"),
                    ],
                },
                TableMeta {
                    name: "customer_snapshot".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        col("cust_id", "BIGINT", "客户编号"),
                        col("amount", "DECIMAL", "金额"),
                        col("remark", "VARCHAR", "备注"),
                    ],
                },
            ],
        }
    }

    fn messy_profiles() -> Vec<TableProfile> {
        vec![
            TableProfile {
                table: "customers".to_string(),
                columns: vec![profile("customers", "cust_id", 1000, 0.0, "1", "9999")],
                unavailable_reason: None,
            },
            TableProfile {
                table: "orders".to_string(),
                columns: vec![
                    profile("orders", "customer_no", 1000, 0.0, "1", "9999"),
                    profile("orders", "amount", 500, 0.0, "10.5", "98000.0"),
                ],
                unavailable_reason: None,
            },
            TableProfile {
                table: "order_refunds".to_string(),
                columns: vec![
                    profile("order_refunds", "kh_id", 1000, 0.0, "1", "9999"),
                    profile("order_refunds", "amount", 3, 0.9, "10.5", "980.0"),
                ],
                unavailable_reason: None,
            },
            TableProfile {
                table: "customer_snapshot".to_string(),
                columns: vec![profile(
                    "customer_snapshot",
                    "cust_id",
                    1000,
                    0.0,
                    "1",
                    "9999",
                )],
                unavailable_reason: None,
            },
        ]
    }

    fn find_mapping<'a>(
        report: &'a ConceptAnalysisReport,
        table: &str,
        column: &str,
    ) -> &'a FieldMapping {
        report
            .field_mappings
            .iter()
            .find(|m| m.field.table == table && m.field.column == column)
            .expect("mapping exists")
    }

    #[test]
    fn synonym_fields_merge_into_one_concept() {
        let report = analyze_concepts(&messy_catalog(), &messy_profiles(), &AnnotationMap::new());
        let concept = report
            .concepts
            .iter()
            .find(|c| c.name == "客户编号")
            .expect("concept 客户编号 exists");
        for (t, c) in [
            ("customers", "cust_id"),
            ("orders", "customer_no"),
            ("order_refunds", "kh_id"),
            ("customer_snapshot", "cust_id"),
        ] {
            let m = find_mapping(&report, t, c);
            assert_eq!(
                m.concept_id.as_deref(),
                Some(concept.id.as_str()),
                "{}:{}",
                t,
                c
            );
            assert_eq!(m.status, AssetStatus::Inferred);
            assert_eq!(m.confidence, Some(CONFIDENCE_DATA_MATCHED));
        }
        assert_eq!(concept.status, AssetStatus::Inferred);
        assert!(concept.aliases.contains(&"客户ID".to_string()));
        assert!(concept.aliases.contains(&"会员编号".to_string()));
    }

    #[test]
    fn generic_comments_do_not_auto_merge() {
        let report = analyze_concepts(&messy_catalog(), &messy_profiles(), &AnnotationMap::new());
        for (t, c) in [
            ("customers", "status"),
            ("orders", "status"),
            ("customer_snapshot", "amount"),
            ("customers", "created_at"),
            ("customer_snapshot", "remark"),
        ] {
            let m = find_mapping(&report, t, c);
            assert_eq!(m.concept_id, None, "{}:{}", t, c);
            assert_eq!(m.status, AssetStatus::Pending, "{}:{}", t, c);
        }
        let conflicting = find_mapping(&report, "order_refunds", "amount");
        assert_eq!(conflicting.concept_id, None);
        assert_eq!(conflicting.status, AssetStatus::Conflict);
        assert!(report.notes.iter().any(|n| n.contains("降权")));
    }

    #[test]
    fn same_comment_with_conflicting_data_is_reported_and_not_merged() {
        let report = analyze_concepts(&messy_catalog(), &messy_profiles(), &AnnotationMap::new());
        let issue = report
            .issues
            .iter()
            .find(|i| i.kind == "same_comment_different_data")
            .expect("issue exists");
        let summary = &issue.evidence[0].summary;
        assert!(summary.contains("orders.amount"), "{}", summary);
        assert!(summary.contains("order_refunds.amount"), "{}", summary);
        assert!(issue.evidence[0].data_verified);
        let a = find_mapping(&report, "orders", "amount");
        let b = find_mapping(&report, "order_refunds", "amount");
        assert_eq!(a.concept_id, None);
        assert_eq!(b.concept_id, None);
        assert_eq!(a.status, AssetStatus::Conflict);
        assert_eq!(b.status, AssetStatus::Conflict);
    }

    #[test]
    fn compatible_generic_comment_still_not_merged() {
        let catalog = Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "t1".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("amount", "DECIMAL", "金额")],
                },
                TableMeta {
                    name: "t2".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("amount", "DECIMAL", "金额")],
                },
            ],
        };
        let profiles = vec![
            TableProfile {
                table: "t1".to_string(),
                columns: vec![profile("t1", "amount", 100, 0.0, "1", "100")],
                unavailable_reason: None,
            },
            TableProfile {
                table: "t2".to_string(),
                columns: vec![profile("t2", "amount", 100, 0.0, "1", "100")],
                unavailable_reason: None,
            },
        ];
        let report = analyze_concepts(&catalog, &profiles, &AnnotationMap::new());
        assert!(report.concepts.is_empty());
        assert!(!report
            .issues
            .iter()
            .any(|i| i.kind == "same_comment_different_data"));
        assert_eq!(
            find_mapping(&report, "t1", "amount").status,
            AssetStatus::Pending
        );
    }

    #[test]
    fn missing_profile_marks_unknown_and_uncovered() {
        let catalog = Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "customers".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("cust_id", "BIGINT", "客户编号")],
                },
                TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("customer_no", "BIGINT", "客户ID")],
                },
            ],
        };
        let profiles = vec![TableProfile {
            table: "customers".to_string(),
            columns: vec![profile("customers", "cust_id", 100, 0.0, "1", "99")],
            unavailable_reason: None,
        }];
        let report = analyze_concepts(&catalog, &profiles, &AnnotationMap::new());
        assert!(report
            .uncovered
            .iter()
            .any(|u| u == "profile_missing:orders"));
        let m = find_mapping(&report, "orders", "customer_no");
        assert_eq!(m.status, AssetStatus::Inferred);
        assert_eq!(m.confidence, Some(CONFIDENCE_DATA_UNKNOWN));
        assert!(m
            .evidence
            .iter()
            .any(|e| e.kind == "data_features" && !e.data_verified));
        let concept = report.concepts.first().expect("concept exists");
        assert_eq!(concept.confidence, Some(CONFIDENCE_DATA_UNKNOWN));
    }

    #[test]
    fn verified_translation_pair_is_not_a_conflict() {
        let catalog = Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "bseg".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("mandt", "VARCHAR", "Client")],
                },
                TableMeta {
                    name: "vbrp".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("mandt", "VARCHAR", "客户端")],
                },
            ],
        };
        let report = analyze_concepts(&catalog, &[], &AnnotationMap::new());
        assert!(!report
            .issues
            .iter()
            .any(|i| i.kind == "same_name_different_meaning"));
    }

    #[test]
    fn unverified_translation_pair_is_still_a_conflict() {
        let catalog = Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "t001".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("werks", "VARCHAR", "WERKS")],
                },
                TableMeta {
                    name: "t002".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("werks", "VARCHAR", "工厂")],
                },
            ],
        };
        let report = analyze_concepts(&catalog, &[], &AnnotationMap::new());
        assert!(report
            .issues
            .iter()
            .any(|i| i.kind == "same_name_different_meaning"));
    }

    #[test]
    fn non_translation_comments_still_conflict() {
        let catalog = Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "bseg".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("mandt", "VARCHAR", "Client")],
                },
                TableMeta {
                    name: "kna1".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("mandt", "VARCHAR", "集团")],
                },
            ],
        };
        let report = analyze_concepts(&catalog, &[], &AnnotationMap::new());
        let same_name: Vec<_> = report
            .issues
            .iter()
            .filter(|i| i.kind == "same_name_different_meaning")
            .collect();
        assert_eq!(same_name.len(), 1);
        assert!(same_name[0].evidence[0].summary.contains("2 种含义"));
    }

    #[test]
    fn merged_meaning_lists_every_comment_form() {
        let catalog = Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "bseg".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("mandt", "VARCHAR", "Client")],
                },
                TableMeta {
                    name: "vbrp".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("mandt", "VARCHAR", "客户端")],
                },
                TableMeta {
                    name: "kna1".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("mandt", "VARCHAR", "集团")],
                },
            ],
        };
        let report = analyze_concepts(&catalog, &[], &AnnotationMap::new());
        let issue = report
            .issues
            .iter()
            .find(|i| i.kind == "same_name_different_meaning")
            .expect("issue exists");
        assert!(issue.evidence[0].summary.contains("2 种含义"));
        assert!(issue.evidence.iter().any(|e| e.kind == "comment"
            && e.summary.contains("Client")
            && e.summary.contains("客户端")));
        assert!(issue
            .evidence
            .iter()
            .any(|e| e.kind == "comment" && e.summary.contains("集团")));
    }

    #[test]
    fn generic_identifier_comments_share_one_meaning() {
        let catalog = Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "t1".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("id", "BIGINT", "主键")],
                },
                TableMeta {
                    name: "t2".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("id", "BIGINT", "自增ID")],
                },
                TableMeta {
                    name: "t3".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("id", "BIGINT", "唯一主键 UUID")],
                },
            ],
        };
        let report = analyze_concepts(&catalog, &[], &AnnotationMap::new());
        assert!(!report
            .issues
            .iter()
            .any(|i| i.kind == "same_name_different_meaning"));
    }

    #[test]
    fn generic_identifier_keeps_other_comments_apart() {
        let catalog = Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "t1".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("id", "BIGINT", "主键")],
                },
                TableMeta {
                    name: "t2".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("id", "BIGINT", "序号")],
                },
            ],
        };
        let report = analyze_concepts(&catalog, &[], &AnnotationMap::new());
        let same_name: Vec<_> = report
            .issues
            .iter()
            .filter(|i| i.kind == "same_name_different_meaning")
            .collect();
        assert_eq!(same_name.len(), 1);
        assert!(same_name[0].evidence[0].summary.contains("2 种含义"));
    }

    #[test]
    fn non_generic_name_keeps_identifier_comments_apart() {
        let meanings = vec![
            (normalize_comment("主键"), vec![0usize]),
            (normalize_comment("自增ID"), vec![1usize]),
        ];
        assert_eq!(merge_meanings("order_id", meanings.clone()).len(), 2);
        assert_eq!(merge_meanings("ID", meanings.clone()).len(), 1);
        assert_eq!(merge_meanings("pk", meanings.clone()).len(), 1);
        assert_eq!(merge_meanings("主键", meanings).len(), 1);
    }

    #[test]
    fn generic_identifier_evidence_lists_every_form() {
        let catalog = Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "t1".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("id", "BIGINT", "主键")],
                },
                TableMeta {
                    name: "t2".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("id", "BIGINT", "自增ID")],
                },
                TableMeta {
                    name: "t3".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("id", "BIGINT", "序号")],
                },
            ],
        };
        let report = analyze_concepts(&catalog, &[], &AnnotationMap::new());
        let issue = report
            .issues
            .iter()
            .find(|i| i.kind == "same_name_different_meaning")
            .expect("issue exists");
        assert!(issue.evidence[0].summary.contains("2 种含义"));
        assert!(issue.evidence.iter().any(|e| e.kind == "comment"
            && e.summary.contains("主键")
            && e.summary.contains("自增ID")));
        assert!(issue
            .evidence
            .iter()
            .any(|e| e.kind == "comment" && e.summary.contains("序号")));
    }

    #[test]
    fn identifier_whitelist_is_stored_normalized() {
        for entry in GENERIC_IDENTIFIER_COMMENTS {
            assert_eq!(normalize_comment(entry), entry);
        }
        for entry in GENERIC_IDENTIFIER_NAMES {
            assert_eq!(normalize_comment(entry), entry);
        }
    }

    #[test]
    fn same_name_different_meaning_is_reported() {
        let catalog = Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "customers".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("code", "VARCHAR", "客户编码")],
                },
                TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![col("code", "VARCHAR", "订单编码")],
                },
            ],
        };
        let report = analyze_concepts(&catalog, &[], &AnnotationMap::new());
        let same_name: Vec<_> = report
            .issues
            .iter()
            .filter(|i| i.kind == "same_name_different_meaning")
            .collect();
        assert_eq!(same_name.len(), 1, "one issue per column name");
        let issue = same_name[0];
        assert!(
            issue.evidence[0].summary.contains("2 种含义"),
            "{:?}",
            issue.evidence[0]
        );
        assert!(
            issue.evidence[0].summary.contains("1 个字段对"),
            "{:?}",
            issue.evidence[0]
        );
        let kinds: Vec<&str> = issue.evidence.iter().map(|e| e.kind.as_str()).collect();
        assert_eq!(kinds, vec!["summary", "comment", "comment", "field_pair"]);
        assert!(issue
            .evidence
            .iter()
            .any(|e| e.kind == "field_pair" && e.summary.contains("customers.code")));
    }

    #[test]
    fn batch_confirm_applies_every_mapping_in_one_call() {
        let report = analyze_concepts(&messy_catalog(), &messy_profiles(), &AnnotationMap::new());
        let concept = report
            .concepts
            .iter()
            .find(|c| c.name == "客户编号")
            .expect("concept exists")
            .id
            .clone();
        let confirmations = vec![
            ManualConfirmation {
                field: ColumnRef {
                    table: "customers".to_string(),
                    column: "cust_id".to_string(),
                },
                concept_id: concept.clone(),
                note: Some("批量确认".to_string()),
            },
            ManualConfirmation {
                field: ColumnRef {
                    table: "orders".to_string(),
                    column: "customer_no".to_string(),
                },
                concept_id: concept.clone(),
                note: Some("批量确认".to_string()),
            },
        ];
        let mut confirmed = report.clone();
        let applied = apply_manual_confirmations_atomic(&mut confirmed, &confirmations).unwrap();
        assert_eq!(applied.len(), 2);
        assert_eq!(
            find_mapping(&confirmed, "customers", "cust_id").status,
            AssetStatus::Confirmed
        );
        assert_eq!(
            find_mapping(&confirmed, "orders", "customer_no").status,
            AssetStatus::Confirmed
        );
    }

    #[test]
    fn batch_confirm_rejects_the_whole_batch_when_any_field_is_missing() {
        let report = analyze_concepts(&messy_catalog(), &messy_profiles(), &AnnotationMap::new());
        let concept = report.concepts[0].id.clone();
        let confirmations = vec![
            ManualConfirmation {
                field: ColumnRef {
                    table: "customers".to_string(),
                    column: "cust_id".to_string(),
                },
                concept_id: concept.clone(),
                note: None,
            },
            ManualConfirmation {
                field: ColumnRef {
                    table: "ghost".to_string(),
                    column: "missing".to_string(),
                },
                concept_id: concept,
                note: None,
            },
        ];
        let mut untouched = report.clone();
        let error = apply_manual_confirmations_atomic(&mut untouched, &confirmations).unwrap_err();
        assert!(format!("{error}").contains("ghost.missing"));
        assert_eq!(
            find_mapping(&untouched, "customers", "cust_id").status,
            find_mapping(&report, "customers", "cust_id").status
        );
    }

    #[test]
    fn batch_confirm_rejects_unknown_concepts_and_duplicates() {
        let report = analyze_concepts(&messy_catalog(), &messy_profiles(), &AnnotationMap::new());
        let field = ColumnRef {
            table: "customers".to_string(),
            column: "cust_id".to_string(),
        };
        let unknown = vec![ManualConfirmation {
            field: field.clone(),
            concept_id: "concept_missing".to_string(),
            note: None,
        }];
        let mut untouched = report.clone();
        assert!(apply_manual_confirmations_atomic(&mut untouched, &unknown).is_err());
        let duplicated = vec![
            ManualConfirmation {
                field: field.clone(),
                concept_id: report.concepts[0].id.clone(),
                note: None,
            },
            ManualConfirmation {
                field,
                concept_id: report.concepts[0].id.clone(),
                note: None,
            },
        ];
        assert!(apply_manual_confirmations_atomic(&mut untouched, &duplicated).is_err());
        assert!(apply_manual_confirmations_atomic(&mut untouched, &[]).is_err());
    }

    #[test]
    fn manual_confirmation_survives_rescan_merge() {
        let first = analyze_concepts(&messy_catalog(), &messy_profiles(), &AnnotationMap::new());
        let concept = first
            .concepts
            .iter()
            .find(|c| c.name == "客户编号")
            .expect("concept exists");
        let confirmations = vec![ManualConfirmation {
            field: ColumnRef {
                table: "customers".to_string(),
                column: "cust_id".to_string(),
            },
            concept_id: concept.id.clone(),
            note: Some("业务确认".to_string()),
        }];
        let mut confirmed_first = first.clone();
        let applied = apply_manual_confirmations(&mut confirmed_first, &confirmations);
        assert!(applied[0].starts_with("confirmed:"));
        assert_eq!(
            find_mapping(&confirmed_first, "customers", "cust_id").status,
            AssetStatus::Confirmed
        );

        let second = analyze_concepts(&messy_catalog(), &messy_profiles(), &AnnotationMap::new());
        let mut merged = second.clone();
        let preserved = merge_preserving_confirmed(&mut merged, &confirmed_first);
        assert_eq!(preserved, vec!["preserved:customers:cust_id".to_string()]);
        let m = find_mapping(&merged, "customers", "cust_id");
        assert_eq!(m.status, AssetStatus::Confirmed);
        assert_eq!(m.concept_id, Some(concept.id.clone()));
        assert!(m
            .evidence
            .iter()
            .any(|e| e.kind == "manual_confirmation" && e.summary.contains("二次扫描")));

        let mut remerged = second.clone();
        merge_preserving_confirmed(&mut remerged, &merged);
        assert_eq!(
            find_mapping(&remerged, "customers", "cust_id").status,
            AssetStatus::Confirmed
        );

        let mut downgraded = first.clone();
        merge_preserving_confirmed(&mut downgraded, &confirmed_first);
        assert_eq!(
            find_mapping(&downgraded, "customers", "cust_id").status,
            AssetStatus::Confirmed
        );
    }

    #[test]
    fn annotation_override_and_aliases_are_used() {
        let mut annotations = AnnotationMap::new();
        annotations.insert(
            ("orders".to_string(), "customer_no".to_string()),
            Annotation {
                comment: Some("客户编号".to_string()),
                aliases: vec!["顾客编号".to_string()],
            },
        );
        let report = analyze_concepts(&messy_catalog(), &messy_profiles(), &annotations);
        let concept = report
            .concepts
            .iter()
            .find(|c| c.name == "客户编号")
            .expect("concept exists");
        assert!(concept.aliases.contains(&"顾客编号".to_string()));
    }

    fn bare_col(name: &str, ty: &str) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: ty.to_string(),
            nullable: true,
            comment: None,
            primary_key: false,
            unique: false,
            comment_source: None,
        }
    }

    #[test]
    fn no_comment_same_canonical_gets_distinct_stable_concept_ids() {
        let catalog = Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "customers".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        bare_col("customer_id", "BIGINT"),
                        bare_col("customer_name", "VARCHAR"),
                    ],
                },
                TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![bare_col("customer_id", "BIGINT")],
                },
            ],
        };
        let report = analyze_concepts(&catalog, &[], &AnnotationMap::new());
        let ids: Vec<&str> = report.concepts.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids.len(), 2, "ids: {:?}", ids);
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(
            sorted.len(),
            ids.len(),
            "concept ids must be unique: {:?}",
            ids
        );
        assert!(ids.contains(&"concept_客户"));
        let again = analyze_concepts(&catalog, &[], &AnnotationMap::new());
        let again_ids: Vec<&str> = again.concepts.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, again_ids, "concept ids must be stable across rescans");
        let id_of = |table: &str, column: &str| {
            report
                .field_mappings
                .iter()
                .find(|m| m.field.table == table && m.field.column == column)
                .expect("mapping exists")
                .concept_id
                .clone()
                .expect("concept id assigned")
        };
        assert_ne!(
            id_of("customers", "customer_id"),
            id_of("customers", "customer_name")
        );
        assert_eq!(
            id_of("customers", "customer_id"),
            id_of("orders", "customer_id")
        );
    }

    #[test]
    fn merge_preserves_confirmed_concept_definition_aliases_and_note() {
        let mut first =
            analyze_concepts(&messy_catalog(), &messy_profiles(), &AnnotationMap::new());
        let concept_idx = first
            .concepts
            .iter()
            .position(|c| c.name == "客户编号")
            .unwrap();
        let concept_id = first.concepts[concept_idx].id.clone();
        first.concepts[concept_idx].definition = Some("Unique customer identifier".to_string());
        first.concepts[concept_idx]
            .aliases
            .push("cust_key".to_string());
        apply_manual_confirmations(
            &mut first,
            &[ManualConfirmation {
                field: ColumnRef {
                    table: "customers".to_string(),
                    column: "cust_id".to_string(),
                },
                concept_id: concept_id.clone(),
                note: Some("Verified by owner".to_string()),
            }],
        );

        let mut second =
            analyze_concepts(&messy_catalog(), &messy_profiles(), &AnnotationMap::new());
        let notes = merge_preserving_confirmed(&mut second, &first);
        assert!(notes.contains(&"preserved:customers:cust_id".to_string()));
        let preserved_concept = second.concepts.iter().find(|c| c.id == concept_id).unwrap();
        assert_eq!(preserved_concept.status, AssetStatus::Confirmed);
        assert_eq!(
            preserved_concept.definition.as_deref(),
            Some("Unique customer identifier")
        );
        assert!(preserved_concept.aliases.contains(&"cust_key".to_string()));
        let preserved_mapping = find_mapping(&second, "customers", "cust_id");
        assert_eq!(preserved_mapping.status, AssetStatus::Confirmed);
        assert!(preserved_mapping
            .evidence
            .iter()
            .any(|e| e.kind == "manual_confirmation" && e.summary == "Verified by owner"));
    }

    #[test]
    fn semantic_class_blocks_cross_family_merge() {
        let catalog = Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "a".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        col("created", "DATETIME", "创建日期"),
                        col("shop_code", "VARCHAR", "门店编码"),
                    ],
                },
                TableMeta {
                    name: "b".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        col("created", "VARCHAR", "创建人"),
                        col("shop_code", "VARCHAR", "门店名称"),
                    ],
                },
            ],
        };
        let report = analyze_concepts(&catalog, &[], &AnnotationMap::new());
        let created_date = find_mapping(&report, "a", "created");
        let created_person = find_mapping(&report, "b", "created");
        assert_ne!(created_date.concept_id, created_person.concept_id);
        let shop_code = find_mapping(&report, "a", "shop_code");
        let shop_name = find_mapping(&report, "b", "shop_code");
        assert_ne!(shop_code.concept_id, shop_name.concept_id);
        for concept in &report.concepts {
            let classes: HashSet<&str> = concept
                .aliases
                .iter()
                .map(|alias| classify_comment(alias))
                .filter(|class| class.is_known())
                .map(|class| class.label())
                .collect();
            assert!(
                classes.len() <= 1,
                "concept {} mixes classes: {:?}",
                concept.name,
                classes
            );
        }
    }
}
