//! Tauri commands for data standards, dimensional modeling, warehouse audits, and governance scorecards.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_core::annotations::load_annotations_if_present;
use dbcanon_core::governance::load_governance;
use dbcanon_core::modeling::{
    check_models_for_driver, classify_table_role, infer_implicit_relations,
};
use dbcanon_core::project::{ProjectMeta, ProjectPaths};
use dbcanon_core::standards::{lint_standards, load_standards_bundle, save_relations};
use dbcanon_core::warehouse::{audit_warehouse, compute_governance_scorecard};
use dbcanon_export::model_export::{render_dbml, render_mermaid_er_diagram};
use dbcanon_types::standards::{
    CodesetDocument, GlossaryDocument, GovernanceScorecard, InferredRelation, LogicalRelation,
    ModelFinding, ModelRoleAssignment, RelationStatus, RelationsDocument, StandardLintReport,
    StandardsBundle, WarehouseAuditReport,
};
use dbcanon_types::{DbCanonError, DriverKind};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::cache::AppCache;
use crate::command_result;

/// Project root payload for read-only standards and audit commands.
#[derive(Debug, Clone, Deserialize)]
pub struct StandardsProjectInput {
    pub project_root: String,
}

/// Payload for persisting `.dbcanon/glossary.yaml`.
#[derive(Debug, Clone, Deserialize)]
pub struct SaveGlossaryInput {
    pub project_root: String,
    pub glossary: GlossaryDocument,
}

/// Payload for persisting `.dbcanon/codesets.yaml`.
#[derive(Debug, Clone, Deserialize)]
pub struct SaveCodesetsInput {
    pub project_root: String,
    pub codesets: CodesetDocument,
}

/// Payload for initializing a built-in standards pack.
#[derive(Debug, Clone, Deserialize)]
pub struct InitStandardsPackInput {
    pub project_root: String,
    pub pack: String,
}

/// Payload for inspecting dimensional modeling metadata for one table.
#[derive(Debug, Clone, Deserialize)]
pub struct TableModelingInput {
    pub project_root: String,
    pub table: String,
}

/// Dimensional modeling details returned for a single table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableModelingView {
    pub table: String,
    pub role: Option<ModelRoleAssignment>,
    pub grain_columns: Vec<String>,
    pub confirmed_relations: Vec<LogicalRelation>,
    pub inferred_relations: Vec<InferredRelation>,
    pub findings: Vec<ModelFinding>,
}

/// Payload for confirming or rejecting an inferred logical relation in `.dbcanon/relations.yaml`.
#[derive(Debug, Clone, Deserialize)]
pub struct ConfirmLogicalRelationInput {
    pub project_root: String,
    pub from_table: String,
    pub from_column: String,
    pub to_table: String,
    pub to_column: String,
    #[serde(default)]
    pub cardinality: Option<String>,
    pub status: RelationStatus,
    #[serde(default)]
    pub note: Option<String>,
}

/// Payload for rendering a Mermaid ER or DBML model diagram.
#[derive(Debug, Clone, Deserialize)]
pub struct ExportModelDiagramInput {
    pub project_root: String,
    pub format: String,
    #[serde(default)]
    pub layer: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
}

fn require_project_root(raw: &str) -> Result<PathBuf, DbCanonError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "project root is required".to_string(),
        ));
    }
    Ok(PathBuf::from(trimmed))
}

fn load_annotations_map(root: &Path) -> BTreeMap<(String, String), String> {
    let paths = ProjectPaths::new(root);
    let mut map = BTreeMap::new();
    if let Ok(entries) = load_annotations_if_present(&paths.annotations_path()) {
        for entry in entries {
            if let (Some(col), Some(comment)) = (entry.column, entry.comment) {
                let trimmed = comment.trim();
                if !trimmed.is_empty() {
                    map.insert((entry.table, col), trimmed.to_string());
                }
            }
        }
    }
    map
}

fn load_project_driver(root: &Path) -> Option<DriverKind> {
    let meta_path = ProjectPaths::new(root).meta_path();
    let raw = fs::read_to_string(meta_path).ok()?;
    let meta: ProjectMeta = serde_json::from_str(&raw).ok()?;
    Some(meta.db_type)
}

fn lineage_edges_from_cache(cache: &AppCache, root: &Path) -> Vec<(String, String)> {
    let graphs = cache.get_or_load_lineage_graphs(root);
    let mut edges = BTreeSet::new();
    for graph in graphs.iter() {
        let node_names: BTreeMap<&str, &str> = graph
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.name.as_str()))
            .collect();
        for edge in &graph.edges {
            if let (Some(src), Some(dst)) = (
                node_names.get(edge.source_node_id.as_str()),
                node_names.get(edge.target_node_id.as_str()),
            ) {
                edges.insert(((*src).to_string(), (*dst).to_string()));
            }
        }
    }
    edges.into_iter().collect()
}

fn confirm_logical_relation_sync(
    input: ConfirmLogicalRelationInput,
) -> Result<RelationsDocument, DbCanonError> {
    let root = require_project_root(&input.project_root)?;
    let from_table = input.from_table.trim();
    let from_column = input.from_column.trim();
    let to_table = input.to_table.trim();
    let to_column = input.to_column.trim();
    if from_table.is_empty()
        || from_column.is_empty()
        || to_table.is_empty()
        || to_column.is_empty()
    {
        return Err(DbCanonError::InvalidInput(
            "from_table, from_column, to_table, and to_column are required".to_string(),
        ));
    }
    let cardinality = input
        .cardinality
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("n:1")
        .to_string();
    let mut bundle = load_standards_bundle(&root)?;
    if let Some(existing) = bundle.relations.relations.iter_mut().find(|r| {
        r.from_table.eq_ignore_ascii_case(from_table)
            && r.from_column.eq_ignore_ascii_case(from_column)
            && r.to_table.eq_ignore_ascii_case(to_table)
            && r.to_column.eq_ignore_ascii_case(to_column)
    }) {
        existing.cardinality = cardinality;
        existing.status = input.status;
        existing.note = input.note;
    } else {
        bundle.relations.relations.push(LogicalRelation {
            from_table: from_table.to_string(),
            from_column: from_column.to_string(),
            to_table: to_table.to_string(),
            to_column: to_column.to_string(),
            cardinality,
            status: input.status,
            note: input.note,
        });
    }
    bundle.relations.normalize_sorted();
    save_relations(&root, &bundle.relations)?;
    Ok(bundle.relations)
}

fn export_model_diagram_sync(
    cache: &AppCache,
    input: ExportModelDiagramInput,
) -> Result<String, DbCanonError> {
    let root = require_project_root(&input.project_root)?;
    let snapshot = cache.get_or_load_annotated_snapshot(&root)?;
    let bundle = load_standards_bundle(&root)?;
    let layer = input
        .layer
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let domain = input
        .domain
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match input.format.trim().to_ascii_lowercase().as_str() {
        "mermaid" => Ok(render_mermaid_er_diagram(
            &snapshot.catalog,
            &bundle.relations,
            layer,
            domain,
        )),
        "dbml" => Ok(render_dbml(
            &snapshot.catalog,
            &bundle.relations,
            layer,
            domain,
        )),
        other => Err(DbCanonError::InvalidInput(format!(
            "unsupported model diagram format '{other}'; expected mermaid or dbml"
        ))),
    }
}

/// Loads all `.dbcanon/*.yaml` standards contracts for a project.
#[tauri::command]
pub fn get_standards_bundle(input: StandardsProjectInput) -> Result<StandardsBundle, String> {
    command_result(|| {
        let root = require_project_root(&input.project_root)?;
        load_standards_bundle(&root)
    })
}

/// Persists `.dbcanon/glossary.yaml` with deterministic sorting.
#[tauri::command]
pub fn save_glossary(input: SaveGlossaryInput) -> Result<String, String> {
    command_result(|| {
        let root = require_project_root(&input.project_root)?;
        let path = dbcanon_core::standards::save_glossary(&root, &input.glossary)?;
        Ok(path.to_string_lossy().to_string())
    })
}

/// Persists `.dbcanon/codesets.yaml` with deterministic sorting.
#[tauri::command]
pub fn save_codesets(input: SaveCodesetsInput) -> Result<String, String> {
    command_result(|| {
        let root = require_project_root(&input.project_root)?;
        let path = dbcanon_core::standards::save_codesets(&root, &input.codesets)?;
        Ok(path.to_string_lossy().to_string())
    })
}

/// Initializes a starter standards pack under `.dbcanon/`.
#[tauri::command]
pub fn init_standards_pack(input: InitStandardsPackInput) -> Result<Vec<String>, String> {
    command_result(|| {
        let root = require_project_root(&input.project_root)?;
        let paths = dbcanon_core::standards::init_standards_pack(&root, &input.pack)?;
        Ok(paths
            .into_iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect())
    })
}

/// Runs standards linting against the project's annotated snapshot and `.dbcanon/*.yaml` contracts.
#[tauri::command]
pub fn run_standard_lint(
    cache: State<'_, AppCache>,
    input: StandardsProjectInput,
) -> Result<StandardLintReport, String> {
    command_result(|| {
        let root = require_project_root(&input.project_root)?;
        let snapshot = cache.get_or_load_annotated_snapshot(&root)?;
        let annotations = load_annotations_map(&root);
        let bundle = load_standards_bundle(&root)?;
        let ann_opt = if annotations.is_empty() {
            None
        } else {
            Some(&annotations)
        };
        Ok(lint_standards(&snapshot.catalog, ann_opt, &bundle))
    })
}

/// Computes warehouse layering, reverse-dependency, cycle, naming, and bus-matrix audit results.
#[tauri::command]
pub fn get_warehouse_audit(
    cache: State<'_, AppCache>,
    input: StandardsProjectInput,
) -> Result<WarehouseAuditReport, String> {
    command_result(|| {
        let root = require_project_root(&input.project_root)?;
        let snapshot = cache.get_or_load_annotated_snapshot(&root)?;
        let lineage_edges = lineage_edges_from_cache(&cache, &root);
        let bundle = load_standards_bundle(&root)?;
        let paths = ProjectPaths::new(&root);
        let governance = load_governance(&paths.governance_path())?;
        let annotations = load_annotations_map(&root);
        let ann_opt = if annotations.is_empty() {
            None
        } else {
            Some(&annotations)
        };
        Ok(audit_warehouse(
            &snapshot.catalog,
            &lineage_edges,
            &bundle,
            &governance,
            ann_opt,
        ))
    })
}

/// Computes the 6-dimension governance scorecard for a project.
#[tauri::command]
pub fn get_governance_scorecard(
    cache: State<'_, AppCache>,
    input: StandardsProjectInput,
) -> Result<GovernanceScorecard, String> {
    command_result(|| {
        let root = require_project_root(&input.project_root)?;
        let snapshot = cache.get_or_load_annotated_snapshot(&root)?;
        let lineage_edges = lineage_edges_from_cache(&cache, &root);
        let bundle = load_standards_bundle(&root)?;
        let paths = ProjectPaths::new(&root);
        let governance = load_governance(&paths.governance_path())?;
        let annotations = load_annotations_map(&root);
        let driver = load_project_driver(&root);
        let ann_opt = if annotations.is_empty() {
            None
        } else {
            Some(&annotations)
        };
        let lint_report = lint_standards(&snapshot.catalog, ann_opt, &bundle);
        let model_report = check_models_for_driver(&snapshot.catalog, &bundle, driver);
        let warehouse_report = audit_warehouse(
            &snapshot.catalog,
            &lineage_edges,
            &bundle,
            &governance,
            ann_opt,
        );
        Ok(compute_governance_scorecard(
            &snapshot.catalog,
            &lint_report,
            &model_report,
            &warehouse_report,
            &governance,
            &lineage_edges,
            ann_opt,
        ))
    })
}

/// Returns dimensional modeling role, grain, relations, and findings for a single table.
#[tauri::command]
pub fn get_table_modeling(
    cache: State<'_, AppCache>,
    input: TableModelingInput,
) -> Result<TableModelingView, String> {
    command_result(|| {
        let root = require_project_root(&input.project_root)?;
        let table_name = input.table.trim();
        if table_name.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "table name is required".to_string(),
            ));
        }
        let snapshot = cache.get_or_load_annotated_snapshot(&root)?;
        let bundle = load_standards_bundle(&root)?;
        let driver = load_project_driver(&root);
        let role = snapshot
            .catalog
            .tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(table_name))
            .map(|meta| classify_table_role(meta, &bundle.relations));
        let grain_columns = bundle
            .relations
            .grains
            .iter()
            .find(|g| g.table.eq_ignore_ascii_case(table_name))
            .map(|g| g.grain_columns.clone())
            .unwrap_or_default();
        let confirmed_relations = bundle
            .relations
            .relations
            .iter()
            .filter(|r| {
                r.from_table.eq_ignore_ascii_case(table_name)
                    || r.to_table.eq_ignore_ascii_case(table_name)
            })
            .cloned()
            .collect();
        let inferred_relations = infer_implicit_relations(&snapshot.catalog, &bundle.relations)
            .into_iter()
            .filter(|r| {
                r.from_table.eq_ignore_ascii_case(table_name)
                    || r.to_table.eq_ignore_ascii_case(table_name)
            })
            .collect();
        let findings = check_models_for_driver(&snapshot.catalog, &bundle, driver)
            .findings
            .into_iter()
            .filter(|f| f.table.eq_ignore_ascii_case(table_name))
            .collect();
        Ok(TableModelingView {
            table: table_name.to_string(),
            role,
            grain_columns,
            confirmed_relations,
            inferred_relations,
            findings,
        })
    })
}

/// Marks an inferred or logical relation as `confirmed` or `rejected` in `.dbcanon/relations.yaml`.
#[tauri::command]
pub fn confirm_logical_relation(
    input: ConfirmLogicalRelationInput,
) -> Result<RelationsDocument, String> {
    command_result(|| confirm_logical_relation_sync(input))
}

/// Exports the project's catalog and confirmed logical relations as Mermaid ER or DBML text.
#[tauri::command]
pub fn export_model_diagram(
    cache: State<'_, AppCache>,
    input: ExportModelDiagramInput,
) -> Result<String, String> {
    command_result(|| export_model_diagram_sync(&cache, input))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{Catalog, ColumnMeta, ForeignKeys, ScanSnapshot, TableMeta};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_project(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("dbcanon-desktop-std-{label}-{nonce}"));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn confirm_logical_relation_and_export_diagram_work() {
        let root = make_temp_project("rel");
        let snap = ScanSnapshot {
            catalog: Catalog {
                tables: vec![
                    TableMeta {
                        name: "dwd_order_di".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![
                            ColumnMeta {
                                name: "order_id".to_string(),
                                data_type: "bigint".to_string(),
                                nullable: false,
                                comment: None,
                                primary_key: true,
                                unique: true,
                                comment_source: None,
                            },
                            ColumnMeta {
                                name: "user_id".to_string(),
                                data_type: "bigint".to_string(),
                                nullable: false,
                                comment: None,
                                primary_key: false,
                                unique: false,
                                comment_source: None,
                            },
                        ],
                    },
                    TableMeta {
                        name: "dim_user_df".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![ColumnMeta {
                            name: "user_id".to_string(),
                            data_type: "bigint".to_string(),
                            nullable: false,
                            comment: None,
                            primary_key: true,
                            unique: true,
                            comment_source: None,
                        }],
                    },
                ],
                foreign_keys: ForeignKeys::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        fs::write(
            ProjectPaths::new(&root).snapshot_path(),
            serde_json::to_string_pretty(&snap).unwrap(),
        )
        .unwrap();

        let saved = confirm_logical_relation_sync(ConfirmLogicalRelationInput {
            project_root: root.to_string_lossy().to_string(),
            from_table: "dwd_order_di".to_string(),
            from_column: "user_id".to_string(),
            to_table: "dim_user_df".to_string(),
            to_column: "user_id".to_string(),
            cardinality: Some("n:1".to_string()),
            status: RelationStatus::Confirmed,
            note: Some("reviewed".to_string()),
        })
        .unwrap();
        assert_eq!(saved.relations.len(), 1);
        assert_eq!(saved.relations[0].status, RelationStatus::Confirmed);

        let cache = AppCache::default();
        let mermaid = export_model_diagram_sync(
            &cache,
            ExportModelDiagramInput {
                project_root: root.to_string_lossy().to_string(),
                format: "mermaid".to_string(),
                layer: None,
                domain: None,
            },
        )
        .unwrap();
        assert!(mermaid.contains("erDiagram"));

        let dbml = export_model_diagram_sync(
            &cache,
            ExportModelDiagramInput {
                project_root: root.to_string_lossy().to_string(),
                format: "dbml".to_string(),
                layer: None,
                domain: None,
            },
        )
        .unwrap();
        assert!(dbml.contains("Table "));

        let _ = fs::remove_dir_all(&root);
    }
}
