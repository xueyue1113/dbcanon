use std::collections::{BTreeMap, HashMap, HashSet};

use dbcanon_types::{AssetStatus, Catalog, Concept, FieldMapping};

use crate::concept::ConceptAnalysisReport;
use crate::semantics::{
    canon, classify_comment, has_han, has_latin, translate, usable_comment, SemanticClass,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftRule {
    SourceComment,
    GlossaryTranslation,
    EnglishEcho,
    SameNamePropagation,
    ConceptName,
    None,
}

impl DraftRule {
    pub fn label_zh(self) -> &'static str {
        match self {
            DraftRule::SourceComment => "字段注释直接采用",
            DraftRule::GlossaryTranslation => "英文注释规范译名",
            DraftRule::EnglishEcho => "字段注释英文原样保留（待翻译）",
            DraftRule::SameNamePropagation => "同名字段传播（同名注释一致）",
            DraftRule::ConceptName => "概念名称（中文）",
            DraftRule::None => "无草稿",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            DraftRule::SourceComment => "source_comment",
            DraftRule::GlossaryTranslation => "glossary_translation",
            DraftRule::EnglishEcho => "english_echo",
            DraftRule::SameNamePropagation => "same_name_propagation",
            DraftRule::ConceptName => "concept_name",
            DraftRule::None => "none",
        }
    }
}

#[derive(Debug, Clone)]
pub struct FieldDraft {
    pub table: String,
    pub column: String,
    pub data_type: String,
    pub comment: Option<String>,
    pub draft: Option<String>,
    pub rule: DraftRule,
    pub prefill: bool,
    pub needs_translation: bool,
    pub glossary_verified: Option<bool>,
    pub concept_id: Option<String>,
    pub confidence: Option<f32>,
    pub status: String,
}

impl FieldDraft {
    pub fn grade_floor(&self) -> &'static str {
        match self.rule {
            DraftRule::SourceComment | DraftRule::GlossaryTranslation | DraftRule::EnglishEcho => {
                "A"
            }
            DraftRule::SameNamePropagation | DraftRule::ConceptName => "B",
            DraftRule::None => "C",
        }
    }

    pub fn state(&self) -> dbcanon_types::FieldDraftState {
        let state = if self.draft.is_none() {
            "none"
        } else if self.prefill {
            "prefill"
        } else if self.needs_translation {
            "translation_pending"
        } else {
            "suggestion"
        };
        dbcanon_types::FieldDraftState {
            state: state.to_string(),
            rule: self.rule.code().to_string(),
            comment: self.draft.clone(),
            prefill: self.prefill,
            needs_translation: self.needs_translation,
        }
    }
}

const GENERIC_NAMES: [&str; 11] = [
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

const ALIAS_LIMIT: usize = 24;

fn is_generic_name(name: &str) -> bool {
    let normalized = canon(name);
    GENERIC_NAMES.contains(&normalized.as_str())
}

struct SameNameIndex {
    by_column: HashMap<String, Vec<String>>,
}

impl SameNameIndex {
    fn build(catalog: &Catalog) -> Self {
        let mut by_column: HashMap<String, Vec<String>> = HashMap::new();
        for table in &catalog.tables {
            for column in &table.columns {
                if let Some(text) = usable_comment(column.comment.as_deref()) {
                    by_column
                        .entry(column.name.to_ascii_lowercase())
                        .or_default()
                        .push(text);
                }
            }
        }
        Self { by_column }
    }

    fn candidates(&self, column: &str) -> &[String] {
        self.by_column
            .get(&column.to_ascii_lowercase())
            .map(|items| items.as_slice())
            .unwrap_or(&[])
    }

    fn unanimous(&self, column: &str) -> Option<String> {
        let candidates = self.candidates(column);
        if candidates.is_empty() {
            return None;
        }
        let mut forms: Vec<String> = candidates.iter().map(|item| canon(item)).collect();
        forms.sort();
        forms.dedup();
        if forms.len() != 1 {
            return None;
        }
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for item in candidates {
            *counts.entry(item.as_str()).or_insert(0) += 1;
        }
        counts
            .into_iter()
            .max_by_key(|(text, count)| (*count, std::cmp::Reverse(text.len())))
            .map(|(text, _)| text.to_string())
    }

    fn classes(&self, column: &str) -> HashSet<SemanticClass> {
        self.candidates(column)
            .iter()
            .map(|text| classify_comment(text))
            .filter(|class| class.is_known())
            .collect()
    }
}

struct ConceptFacts<'a> {
    by_id: HashMap<&'a str, &'a Concept>,
    member_classes: HashMap<&'a str, HashSet<SemanticClass>>,
    member_forms: HashMap<&'a str, HashSet<String>>,
}

impl<'a> ConceptFacts<'a> {
    fn build(
        report: &'a ConceptAnalysisReport,
        comments: &HashMap<(String, String), String>,
    ) -> Self {
        let mut by_id: HashMap<&str, &Concept> = HashMap::new();
        for concept in &report.concepts {
            by_id.insert(concept.id.as_str(), concept);
        }
        let mut member_classes: HashMap<&str, HashSet<SemanticClass>> = HashMap::new();
        let mut member_forms: HashMap<&str, HashSet<String>> = HashMap::new();
        for mapping in &report.field_mappings {
            let Some(concept_id) = mapping.concept_id.as_deref() else {
                continue;
            };
            let key = (mapping.field.table.clone(), mapping.field.column.clone());
            if let Some(comment) = comments.get(&key) {
                let class = classify_comment(comment);
                if class.is_known() {
                    member_classes.entry(concept_id).or_default().insert(class);
                }
                member_forms
                    .entry(concept_id)
                    .or_default()
                    .insert(canon(comment));
            }
        }
        Self {
            by_id,
            member_classes,
            member_forms,
        }
    }

    fn clean(&self, concept: &Concept) -> bool {
        if concept.status == AssetStatus::Conflict {
            return false;
        }
        if concept.aliases.len() > ALIAS_LIMIT {
            return false;
        }
        if !has_han(&concept.name) || is_generic_name(&concept.name) {
            return false;
        }
        if has_latin(&concept.name) {
            return false;
        }
        let single_class = match self.member_classes.get(concept.id.as_str()) {
            None => true,
            Some(classes) => classes.len() <= 1,
        };
        let single_form = match self.member_forms.get(concept.id.as_str()) {
            None => true,
            Some(forms) => forms.len() <= 1,
        };
        single_class && single_form
    }
}

fn translated_draft(text: &str) -> Option<(String, bool, bool, Option<bool>)> {
    if has_han(text) {
        return Some((text.to_string(), true, false, None));
    }
    if let Some(entry) = translate(text) {
        return Some((
            entry.zh.to_string(),
            entry.verified,
            false,
            Some(entry.verified),
        ));
    }
    if has_latin(text) {
        return Some((text.to_string(), false, true, None));
    }
    None
}

pub fn derive_field_drafts(catalog: &Catalog, report: &ConceptAnalysisReport) -> Vec<FieldDraft> {
    let index = SameNameIndex::build(catalog);
    let mut comments: HashMap<(String, String), String> = HashMap::new();
    for table in &catalog.tables {
        for column in &table.columns {
            if let Some(text) = usable_comment(column.comment.as_deref()) {
                comments.insert((table.name.clone(), column.name.clone()), text);
            }
        }
    }
    let concepts = ConceptFacts::build(report, &comments);
    let mut mappings: HashMap<(&str, &str), &FieldMapping> = HashMap::new();
    for mapping in &report.field_mappings {
        mappings.insert(
            (mapping.field.table.as_str(), mapping.field.column.as_str()),
            mapping,
        );
    }

    let mut tables: Vec<&dbcanon_types::TableMeta> = catalog.tables.iter().collect();
    tables.sort_by(|left, right| left.name.cmp(&right.name));
    let mut drafts = Vec::new();
    for table in tables {
        for column in &table.columns {
            let source = usable_comment(column.comment.as_deref());
            let mapping = mappings
                .get(&(table.name.as_str(), column.name.as_str()))
                .copied();
            let mut draft: Option<String> = None;
            let mut rule = DraftRule::None;
            let mut prefill = false;
            let mut needs_translation = false;
            let mut glossary_verified: Option<bool> = None;
            let mut confidence = mapping.and_then(|item| item.confidence);
            let status = mapping
                .map(|item| format!("{:?}", item.status))
                .unwrap_or_else(|| "Pending".to_string());

            if let Some(text) = source.as_deref() {
                match translated_draft(text) {
                    Some((value, verified, untranslated, glossary)) => {
                        glossary_verified = glossary;
                        draft = Some(value);
                        rule = if untranslated {
                            DraftRule::EnglishEcho
                        } else if verified && !has_han(text) {
                            DraftRule::GlossaryTranslation
                        } else {
                            DraftRule::SourceComment
                        };
                        prefill = verified;
                        needs_translation = untranslated;
                    }
                    None => {}
                }
            }

            if draft.is_none() {
                if let Some(text) = index.unanimous(&column.name) {
                    let classes = index.classes(&column.name);
                    let informative = has_han(&text) || translate(&text).is_some();
                    let echoes_column = canon(&text) == canon(&column.name);
                    if informative && !echoes_column {
                        if let Some((value, _, untranslated, glossary)) = translated_draft(&text) {
                            glossary_verified = glossary;
                            let class = classify_comment(&value);
                            let allowed = classes.is_empty()
                                || class == SemanticClass::Unknown
                                || classes.contains(&class);
                            if allowed {
                                draft = Some(value);
                                rule = DraftRule::SameNamePropagation;
                                needs_translation = untranslated;
                                confidence = Some(0.4);
                            }
                        }
                    }
                }
            }

            if draft.is_none() {
                if let Some(concept_id) = mapping.and_then(|item| item.concept_id.as_deref()) {
                    if let Some(concept) = concepts.by_id.get(concept_id).copied() {
                        if concepts.clean(concept) {
                            let name_class = classify_comment(&concept.name);
                            let same_classes = index.classes(&column.name);
                            let allowed = if same_classes.is_empty() {
                                true
                            } else {
                                name_class.is_known() && same_classes.contains(&name_class)
                            };
                            if allowed {
                                draft = Some(concept.name.clone());
                                rule = DraftRule::ConceptName;
                                confidence = Some(0.3);
                            }
                        }
                    }
                }
            }

            drafts.push(FieldDraft {
                table: table.name.clone(),
                column: column.name.clone(),
                data_type: column.data_type.clone(),
                comment: source,
                draft,
                rule,
                prefill,
                needs_translation,
                glossary_verified,
                concept_id: mapping.and_then(|item| item.concept_id.clone()),
                confidence,
                status,
            });
        }
    }
    drafts
}

pub fn prefillable(drafts: &[FieldDraft]) -> Vec<&FieldDraft> {
    drafts
        .iter()
        .filter(|item| item.prefill && item.draft.is_some())
        .collect()
}

pub fn suggestions(drafts: &[FieldDraft]) -> Vec<&FieldDraft> {
    drafts
        .iter()
        .filter(|item| !item.prefill && item.draft.is_some())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::concept::analyze_concepts;
    use crate::concept::AnnotationMap;
    use dbcanon_types::{ColumnMeta, TableMeta};

    fn col(name: &str, comment: Option<&str>) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: "varchar".to_string(),
            nullable: true,
            comment: comment.map(|value| value.to_string()),
            primary_key: false,
            unique: false,
            comment_source: Some("source_db".to_string()),
        }
    }

    fn catalog(tables: Vec<TableMeta>) -> Catalog {
        Catalog {
            tables,
            foreign_keys: Default::default(),
        }
    }

    fn drafts_for(catalog: &Catalog) -> Vec<FieldDraft> {
        let report = analyze_concepts(catalog, &[], &AnnotationMap::new());
        derive_field_drafts(catalog, &report)
    }

    fn find<'a>(drafts: &'a [FieldDraft], table: &str, column: &str) -> &'a FieldDraft {
        drafts
            .iter()
            .find(|item| item.table == table && item.column == column)
            .expect("draft row exists")
    }

    #[test]
    fn source_comment_beats_concept_name() {
        let catalog = catalog(vec![TableMeta {
            name: "bseg".to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![
                col("aedtm", Some("Changed on")),
                col("erdat", Some("Created on")),
            ],
        }]);
        let drafts = drafts_for(&catalog);
        let changed = find(&drafts, "bseg", "aedtm");
        assert_eq!(changed.draft.as_deref(), Some("更新日期"));
        assert!(changed.prefill);
        assert_eq!(changed.rule, DraftRule::GlossaryTranslation);
    }

    #[test]
    fn english_echo_is_never_prefilled_as_chinese_fact() {
        let catalog = catalog(vec![TableMeta {
            name: "t".to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![col("zsyzk", Some("Hist."))],
        }]);
        let drafts = drafts_for(&catalog);
        let row = find(&drafts, "t", "zsyzk");
        assert_eq!(row.draft.as_deref(), Some("Hist."));
        assert_eq!(row.rule, DraftRule::EnglishEcho);
        assert!(!row.prefill);
        assert!(row.needs_translation);
    }

    #[test]
    fn field_name_tokenization_rule_is_gone() {
        let catalog = catalog(vec![TableMeta {
            name: "t".to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![col("plant", None), col("zsyzk", None)],
        }]);
        let drafts = drafts_for(&catalog);
        assert_eq!(find(&drafts, "t", "plant").draft, None);
        assert_eq!(find(&drafts, "t", "zsyzk").draft, None);
        assert_eq!(find(&drafts, "t", "plant").rule, DraftRule::None);
    }

    #[test]
    fn same_name_propagates_only_when_comments_agree() {
        let catalog = catalog(vec![
            TableMeta {
                name: "a".to_string(),
                kind: "table".to_string(),
                comment: None,
                columns: vec![col("shop_code", Some("门店编码"))],
            },
            TableMeta {
                name: "b".to_string(),
                kind: "table".to_string(),
                comment: None,
                columns: vec![col("shop_code", None)],
            },
            TableMeta {
                name: "c".to_string(),
                kind: "table".to_string(),
                comment: None,
                columns: vec![col("member_id", Some("会员编码"))],
            },
            TableMeta {
                name: "d".to_string(),
                kind: "table".to_string(),
                comment: None,
                columns: vec![col("member_id", Some("导购编码"))],
            },
            TableMeta {
                name: "e".to_string(),
                kind: "table".to_string(),
                comment: None,
                columns: vec![col("member_id", None)],
            },
        ]);
        let drafts = drafts_for(&catalog);
        let propagated = find(&drafts, "b", "shop_code");
        assert_eq!(propagated.draft.as_deref(), Some("门店编码"));
        assert_eq!(propagated.rule, DraftRule::SameNamePropagation);
        assert!(!propagated.prefill);
        assert_eq!(find(&drafts, "e", "member_id").draft, None);
    }

    #[test]
    fn concept_name_is_only_a_suggestion() {
        let catalog = catalog(vec![TableMeta {
            name: "t".to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![col("cust_id", Some("客户编号")), col("customer_no", None)],
        }]);
        let drafts = drafts_for(&catalog);
        let row = find(&drafts, "t", "customer_no");
        assert_eq!(row.draft.as_deref(), Some("客户编号"));
        assert_eq!(row.rule, DraftRule::ConceptName);
        assert!(!row.prefill);
    }

    #[test]
    fn multi_meaning_concept_is_not_drafted() {
        let catalog = catalog(vec![
            TableMeta {
                name: "a".to_string(),
                kind: "table".to_string(),
                comment: None,
                columns: vec![col("member_id", Some("会员编码"))],
            },
            TableMeta {
                name: "b".to_string(),
                kind: "table".to_string(),
                comment: None,
                columns: vec![col("member_id", Some("导购编码"))],
            },
            TableMeta {
                name: "c".to_string(),
                kind: "table".to_string(),
                comment: None,
                columns: vec![col("member_id", None)],
            },
        ]);
        let drafts = drafts_for(&catalog);
        assert_eq!(find(&drafts, "c", "member_id").draft, None);
    }

    #[test]
    fn unverified_glossary_never_prefills() {
        let catalog = catalog(vec![TableMeta {
            name: "t".to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![col("bukrs", Some("BUKRS"))],
        }]);
        let drafts = drafts_for(&catalog);
        let row = find(&drafts, "t", "bukrs");
        assert_eq!(row.draft.as_deref(), Some("公司代码"));
        assert_eq!(row.glossary_verified, Some(false));
        assert!(!row.prefill);
        assert!(!row.needs_translation);
    }

    #[test]
    fn verified_glossary_prefills() {
        let catalog = catalog(vec![TableMeta {
            name: "t".to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![col("bukrs", Some("CoCode"))],
        }]);
        let drafts = drafts_for(&catalog);
        let row = find(&drafts, "t", "bukrs");
        assert_eq!(row.draft.as_deref(), Some("公司编码"));
        assert_eq!(row.glossary_verified, Some(true));
        assert!(row.prefill);
    }

    #[test]
    fn draft_state_is_readable_for_every_field() {
        let catalog = catalog(vec![TableMeta {
            name: "t".to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![
                col("shop_code", Some("门店编码")),
                col("hist", Some("Hist.")),
                col("cust_id", Some("客户编号")),
                col("customer_no", None),
                col("zsyzk", None),
            ],
        }]);
        let drafts = drafts_for(&catalog);
        assert_eq!(find(&drafts, "t", "shop_code").state().state, "prefill");
        assert_eq!(
            find(&drafts, "t", "hist").state().state,
            "translation_pending"
        );
        assert_eq!(
            find(&drafts, "t", "customer_no").state().state,
            "suggestion"
        );
        let none = find(&drafts, "t", "zsyzk").state();
        assert_eq!(none.state, "none");
        assert!(none.comment.is_none());
        assert!(!none.prefill);
    }
}
