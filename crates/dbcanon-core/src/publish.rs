use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use dbcanon_export::knowledge::{
    render_knowledge_with_semantics, FieldSemantic, KnowledgeBundle, SemanticMap, KNOWLEDGE_DIR,
};
use dbcanon_export::registry::RegistryDocument;
use dbcanon_types::time::now_iso8601;
use dbcanon_types::{AssetStatus, Catalog, DbCanonError, ExportLang, ScanSnapshot};

use crate::assets::{analyze_gaps, render_gaps_markdown};
use crate::issue::{is_resolved, resolution_note};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishOutcome {
    pub directory: PathBuf,
    pub files: Vec<PathBuf>,
    pub confirmed_fields: usize,
    pub resolved_issues: usize,
    pub open_issues: usize,
    pub notes: Vec<String>,
}

pub fn knowledge_dir(project_root: &Path) -> PathBuf {
    project_root.join(KNOWLEDGE_DIR)
}

fn field_ref(text: &str, known: &HashSet<(String, String)>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for token in text.split(|c: char| {
        c.is_whitespace() || "，。；、（）()【】[]{}:：,;".contains(c)
    }) {
        let Some((table, column)) = token.split_once('.') else {
            continue;
        };
        let table = table.trim();
        let column = column.trim();
        if table.is_empty() || column.is_empty() {
            continue;
        }
        let key = (table.to_string(), column.to_string());
        if known.contains(&key) && !out.contains(&key) {
            out.push(key);
        }
    }
    out
}

pub fn build_semantics(registry: &RegistryDocument, catalog: &Catalog) -> SemanticMap {
    let names: HashMap<&str, &str> = registry
        .concepts
        .iter()
        .map(|concept| (concept.id.as_str(), concept.name.as_str()))
        .collect();
    let mut semantics: SemanticMap = BTreeMap::new();
    for mapping in &registry.field_mappings {
        if mapping.status != AssetStatus::Confirmed {
            continue;
        }
        let Some(concept_id) = mapping.concept_id.as_deref() else {
            continue;
        };
        let concept = names
            .get(concept_id)
            .map(|name| (*name).to_string())
            .unwrap_or_else(|| concept_id.to_string());
        semantics.insert(
            (mapping.field.table.clone(), mapping.field.column.clone()),
            FieldSemantic {
                concept: Some(concept),
                concept_id: Some(concept_id.to_string()),
                note: None,
            },
        );
    }
    let known: HashSet<(String, String)> = catalog
        .tables
        .iter()
        .flat_map(|table| {
            table
                .columns
                .iter()
                .map(|column| (table.name.clone(), column.name.clone()))
        })
        .collect();
    for issue in &registry.issues {
        if !is_resolved(issue) {
            continue;
        }
        let Some(note) = resolution_note(issue) else {
            continue;
        };
        for key in field_ref(&note, &known) {
            let entry = semantics.entry(key).or_default();
            if entry.note.is_none() {
                entry.note = Some(note.clone());
            }
        }
    }
    semantics
}

fn open_issue_count(registry: &RegistryDocument) -> usize {
    registry
        .issues
        .iter()
        .filter(|issue| !is_resolved(issue))
        .count()
}

fn resolved_issue_count(registry: &RegistryDocument) -> usize {
    registry
        .issues
        .iter()
        .filter(|issue| is_resolved(issue))
        .count()
}

fn gaps_markdown_adjusted(
    snapshot: &ScanSnapshot,
    registry: &RegistryDocument,
    include_temporary: bool,
) -> String {
    let mut scoped = registry.clone();
    scoped.issues.retain(|issue| !is_resolved(issue));
    let gaps = analyze_gaps(snapshot, &scoped, include_temporary);
    let mut markdown = render_gaps_markdown(&gaps, snapshot, include_temporary);
    let resolved: Vec<&dbcanon_types::Issue> = registry
        .issues
        .iter()
        .filter(|issue| is_resolved(issue))
        .collect();
    if resolved.is_empty() {
        return markdown;
    }
    markdown.push_str("\n## 已处置的语义冲突\n\n");
    markdown.push_str("这些问题已由人给出处置，从缺口清单移出，备注随知识库一起发布。\n\n");
    for issue in resolved {
        let note = resolution_note(issue).unwrap_or_default();
        markdown.push_str(&format!(
            "- {} {}（{}）：{}\n",
            issue.kind,
            issue.id,
            issue.severity,
            note
        ));
    }
    markdown
}

fn staged_directory(root: &Path) -> Result<PathBuf, DbCanonError> {
    let parent = root.parent().ok_or_else(|| {
        DbCanonError::InvalidInput(format!("knowledge directory has no parent: {}", root.display()))
    })?;
    fs::create_dir_all(parent).map_err(|error| DbCanonError::Io(error.to_string()))?;
    let name = root
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "knowledge".to_string());
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or(0);
    Ok(parent.join(format!(
        "{name}.staging.{}.{}",
        std::process::id(),
        nanos
    )))
}

fn write_staged(root: &Path, bundle: &KnowledgeBundle) -> Result<Vec<PathBuf>, DbCanonError> {
    let staging = staged_directory(root)?;
    if staging.exists() {
        fs::remove_dir_all(&staging).map_err(|error| DbCanonError::Io(error.to_string()))?;
    }
    fs::create_dir_all(&staging).map_err(|error| DbCanonError::Io(error.to_string()))?;
    for (name, content) in &bundle.files {
        let path = staging.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| DbCanonError::Io(error.to_string()))?;
        }
        fs::write(&path, content).map_err(|error| DbCanonError::Io(error.to_string()))?;
    }
    if root.exists() {
        fs::remove_dir_all(root).map_err(|error| DbCanonError::Io(error.to_string()))?;
    }
    fs::rename(&staging, root).map_err(|error| DbCanonError::Io(error.to_string()))?;
    let mut files: Vec<PathBuf> = bundle
        .files
        .iter()
        .map(|(name, _)| root.join(name))
        .collect();
    files.sort();
    Ok(files)
}

pub fn publish_knowledge(
    project_root: &Path,
    snapshot: &ScanSnapshot,
    registry: &RegistryDocument,
    source_label: &str,
    include_temporary: bool,
) -> Result<PublishOutcome, DbCanonError> {
    publish_knowledge_with_lang(
        project_root,
        snapshot,
        registry,
        source_label,
        include_temporary,
        ExportLang::En,
    )
}

pub fn publish_knowledge_with_lang(
    project_root: &Path,
    snapshot: &ScanSnapshot,
    registry: &RegistryDocument,
    source_label: &str,
    include_temporary: bool,
    lang: ExportLang,
) -> Result<PublishOutcome, DbCanonError> {
    let _ = lang;
    let catalog = &snapshot.catalog;
    let semantics = build_semantics(registry, catalog);
    let confirmed_fields = semantics.len();
    let gaps_markdown = gaps_markdown_adjusted(snapshot, registry, include_temporary);
    let bundle = render_knowledge_with_semantics(
        catalog,
        &gaps_markdown,
        source_label,
        &now_iso8601(),
        &semantics,
    );
    let directory = knowledge_dir(project_root);
    let files = write_staged(&directory, &bundle)?;
    let mut notes = bundle.notes;
    notes.push(format!(
        "已确认口径 {} 个字段，已处置冲突 {} 个，仍待处置 {} 个",
        confirmed_fields,
        resolved_issue_count(registry),
        open_issue_count(registry)
    ));
    Ok(PublishOutcome {
        directory,
        files,
        confirmed_fields,
        resolved_issues: resolved_issue_count(registry),
        open_issues: open_issue_count(registry),
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{ColumnMeta, ColumnRef, Concept, Evidence, FieldMapping, Issue, TableMeta};

    fn column(name: &str) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: "BIGINT".to_string(),
            nullable: false,
            comment: Some("注释".to_string()),
            primary_key: false,
            unique: false,
            comment_source: None,
        }
    }

    fn snapshot() -> ScanSnapshot {
        ScanSnapshot {
            catalog: Catalog {
                tables: vec![
                    TableMeta {
                        name: "orders".to_string(),
                        kind: "table".to_string(),
                        comment: Some("订单".to_string()),
                        columns: vec![column("amount")],
                    },
                    TableMeta {
                        name: "refunds".to_string(),
                        kind: "table".to_string(),
                        comment: Some("退款".to_string()),
                        columns: vec![column("amount")],
                    },
                ],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        }
    }

    fn registry_with(mapping_status: AssetStatus, issue_resolved: bool) -> RegistryDocument {
        let mut registry = RegistryDocument::new();
        registry.concepts.push(Concept {
            id: "concept_amount".to_string(),
            name: "订单金额".to_string(),
            kind: "measure".to_string(),
            entity: None,
            definition: None,
            aliases: Vec::new(),
            status: mapping_status,
            confidence: None,
        });
        registry.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "orders".to_string(),
                column: "amount".to_string(),
            },
            concept_id: Some("concept_amount".to_string()),
            status: mapping_status,
            confidence: None,
            evidence: Vec::new(),
        });
        let mut issue = Issue {
            id: "issue_metric_conflict_1".to_string(),
            kind: "metric_conflict".to_string(),
            severity: "medium".to_string(),
            evidence: vec![Evidence {
                kind: "expression".to_string(),
                summary: "SUM(amount) @ orders (monthly)".to_string(),
                source: Some("monthly".to_string()),
                score: None,
                data_verified: false,
            }],
            status: AssetStatus::Conflict,
            source: Some("monthly".to_string()),
        };
        if issue_resolved {
            issue.status = AssetStatus::Confirmed;
            issue.evidence.push(Evidence {
                kind: crate::issue::KIND_ISSUE_RESOLUTION.to_string(),
                summary: "以第一个口径为准：orders.amount 为订单金额".to_string(),
                source: Some(crate::issue::SOURCE_MANUAL.to_string()),
                score: None,
                data_verified: false,
            });
        }
        registry.issues.push(issue);
        registry
    }

    fn temp_root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "dbcanon-publish-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn semantics_only_carry_confirmed_mappings_and_resolution_notes() {
        let snapshot = snapshot();
        let registry = registry_with(AssetStatus::Pending, false);
        assert!(build_semantics(&registry, &snapshot.catalog).is_empty());
        let confirmed = registry_with(AssetStatus::Confirmed, true);
        let semantics = build_semantics(&confirmed, &snapshot.catalog);
        let entry = semantics
            .get(&("orders".to_string(), "amount".to_string()))
            .unwrap();
        assert_eq!(entry.concept.as_deref(), Some("订单金额"));
        assert!(entry.note.as_deref().unwrap().contains("以第一个口径为准"));
    }

    #[test]
    fn publishing_writes_dictionary_and_table_semantics_together() {
        let root = temp_root("bundle");
        let snapshot = snapshot();
        let registry = registry_with(AssetStatus::Confirmed, true);
        let outcome = publish_knowledge(&root, &snapshot, &registry, "test", false).unwrap();
        assert!(outcome.directory.ends_with("knowledge"));
        let dictionary = fs::read_to_string(outcome.directory.join("dictionary.md")).unwrap();
        assert!(dictionary.contains("已确认口径"));
        assert!(dictionary.contains("订单金额"));
        let table = fs::read_to_string(outcome.directory.join("tables").join("orders.md")).unwrap();
        assert!(table.contains("已确认口径"));
        assert!(table.contains("订单金额"));
        let refunds = fs::read_to_string(outcome.directory.join("tables").join("refunds.md")).unwrap();
        assert!(!refunds.contains("订单金额"));
        let gaps = fs::read_to_string(outcome.directory.join("gaps.md")).unwrap();
        assert!(gaps.contains("已处置的语义冲突"));
        assert_eq!(outcome.confirmed_fields, 1);
        assert_eq!(outcome.resolved_issues, 1);
        assert_eq!(outcome.open_issues, 0);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn publishing_replaces_stale_table_documents() {
        let root = temp_root("replace");
        let snapshot = snapshot();
        let registry = registry_with(AssetStatus::Confirmed, false);
        let first = publish_knowledge(&root, &snapshot, &registry, "test", false).unwrap();
        fs::write(first.directory.join("tables").join("ghost.md"), "stale").unwrap();
        let second = publish_knowledge(&root, &snapshot, &registry, "test", false).unwrap();
        assert!(!second.directory.join("tables").join("ghost.md").exists());
        let staged: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("knowledge.staging")
            })
            .collect();
        assert!(staged.is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn publishing_round_trips_through_the_importer() {
        let root = temp_root("roundtrip");
        let snapshot = snapshot();
        let registry = registry_with(AssetStatus::Confirmed, true);
        let outcome = publish_knowledge(&root, &snapshot, &registry, "test", false).unwrap();
        let parsed = dbcanon_export::knowledge::parse_knowledge(&outcome.directory).unwrap();
        assert_eq!(
            parsed.catalog.tables.len(),
            snapshot.catalog.tables.len()
        );
        fs::remove_dir_all(&root).unwrap();
    }
}