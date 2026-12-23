use std::collections::{BTreeMap, BTreeSet};

use dbcanon_export::confirmed::{split_field_ref, ConfirmedFieldRow, SOURCE_HUMAN};
use dbcanon_export::registry::RegistryDocument;
use dbcanon_types::{AssetStatus, Concept, DbCanonError, Evidence};

use crate::concept::ConceptAnalysisReport;

pub const CONFIRMED_EVIDENCE_KIND: &str = "manual_confirmation";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ContractIngestReport {
    pub confirmed: usize,
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub unknown_fields: Vec<String>,
    pub only_in_registry: Vec<String>,
    pub notes: Vec<String>,
}

fn sanitize(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        if character.is_ascii_alphanumeric() {
            out.push(character.to_ascii_lowercase());
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "field".to_string()
    } else {
        trimmed
    }
}

pub fn contract_rows_from_registry(registry: &RegistryDocument) -> Vec<ConfirmedFieldRow> {
    let name_by_id: BTreeMap<&str, &str> = registry
        .concepts
        .iter()
        .map(|concept| (concept.id.as_str(), concept.name.as_str()))
        .collect();
    let definition_by_id: BTreeMap<&str, Option<&str>> = registry
        .concepts
        .iter()
        .map(|concept| (concept.id.as_str(), concept.definition.as_deref()))
        .collect();
    let mut rows: BTreeMap<String, ConfirmedFieldRow> = BTreeMap::new();
    for mapping in &registry.field_mappings {
        if mapping.status != AssetStatus::Confirmed {
            continue;
        }
        let Some(concept_id) = mapping.concept_id.as_deref() else {
            continue;
        };
        let Some(name) = name_by_id.get(concept_id) else {
            continue;
        };
        let field = format!("{}.{}", mapping.field.table, mapping.field.column);
        rows.insert(
            field.clone(),
            ConfirmedFieldRow {
                field,
                meaning: (*name).to_string(),
                definition: definition_by_id
                    .get(concept_id)
                    .and_then(|value| *value)
                    .unwrap_or("")
                    .to_string(),
                source: SOURCE_HUMAN.to_string(),
                confirmed_at: String::new(),
            },
        );
    }
    rows.into_values().collect()
}

pub fn apply_saved_times(rows: &mut [ConfirmedFieldRow], times: &BTreeMap<String, String>) {
    for row in rows {
        if row.confirmed_at.trim().is_empty() {
            if let Some(saved) = times.get(&row.field) {
                row.confirmed_at = saved.clone();
            }
        }
    }
}

pub fn ingest_confirmed_contract(
    report: &mut ConceptAnalysisReport,
    rows: &[ConfirmedFieldRow],
    now: &str,
) -> ContractIngestReport {
    let mut outcome = ContractIngestReport::default();
    let mut wanted: BTreeMap<(String, String), &ConfirmedFieldRow> = BTreeMap::new();
    for row in rows {
        match split_field_ref(&row.field) {
            Some((table, column)) if !table.is_empty() && !column.is_empty() => {
                wanted.insert((table, column), row);
            }
            _ => outcome.unknown_fields.push(row.field.clone()),
        }
    }
    let wanted_keys: BTreeSet<(String, String)> = wanted.keys().cloned().collect();
    for mapping in &report.field_mappings {
        if mapping.status == AssetStatus::Confirmed {
            let key = (mapping.field.table.clone(), mapping.field.column.clone());
            if !wanted_keys.contains(&key) {
                outcome
                    .only_in_registry
                    .push(format!("{}.{}", key.0, key.1));
            }
        }
    }

    let mut old_names: BTreeMap<(String, String), String> = BTreeMap::new();
    {
        let id_to_name: BTreeMap<&str, &str> = report
            .concepts
            .iter()
            .map(|concept| (concept.id.as_str(), concept.name.as_str()))
            .collect();
        for mapping in &report.field_mappings {
            if mapping.status != AssetStatus::Confirmed {
                continue;
            }
            if let Some(concept_id) = mapping.concept_id.as_deref() {
                if let Some(name) = id_to_name.get(concept_id) {
                    old_names.insert(
                        (mapping.field.table.clone(), mapping.field.column.clone()),
                        (*name).to_string(),
                    );
                }
            }
        }
    }

    let mut name_to_id: BTreeMap<String, String> = report
        .concepts
        .iter()
        .map(|concept| (concept.name.clone(), concept.id.clone()))
        .collect();
    let mut used_ids: BTreeSet<String> = report.concepts.iter().map(|c| c.id.clone()).collect();
    let mut field_to_concept: BTreeMap<(String, String), String> = BTreeMap::new();
    let mapping_keys: BTreeSet<(String, String)> = report
        .field_mappings
        .iter()
        .map(|mapping| (mapping.field.table.clone(), mapping.field.column.clone()))
        .collect();
    for (key, row) in &wanted {
        let meaning = row.meaning.trim();
        if meaning.is_empty() || !mapping_keys.contains(key) {
            outcome.unknown_fields.push(row.field.clone());
            continue;
        }
        let concept_id = if let Some(existing) = name_to_id.get(meaning) {
            existing.clone()
        } else {
            let mut id = format!("concept_md_{}_{}", sanitize(&key.0), sanitize(&key.1));
            let mut sequence = 1usize;
            while used_ids.contains(&id) {
                sequence += 1;
                id = format!(
                    "concept_md_{}_{}_{}",
                    sanitize(&key.0),
                    sanitize(&key.1),
                    sequence
                );
            }
            used_ids.insert(id.clone());
            report.concepts.push(Concept {
                id: id.clone(),
                name: meaning.to_string(),
                kind: "concept".to_string(),
                entity: None,
                definition: if row.definition.trim().is_empty() {
                    None
                } else {
                    Some(row.definition.trim().to_string())
                },
                aliases: Vec::new(),
                status: AssetStatus::Confirmed,
                confidence: None,
            });
            name_to_id.insert(meaning.to_string(), id.clone());
            id
        };
        field_to_concept.insert(key.clone(), concept_id);
    }

    let mut confirmed_fields: BTreeSet<(String, String)> = BTreeSet::new();
    for mapping in report.field_mappings.iter_mut() {
        let key = (mapping.field.table.clone(), mapping.field.column.clone());
        let Some(concept_id) = field_to_concept.get(&key) else {
            continue;
        };
        let Some(row) = wanted.get(&key) else {
            continue;
        };
        let meaning = row.meaning.trim();
        let was_confirmed = mapping.status == AssetStatus::Confirmed;
        let previous_name = old_names.get(&key).cloned();
        let summary = format!(
            "md确认：{}｜{}｜来源:{}｜{}",
            meaning,
            row.definition.trim(),
            if row.source.trim().is_empty() {
                SOURCE_HUMAN
            } else {
                row.source.trim()
            },
            if row.confirmed_at.trim().is_empty() {
                now
            } else {
                row.confirmed_at.trim()
            }
        );
        mapping.status = AssetStatus::Confirmed;
        mapping.concept_id = Some(concept_id.clone());
        mapping.confidence = None;
        if !mapping
            .evidence
            .iter()
            .any(|existing| existing.kind == CONFIRMED_EVIDENCE_KIND && existing.summary == summary)
        {
            mapping.evidence.push(Evidence {
                kind: CONFIRMED_EVIDENCE_KIND.to_string(),
                summary,
                source: Some("manual".to_string()),
                score: None,
                data_verified: false,
            });
        }
        if was_confirmed {
            if previous_name.as_deref() != Some(meaning) {
                outcome.changed.push(format!(
                    "{}.{}: {}→{}",
                    key.0,
                    key.1,
                    previous_name.unwrap_or_default(),
                    meaning
                ));
            }
        } else {
            outcome.added.push(format!("{}.{}", key.0, key.1));
        }
        confirmed_fields.insert(key);
    }

    for concept in report.concepts.iter_mut() {
        if field_to_concept
            .values()
            .any(|concept_id| concept.id == *concept_id)
        {
            concept.status = AssetStatus::Confirmed;
            concept.confidence = None;
        }
    }

    outcome.confirmed = confirmed_fields.len();
    if !outcome.unknown_fields.is_empty() {
        outcome.notes.push(format!(
            "{} 个字段在口径文件里找不到对应表/字段，未摄入",
            outcome.unknown_fields.len()
        ));
    }
    if !outcome.only_in_registry.is_empty() {
        outcome.notes.push(format!(
            "{} 个字段在注册表已确认但口径文件里没有，已保留（如需取消请手动在注册表处理）",
            outcome.only_in_registry.len()
        ));
    }
    outcome
}

pub fn apply_confirmed_contract_to_registry(
    registry: &mut RegistryDocument,
    rows: &[ConfirmedFieldRow],
    now: &str,
) -> Result<ContractIngestReport, DbCanonError> {
    let mut report = ConceptAnalysisReport {
        concepts: registry.concepts.clone(),
        field_mappings: registry.field_mappings.clone(),
        issues: registry.issues.clone(),
        metrics: registry.metrics.clone(),
        uncovered: Vec::new(),
        notes: Vec::new(),
    };
    let outcome = ingest_confirmed_contract(&mut report, rows, now);
    registry.concepts = report.concepts;
    registry.field_mappings = report.field_mappings;
    registry.issues = report.issues;
    registry.validate()?;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_export::confirmed::{render_confirmed_contract, ConfirmedFieldRow};
    use dbcanon_types::{ColumnRef, FieldMapping};

    fn report_with_field() -> ConceptAnalysisReport {
        let mut report = ConceptAnalysisReport::default();
        report.concepts.push(Concept {
            id: "c_old".to_string(),
            name: "旧含义".to_string(),
            kind: "concept".to_string(),
            entity: None,
            definition: None,
            aliases: Vec::new(),
            status: AssetStatus::Confirmed,
            confidence: None,
        });
        report.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "orders".to_string(),
                column: "amount".to_string(),
            },
            concept_id: Some("c_old".to_string()),
            status: AssetStatus::Confirmed,
            confidence: None,
            evidence: Vec::new(),
            draft: None,
            updated_at: None,
            updated_by: None,
        });
        report
    }

    fn row(field: &str, meaning: &str, definition: &str) -> ConfirmedFieldRow {
        ConfirmedFieldRow {
            field: field.to_string(),
            meaning: meaning.to_string(),
            definition: definition.to_string(),
            source: SOURCE_HUMAN.to_string(),
            confirmed_at: "2026-12-10T03:00:00Z".to_string(),
        }
    }

    #[test]
    fn ingesting_a_new_field_confirms_it_and_creates_concept() {
        let mut report = report_with_field();
        let outcome = ingest_confirmed_contract(
            &mut report,
            &[row("orders.amount", "新含义", "新口径")],
            "now",
        );
        assert_eq!(outcome.confirmed, 1);
        assert_eq!(outcome.changed.len(), 1, "old->new should be a change");
        let mapping = &report.field_mappings[0];
        assert_eq!(mapping.status, AssetStatus::Confirmed);
        let concept_id = mapping.concept_id.clone().unwrap();
        let concept = report.concepts.iter().find(|c| c.id == concept_id).unwrap();
        assert_eq!(concept.name, "新含义");
        assert_eq!(concept.definition.as_deref(), Some("新口径"));
    }

    #[test]
    fn editing_the_contract_updates_confirmed_meaning() {
        let mut report = report_with_field();
        let mut baseline = contract_rows_from_registry_for_test(&report);
        apply_saved_times(&mut baseline, &BTreeMap::new());
        let text = render_confirmed_contract(
            &[row("orders.amount", "订单金额", "含税")],
            dbcanon_types::ExportLang::Zh,
        );
        let parsed = dbcanon_export::confirmed::parse_confirmed_contract(&text).unwrap();
        let outcome = ingest_confirmed_contract(&mut report, &parsed, "now");
        assert_eq!(outcome.changed.len(), 1);
        let mapping = &report.field_mappings[0];
        let concept = report
            .concepts
            .iter()
            .find(|c| c.id == mapping.concept_id.clone().unwrap())
            .unwrap();
        assert_eq!(concept.name, "订单金额");
    }

    #[test]
    fn unknown_field_is_reported_not_silently_dropped() {
        let mut report = report_with_field();
        let outcome = ingest_confirmed_contract(&mut report, &[row("nope.nope", "X", "")], "now");
        assert_eq!(outcome.confirmed, 0);
        assert_eq!(outcome.unknown_fields, vec!["nope.nope".to_string()]);
    }

    #[test]
    fn contract_missing_a_confirmed_field_is_flagged_not_removed() {
        let mut report = report_with_field();
        let outcome = ingest_confirmed_contract(&mut report, &[], "now");
        assert_eq!(outcome.only_in_registry, vec!["orders.amount".to_string()]);
        assert_eq!(report.field_mappings[0].status, AssetStatus::Confirmed);
    }

    fn contract_rows_from_registry_for_test(
        report: &ConceptAnalysisReport,
    ) -> Vec<ConfirmedFieldRow> {
        let mut rows = Vec::new();
        for mapping in &report.field_mappings {
            if mapping.status != AssetStatus::Confirmed {
                continue;
            }
            if let Some(concept_id) = mapping.concept_id.as_deref() {
                if let Some(concept) = report.concepts.iter().find(|c| c.id == concept_id) {
                    rows.push(row(
                        &format!("{}.{}", mapping.field.table, mapping.field.column),
                        &concept.name,
                        concept.definition.as_deref().unwrap_or(""),
                    ));
                }
            }
        }
        rows
    }
}
