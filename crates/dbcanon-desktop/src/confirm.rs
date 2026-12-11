use std::collections::HashMap;

use dbcanon_export::registry::RegistryDocument;
use dbcanon_types::{AssetStatus, Concept, DbCanonError, Evidence};

pub const CONFIRM_KIND: &str = "manual_confirmation";
pub const ACTOR_KIND: &str = "manual_confirmation_actor";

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
    }
    fields
}
