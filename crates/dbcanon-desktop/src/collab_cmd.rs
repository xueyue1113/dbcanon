//! Tauri commands for governance split/merge workflows, rulepack initialization, and environment diffs.

use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_core::custom_rules::parse_rulepack_yaml;
use dbcanon_core::federation::{
    diff_environments, render_environment_diff_markdown, FederatedSource,
};
use dbcanon_core::governance::{load_governance, save_governance};
use dbcanon_core::governance_split::{
    detect_conflict_markers, load_split_governance_dir, write_split_governance_dir,
};
use dbcanon_core::project::ProjectPaths;
use dbcanon_types::DbCanonError;
use serde::{Deserialize, Serialize};

const SPLIT_DIR_NAME: &str = "governance.d";

/// Input payload for inspecting a project's split governance status.
#[derive(Debug, Clone, Deserialize)]
pub struct GovernanceSplitStatusInput {
    pub project_root: String,
}

/// Snapshot of single-file vs split `governance.d` status and conflict markers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GovernanceSplitStatusView {
    pub split_dir: String,
    pub split_exists: bool,
    pub split_file_count: usize,
    pub has_single_file: bool,
    pub conflict_files: Vec<String>,
    pub tables_in_single: usize,
    pub tables_in_split: usize,
}

/// Input payload for splitting `governance.yaml` into `governance.d/`.
#[derive(Debug, Clone, Deserialize)]
pub struct GovernanceSplitApplyInput {
    pub project_root: String,
}

/// Summary returned after writing split governance files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GovernanceSplitApplyView {
    pub split_dir: String,
    pub written_files: Vec<String>,
    pub table_count: usize,
}

/// Input payload for merging `governance.d/` back into `governance.yaml`.
#[derive(Debug, Clone, Deserialize)]
pub struct GovernanceMergeApplyInput {
    pub project_root: String,
}

/// Summary returned after merging split governance files into `governance.yaml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GovernanceMergeApplyView {
    pub governance_path: String,
    pub table_count: usize,
    pub column_count: usize,
}

/// Input payload for initializing a built-in Policy-as-Code rulepack preset.
#[derive(Debug, Clone, Deserialize)]
pub struct PolicyInitRulesInput {
    pub project_root: String,
    pub preset: String,
    #[serde(default)]
    pub overwrite: Option<bool>,
}

/// Summary returned after initializing (or skipping) a rulepack preset file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyInitRulesView {
    pub path: String,
    pub preset: String,
    pub rule_count: usize,
    pub wrote: bool,
}

/// Input payload for comparing two project snapshots as federated environments.
#[derive(Debug, Clone, Deserialize)]
pub struct FederationDiffEnvsInput {
    pub from_project_root: String,
    pub to_project_root: String,
    #[serde(default)]
    pub from_label: Option<String>,
    #[serde(default)]
    pub to_label: Option<String>,
}

/// Column type change detail between two federated environments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FederationTypeChangeView {
    pub column: String,
    pub from_type: String,
    pub to_type: String,
}

/// Per-table column drift summary between two federated environments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FederationTableDriftView {
    pub table: String,
    pub added_columns: Vec<String>,
    pub removed_columns: Vec<String>,
    pub type_changes: Vec<FederationTypeChangeView>,
}

/// Rendered environment schema diff report returned to the desktop UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FederationEnvDiffView {
    pub from_label: String,
    pub to_label: String,
    pub added_tables: Vec<String>,
    pub removed_tables: Vec<String>,
    pub modified_tables: Vec<FederationTableDriftView>,
    pub summary_line: String,
    pub markdown: String,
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

fn is_yaml_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("yaml") || ext.eq_ignore_ascii_case("yml"))
        .unwrap_or(false)
}

fn collect_yaml_files_recursive(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_yaml_files_recursive(root, &path, out);
        } else if path.is_file() && is_yaml_file(&path) {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, path));
        }
    }
}

fn governance_split_status_sync(
    input: GovernanceSplitStatusInput,
) -> Result<GovernanceSplitStatusView, String> {
    let root = require_project_root(&input.project_root).map_err(|err| err.to_string())?;
    let paths = ProjectPaths::new(&root);
    let governance_path = paths.governance_path();
    let split_dir = root.join(SPLIT_DIR_NAME);
    let split_exists = split_dir.is_dir();
    let has_single_file = governance_path.is_file();

    let mut yaml_files = Vec::new();
    if split_exists {
        collect_yaml_files_recursive(&split_dir, &split_dir, &mut yaml_files);
        yaml_files.sort_by(|a, b| a.0.cmp(&b.0));
    }

    let mut conflict_files = Vec::new();
    for (rel, path) in &yaml_files {
        if let Ok(content) = fs::read_to_string(path) {
            if !detect_conflict_markers(&content).is_empty() {
                conflict_files.push(rel.clone());
            }
        }
    }

    let tables_in_single = if has_single_file {
        load_governance(&governance_path)
            .map(|doc| doc.tables.len())
            .unwrap_or(0)
    } else {
        0
    };

    let tables_in_split = if split_exists && conflict_files.is_empty() {
        load_split_governance_dir(&split_dir)
            .map(|doc| doc.tables.len())
            .unwrap_or(0)
    } else {
        0
    };

    Ok(GovernanceSplitStatusView {
        split_dir: split_dir.to_string_lossy().into_owned(),
        split_exists,
        split_file_count: yaml_files.len(),
        has_single_file,
        conflict_files,
        tables_in_single,
        tables_in_split,
    })
}

fn governance_split_apply_sync(
    input: GovernanceSplitApplyInput,
) -> Result<GovernanceSplitApplyView, String> {
    let root = require_project_root(&input.project_root).map_err(|err| err.to_string())?;
    let paths = ProjectPaths::new(&root);
    let doc = paths.load_governance().map_err(|err| err.to_string())?;
    let table_count = doc.tables.len();
    let split_dir = root.join(SPLIT_DIR_NAME);
    let written_files = write_split_governance_dir(&split_dir, &doc)?;

    Ok(GovernanceSplitApplyView {
        split_dir: split_dir.to_string_lossy().into_owned(),
        written_files,
        table_count,
    })
}

fn governance_merge_apply_sync(
    input: GovernanceMergeApplyInput,
) -> Result<GovernanceMergeApplyView, String> {
    let root = require_project_root(&input.project_root).map_err(|err| err.to_string())?;
    let paths = ProjectPaths::new(&root);
    let split_dir = root.join(SPLIT_DIR_NAME);
    let doc = load_split_governance_dir(&split_dir)?;
    let table_count = doc.tables.len();
    let column_count = doc.tables.values().map(|table| table.columns.len()).sum();
    let governance_path = paths.governance_path();
    save_governance(&governance_path, &doc).map_err(|err| err.to_string())?;

    Ok(GovernanceMergeApplyView {
        governance_path: governance_path.to_string_lossy().into_owned(),
        table_count,
        column_count,
    })
}

fn resolve_rulepack_preset(
    raw: &str,
) -> Result<(&'static str, &'static str, &'static str), String> {
    let key = raw.trim().to_ascii_lowercase();
    match key.as_str() {
        "dw" => Ok((
            "dw",
            "dw-standard.yaml",
            include_str!("../../../examples/rulepacks/dw-standard.yaml"),
        )),
        "finance" => Ok((
            "finance",
            "finance-compliance.yaml",
            include_str!("../../../examples/rulepacks/finance-compliance.yaml"),
        )),
        "ecommerce" => Ok((
            "ecommerce",
            "ecommerce-dw.yaml",
            include_str!("../../../examples/rulepacks/ecommerce-dw.yaml"),
        )),
        "pii" => Ok((
            "pii",
            "pii-strict.yaml",
            include_str!("../../../examples/rulepacks/pii-strict.yaml"),
        )),
        _ => Err(format!(
            "unknown rulepack preset `{raw}` (expected one of: dw, finance, ecommerce, pii)"
        )),
    }
}

fn policy_init_rules_sync(input: PolicyInitRulesInput) -> Result<PolicyInitRulesView, String> {
    let root = require_project_root(&input.project_root).map_err(|err| err.to_string())?;
    let (preset, filename, yaml) = resolve_rulepack_preset(&input.preset)?;
    let parsed = parse_rulepack_yaml(yaml)?;
    let rule_count = parsed.rules.len();
    let target_dir = root.join(".dbcanon").join("rules");
    let target_path = target_dir.join(filename);

    if target_path.exists() && !input.overwrite.unwrap_or(false) {
        return Ok(PolicyInitRulesView {
            path: target_path.to_string_lossy().into_owned(),
            preset: preset.to_string(),
            rule_count,
            wrote: false,
        });
    }

    fs::create_dir_all(&target_dir)
        .map_err(|err| format!("failed to create {}: {err}", target_dir.display()))?;
    fs::write(&target_path, yaml)
        .map_err(|err| format!("failed to write {}: {err}", target_path.display()))?;

    Ok(PolicyInitRulesView {
        path: target_path.to_string_lossy().into_owned(),
        preset: preset.to_string(),
        rule_count,
        wrote: true,
    })
}

fn default_env_label(root: &Path, fallback: &str) -> String {
    root.file_name()
        .and_then(|name| name.to_str())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

fn load_federated_source(
    project_root: &str,
    label_override: Option<&str>,
    fallback_label: &str,
) -> Result<FederatedSource, String> {
    let root = require_project_root(project_root).map_err(|err| err.to_string())?;
    let paths = ProjectPaths::new(&root);
    let snapshot = paths.annotated_snapshot().map_err(|err| err.to_string())?;
    let env_name = label_override
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| default_env_label(&root, fallback_label));
    let engine = paths
        .load_meta()
        .map(|meta| meta.db_type.as_str().to_string())
        .unwrap_or_else(|_| "unknown".to_string());
    let database = paths
        .load_connection()
        .ok()
        .and_then(|conn| conn.config.database)
        .unwrap_or_default();

    Ok(FederatedSource {
        env_name,
        engine,
        database,
        snapshot,
    })
}

fn federation_diff_envs_sync(
    input: FederationDiffEnvsInput,
) -> Result<FederationEnvDiffView, String> {
    let from = load_federated_source(
        &input.from_project_root,
        input.from_label.as_deref(),
        "from",
    )?;
    let to = load_federated_source(&input.to_project_root, input.to_label.as_deref(), "to")?;
    let report = diff_environments(&from, &to);
    let markdown = render_environment_diff_markdown(&report);

    let mut added_tables = Vec::new();
    let mut removed_tables = Vec::new();
    let mut modified_tables = Vec::new();

    for drift in report.drifts {
        match drift.status.as_str() {
            "added" => added_tables.push(drift.table),
            "removed" => removed_tables.push(drift.table),
            "modified" => {
                let mut added_columns = Vec::new();
                let mut removed_columns = Vec::new();
                let mut type_changes = Vec::new();
                for col in drift.column_drifts {
                    match col.change_kind.as_str() {
                        "added" => added_columns.push(col.column),
                        "removed" => removed_columns.push(col.column),
                        _ => type_changes.push(FederationTypeChangeView {
                            column: col.column,
                            from_type: col.from_type.unwrap_or_default(),
                            to_type: col.to_type.unwrap_or_default(),
                        }),
                    }
                }
                modified_tables.push(FederationTableDriftView {
                    table: drift.table,
                    added_columns,
                    removed_columns,
                    type_changes,
                });
            }
            _ => {}
        }
    }

    let summary_line = format!(
        "{} -> {}: +{} / -{} / ~{} tables ({} breaking)",
        report.from_env,
        report.to_env,
        report.tables_added,
        report.tables_removed,
        report.tables_modified,
        report.breaking_count
    );

    Ok(FederationEnvDiffView {
        from_label: report.from_env,
        to_label: report.to_env,
        added_tables,
        removed_tables,
        modified_tables,
        summary_line,
        markdown,
    })
}

/// Inspects single-file and split `governance.d` status along with Git conflict markers.
#[tauri::command]
pub async fn governance_split_status(
    input: GovernanceSplitStatusInput,
) -> Result<GovernanceSplitStatusView, String> {
    tauri::async_runtime::spawn_blocking(move || governance_split_status_sync(input))
        .await
        .map_err(|error| format!("governance_split_status task failed: {error}"))?
}

/// Splits `governance.yaml` into deterministic `governance.d/index.yaml` and `tables/*.yaml` files.
#[tauri::command]
pub async fn governance_split_apply(
    input: GovernanceSplitApplyInput,
) -> Result<GovernanceSplitApplyView, String> {
    tauri::async_runtime::spawn_blocking(move || governance_split_apply_sync(input))
        .await
        .map_err(|error| format!("governance_split_apply task failed: {error}"))?
}

/// Merges `governance.d/` back into `governance.yaml`, refusing files with Git conflict markers.
#[tauri::command]
pub async fn governance_merge_apply(
    input: GovernanceMergeApplyInput,
) -> Result<GovernanceMergeApplyView, String> {
    tauri::async_runtime::spawn_blocking(move || governance_merge_apply_sync(input))
        .await
        .map_err(|error| format!("governance_merge_apply task failed: {error}"))?
}

/// Writes a built-in Policy-as-Code rulepack preset into `<project_root>/.dbcanon/rules/`.
#[tauri::command]
pub async fn policy_init_rules(input: PolicyInitRulesInput) -> Result<PolicyInitRulesView, String> {
    tauri::async_runtime::spawn_blocking(move || policy_init_rules_sync(input))
        .await
        .map_err(|error| format!("policy_init_rules task failed: {error}"))?
}

/// Computes a cross-environment schema drift report between two project snapshots.
#[tauri::command]
pub async fn federation_diff_envs(
    input: FederationDiffEnvsInput,
) -> Result<FederationEnvDiffView, String> {
    tauri::async_runtime::spawn_blocking(move || federation_diff_envs_sync(input))
        .await
        .map_err(|error| format!("federation_diff_envs task failed: {error}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_core::project::ProjectMeta;
    use dbcanon_types::governance::{
        ColumnGovernance, GovernanceDocument, SecurityLevel, TableGovernance,
    };
    use dbcanon_types::{Catalog, ColumnMeta, DriverKind, ForeignKeys, ScanSnapshot, TableMeta};
    use std::collections::BTreeMap;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_project(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "dbcanon_collab_cmd_{label}_{}_{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn write_sample_governance(root: &Path) {
        let paths = ProjectPaths::new(root);
        let mut columns = BTreeMap::new();
        columns.insert(
            "id".to_string(),
            ColumnGovernance {
                security_level: Some(SecurityLevel::L1),
                ..Default::default()
            },
        );
        columns.insert(
            "email".to_string(),
            ColumnGovernance {
                security_level: Some(SecurityLevel::L3),
                ..Default::default()
            },
        );
        let mut tables = BTreeMap::new();
        tables.insert(
            "users".to_string(),
            TableGovernance {
                owner: Some("platform".to_string()),
                columns,
                ..Default::default()
            },
        );
        tables.insert(
            "orders".to_string(),
            TableGovernance {
                owner: Some("commerce".to_string()),
                ..Default::default()
            },
        );
        let doc = GovernanceDocument {
            version: "1".to_string(),
            tables,
            pii_ignore: Vec::new(),
            audit_log: Vec::new(),
        };
        save_governance(&paths.governance_path(), &doc).unwrap();
    }

    fn make_column(name: &str, data_type: &str) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable: true,
            comment: None,
            primary_key: false,
            unique: false,
            comment_source: None,
        }
    }

    fn write_snapshot_project(root: &Path, tables: Vec<TableMeta>) {
        let paths = ProjectPaths::new(root);
        paths.ensure_layout().unwrap();
        fs::write(
            paths.meta_path(),
            serde_json::to_string_pretty(&ProjectMeta::new(DriverKind::Mysql)).unwrap(),
        )
        .unwrap();
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                tables,
                foreign_keys: ForeignKeys::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        fs::write(
            paths.snapshot_path(),
            serde_json::to_string_pretty(&snapshot).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn governance_split_and_merge_round_trip() {
        let root = make_temp_project("split_merge");
        write_sample_governance(&root);

        let initial = governance_split_status_sync(GovernanceSplitStatusInput {
            project_root: root.to_string_lossy().into_owned(),
        })
        .unwrap();
        assert!(initial.has_single_file);
        assert!(!initial.split_exists);
        assert_eq!(initial.tables_in_single, 2);
        assert_eq!(initial.tables_in_split, 0);
        assert!(initial.conflict_files.is_empty());

        let applied = governance_split_apply_sync(GovernanceSplitApplyInput {
            project_root: root.to_string_lossy().into_owned(),
        })
        .unwrap();
        assert_eq!(applied.table_count, 2);
        assert_eq!(applied.written_files.len(), 3);

        let after_split = governance_split_status_sync(GovernanceSplitStatusInput {
            project_root: root.to_string_lossy().into_owned(),
        })
        .unwrap();
        assert!(after_split.split_exists);
        assert_eq!(after_split.split_file_count, 3);
        assert_eq!(after_split.tables_in_split, 2);
        assert!(after_split.conflict_files.is_empty());

        let merged = governance_merge_apply_sync(GovernanceMergeApplyInput {
            project_root: root.to_string_lossy().into_owned(),
        })
        .unwrap();
        assert_eq!(merged.table_count, 2);
        assert_eq!(merged.column_count, 2);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn governance_merge_refuses_conflict_markers() {
        let root = make_temp_project("split_conflict");
        write_sample_governance(&root);
        governance_split_apply_sync(GovernanceSplitApplyInput {
            project_root: root.to_string_lossy().into_owned(),
        })
        .unwrap();

        let conflict_file = root.join(SPLIT_DIR_NAME).join("tables").join("users.yaml");
        fs::write(
            &conflict_file,
            "<<<<<<< HEAD\nversion: \"1\"\n=======\nversion: \"1\"\n>>>>>>> branch\n",
        )
        .unwrap();

        let status = governance_split_status_sync(GovernanceSplitStatusInput {
            project_root: root.to_string_lossy().into_owned(),
        })
        .unwrap();
        assert_eq!(status.conflict_files, vec!["tables/users.yaml"]);
        assert_eq!(status.tables_in_split, 0);

        let err = governance_merge_apply_sync(GovernanceMergeApplyInput {
            project_root: root.to_string_lossy().into_owned(),
        })
        .unwrap_err();
        assert!(err.to_lowercase().contains("conflict"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn policy_init_rules_supports_all_presets_and_respects_overwrite() {
        let root = make_temp_project("policy_init");
        for preset in ["dw", "finance", "ecommerce", "pii"] {
            let created = policy_init_rules_sync(PolicyInitRulesInput {
                project_root: root.to_string_lossy().into_owned(),
                preset: preset.to_string(),
                overwrite: None,
            })
            .unwrap();
            assert!(created.wrote);
            assert_eq!(created.preset, preset);
            assert!(created.rule_count > 0);
            assert!(Path::new(&created.path).is_file());

            let skipped = policy_init_rules_sync(PolicyInitRulesInput {
                project_root: root.to_string_lossy().into_owned(),
                preset: preset.to_string(),
                overwrite: Some(false),
            })
            .unwrap();
            assert!(!skipped.wrote);
            assert_eq!(skipped.path, created.path);

            let overwritten = policy_init_rules_sync(PolicyInitRulesInput {
                project_root: root.to_string_lossy().into_owned(),
                preset: preset.to_string(),
                overwrite: Some(true),
            })
            .unwrap();
            assert!(overwritten.wrote);
        }

        let err = policy_init_rules_sync(PolicyInitRulesInput {
            project_root: root.to_string_lossy().into_owned(),
            preset: "unknown".to_string(),
            overwrite: None,
        })
        .unwrap_err();
        assert!(err.contains("unknown rulepack preset"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn federation_diff_envs_reports_table_and_column_drift() {
        let from_root = make_temp_project("fed_from");
        let to_root = make_temp_project("fed_to");

        write_snapshot_project(
            &from_root,
            vec![
                TableMeta {
                    name: "users".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        make_column("id", "bigint"),
                        make_column("name", "varchar(64)"),
                        make_column("legacy_flag", "tinyint"),
                    ],
                },
                TableMeta {
                    name: "deprecated_log".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![make_column("id", "bigint")],
                },
            ],
        );

        write_snapshot_project(
            &to_root,
            vec![
                TableMeta {
                    name: "users".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        make_column("id", "bigint"),
                        make_column("name", "varchar(128)"),
                        make_column("email", "varchar(255)"),
                    ],
                },
                TableMeta {
                    name: "payments".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![make_column("id", "bigint")],
                },
            ],
        );

        let diff = federation_diff_envs_sync(FederationDiffEnvsInput {
            from_project_root: from_root.to_string_lossy().into_owned(),
            to_project_root: to_root.to_string_lossy().into_owned(),
            from_label: Some("staging".to_string()),
            to_label: Some("prod".to_string()),
        })
        .unwrap();

        assert_eq!(diff.from_label, "staging");
        assert_eq!(diff.to_label, "prod");
        assert_eq!(diff.added_tables, vec!["payments"]);
        assert_eq!(diff.removed_tables, vec!["deprecated_log"]);
        assert_eq!(diff.modified_tables.len(), 1);
        assert_eq!(diff.modified_tables[0].table, "users");
        assert_eq!(diff.modified_tables[0].added_columns, vec!["email"]);
        assert_eq!(diff.modified_tables[0].removed_columns, vec!["legacy_flag"]);
        assert_eq!(diff.modified_tables[0].type_changes.len(), 1);
        assert_eq!(diff.modified_tables[0].type_changes[0].column, "name");
        assert!(diff.summary_line.contains("staging -> prod"));
        assert!(diff.markdown.contains("payments"));

        let _ = fs::remove_dir_all(&from_root);
        let _ = fs::remove_dir_all(&to_root);
    }
}
