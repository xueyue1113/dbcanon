use std::collections::HashMap;

use dbcanon_export::registry::RegistryDocument;
use dbcanon_types::{AssetStatus, Concept, DbCanonError, Evidence};

pub const CONFIRM_KIND: &str = "manual_confirmation";
pub const ACTOR_KIND: &str = "manual_confirmation_actor";
pub const SAME_NAME_KIND: &str = "same_name_different_meaning";
pub const ISSUE_RESOLUTION_KIND: &str = "issue_resolution";

fn create_concept(registry: &mut RegistryDocument, meaning: &str) -> String {
    let name = meaning.trim();
    if let Some(concept) = registry
        .concepts
        .iter()
        .find(|concept| concept.name.trim() == name)
    {
        return concept.id.clone();
    }
    let base = format!("concept_{}", name.replace(char::is_whitespace, "_"));
    let mut id = base.clone();
    let mut suffix = 2usize;
    while registry.concepts.iter().any(|concept| concept.id == id) {
        id = format!("{base}_{suffix}");
        suffix += 1;
    }
    registry.concepts.push(Concept {
        id: id.clone(),
        name: name.to_string(),
        kind: "concept".to_string(),
        entity: None,
        definition: None,
        aliases: Vec::new(),
        status: AssetStatus::Confirmed,
        confidence: None,
    });
    id
}

fn stamp(actor: &str, now: &str) -> String {
    let person = actor.trim();
    if person.is_empty() {
        now.to_string()
    } else {
        format!("{person} · {now}")
    }
}

fn mark(mapping: &mut dbcanon_types::FieldMapping, concept_id: &str, meaning: &str, meta: &str) {
    mapping.status = AssetStatus::Confirmed;
    mapping.concept_id = Some(concept_id.to_string());
    mapping.confidence = None;
    mapping
        .evidence
        .retain(|entry| entry.kind != CONFIRM_KIND && entry.kind != ACTOR_KIND);
    mapping.evidence.push(Evidence {
        kind: CONFIRM_KIND.to_string(),
        summary: meaning.trim().to_string(),
        source: Some("manual".to_string()),
        score: None,
        data_verified: false,
    });
    mapping.evidence.push(Evidence {
        kind: ACTOR_KIND.to_string(),
        summary: meta.to_string(),
        source: Some("manual".to_string()),
        score: None,
        data_verified: false,
    });
}

fn issue_column(summary: &str) -> Option<String> {
    let marker = "字段名";
    let start = summary.find(marker)? + marker.len();
    let name: String = summary[start..]
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    (!name.is_empty()).then_some(name)
}

pub(crate) fn settle_conflict_issues(registry: &mut RegistryDocument, column: &str, meaning: &str) {
    let name = column.trim();
    let text = meaning.trim();
    if name.is_empty() || text.is_empty() {
        return;
    }
    let mut any = false;
    for mapping in &registry.field_mappings {
        if mapping.field.column.trim() != name {
            continue;
        }
        any = true;
        if mapping.status != AssetStatus::Confirmed {
            return;
        }
    }
    if !any {
        return;
    }
    for issue in registry.issues.iter_mut() {
        if issue.kind != SAME_NAME_KIND {
            continue;
        }
        let matched = issue
            .evidence
            .first()
            .and_then(|entry| issue_column(&entry.summary))
            .is_some_and(|issue_name| issue_name == name);
        if !matched {
            continue;
        }
        issue
            .evidence
            .retain(|entry| entry.kind != ISSUE_RESOLUTION_KIND);
        issue.evidence.push(Evidence {
            kind: ISSUE_RESOLUTION_KIND.to_string(),
            summary: format!("人工确认口径「{text}」"),
            source: Some("manual".to_string()),
            score: None,
            data_verified: false,
        });
        issue.status = AssetStatus::Confirmed;
    }
}

pub fn confirm_column(
    registry: &mut RegistryDocument,
    column: &str,
    meaning: &str,
    actor: &str,
    now: &str,
) -> Result<usize, DbCanonError> {
    let name = column.trim();
    let text = meaning.trim();
    if name.is_empty() {
        return Err(DbCanonError::InvalidInput("column is empty".to_string()));
    }
    if text.is_empty() {
        return Err(DbCanonError::InvalidInput("meaning is empty".to_string()));
    }
    if !registry
        .field_mappings
        .iter()
        .any(|mapping| mapping.field.column.trim() == name)
    {
        return Err(DbCanonError::InvalidInput(format!("no field named {name}")));
    }
    let concept_id = create_concept(registry, text);
    let meta = stamp(actor, now);
    let mut fields = 0usize;
    for mapping in registry.field_mappings.iter_mut() {
        if mapping.field.column.trim() != name {
            continue;
        }
        mark(mapping, &concept_id, text, &meta);
        fields += 1;
    }
    settle_conflict_issues(registry, name, text);
    Ok(fields)
}

pub fn confirm_groups(
    registry: &mut RegistryDocument,
    groups: &[(String, String)],
    actor: &str,
    now: &str,
) -> usize {
    let mut by_name: HashMap<String, String> = registry
        .concepts
        .iter()
        .map(|concept| (concept.name.trim().to_string(), concept.id.clone()))
        .collect();
    let meta = stamp(actor, now);
    let mut fields = 0usize;
    for (column, meaning) in groups {
        let text = meaning.trim();
        if column.trim().is_empty() || text.is_empty() {
            continue;
        }
        let concept_id = match by_name.get(text) {
            Some(id) => id.clone(),
            None => {
                let id = create_concept(registry, text);
                by_name.insert(text.to_string(), id.clone());
                id
            }
        };
        for mapping in registry.field_mappings.iter_mut() {
            if mapping.field.column.trim() != column.trim() {
                continue;
            }
            mark(mapping, &concept_id, text, &meta);
            fields += 1;
        }
        settle_conflict_issues(registry, column, text);
    }
    fields
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use dbcanon_types::{ColumnRef, FieldMapping, Issue};

    use crate::registry_query::{RegistryIndex, ViewContext};

    use super::*;

    fn mapping(table: &str, column: &str, comment: &str) -> FieldMapping {
        FieldMapping {
            field: ColumnRef {
                table: table.to_string(),
                column: column.to_string(),
            },
            concept_id: None,
            status: AssetStatus::Inferred,
            confidence: Some(0.5),
            evidence: vec![Evidence {
                kind: "comment".to_string(),
                summary: comment.to_string(),
                source: None,
                score: None,
                data_verified: false,
            }],
            draft: None,
            updated_at: None,
            updated_by: None,
        }
    }

    fn conflict_registry() -> RegistryDocument {
        let mut registry = RegistryDocument::new();
        registry
            .field_mappings
            .push(mapping("orders", "id", "订单号"));
        registry
            .field_mappings
            .push(mapping("order_items", "id", "行号"));
        registry.issues.push(Issue {
            id: "issue_same_name_different_meaning_1".to_string(),
            kind: SAME_NAME_KIND.to_string(),
            severity: "medium".to_string(),
            status: AssetStatus::Pending,
            source: Some("concept_analysis".to_string()),
            evidence: vec![Evidence {
                kind: "summary".to_string(),
                summary: "字段名 id：2 个字段、2 个表、2 种含义、1 个字段对".to_string(),
                source: None,
                score: None,
                data_verified: false,
            }],
        });
        registry
    }

    #[test]
    fn confirming_a_column_resolves_its_conflict_issue_and_moves_group_to_confirmed() {
        let mut registry = conflict_registry();
        let index_before = RegistryIndex::build(Arc::new(registry.clone()));
        let before = index_before.summary("ready", "", "root", None, false, None);
        let before_facets = before.group_facets.expect("facets");
        assert_eq!(before_facets.conflict_groups, 1);
        assert_eq!(before_facets.confirmed_groups, 0);

        let fields = confirm_column(
            &mut registry,
            "id",
            "自增主键",
            "测试员",
            "2026-12-15T08:00:00Z",
        )
        .unwrap();
        assert_eq!(fields, 2);
        assert!(registry
            .field_mappings
            .iter()
            .all(|item| item.status == AssetStatus::Confirmed));
        let issue = &registry.issues[0];
        assert!(dbcanon_core::issue::is_resolved(issue));
        assert!(issue
            .evidence
            .iter()
            .any(|entry| entry.kind == ISSUE_RESOLUTION_KIND));

        let index_after = RegistryIndex::build(Arc::new(registry));
        let after = index_after.summary("ready", "", "root", None, false, None);
        let after_facets = after.group_facets.expect("facets");
        assert_eq!(after_facets.conflict_groups, 0);
        assert_eq!(after_facets.confirmed_groups, 1);
        let page = index_after.page(
            "groups",
            "",
            "confirmed",
            0,
            50,
            ViewContext {
                deferred: &[],
                lang: "zh",
            },
        );
        assert_eq!(page.rows.len(), 1);
        assert_eq!(page.rows[0].name.as_deref(), Some("id"));
        assert_eq!(page.rows[0].status.as_deref(), Some("confirmed"));
    }

    #[test]
    fn batch_confirm_resolves_each_confirmed_conflict_group() {
        let mut registry = conflict_registry();
        let fields = confirm_groups(
            &mut registry,
            &[("id".to_string(), "自增主键".to_string())],
            "测试员",
            "2026-12-15T08:00:00Z",
        );
        assert_eq!(fields, 2);
        assert!(dbcanon_core::issue::is_resolved(&registry.issues[0]));
        let index = RegistryIndex::build(Arc::new(registry));
        let summary = index.summary("ready", "", "root", None, false, None);
        let facets = summary.group_facets.expect("facets");
        assert_eq!(facets.conflict_groups, 0);
        assert_eq!(facets.confirmed_groups, 1);
    }
}
