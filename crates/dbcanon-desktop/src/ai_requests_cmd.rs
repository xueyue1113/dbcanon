//! Tauri commands for the AI-to-human governance request queue and field standards audit.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use dbcanon_core::ai_requests::{
    dismiss_request, list_requests, load_request_store, request_counts, resolve_request,
    AiGovernanceRequest, AiRequestCounts, AiRequestFilter, AiRequestKind, AiRequestStatus,
};
use dbcanon_core::custom_rules::{
    evaluate_rulepacks, load_rulepack_path, render_rule_eval_markdown, RuleViolation,
};
use dbcanon_core::field_standards::{audit_field_standards, FieldStandardReport};
use dbcanon_core::project::ProjectPaths;
use dbcanon_types::DbCanonError;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::cache::AppCache;
use crate::catalog::{annotation_save, table_note_save, AnnotationSaveInput, TableNoteSaveInput};
use crate::command_result;

/// Filter payload for listing AI-to-human governance requests.
#[derive(Debug, Clone, Deserialize)]
pub struct AiRequestsListInput {
    pub project_root: String,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub table: Option<String>,
}

/// Paginated/filtered AI governance requests paired with queue counts.
#[derive(Debug, Clone, Serialize)]
pub struct AiRequestsListResult {
    pub items: Vec<AiGovernanceRequest>,
    pub counts: AiRequestCounts,
}

/// Payload for resolving an AI governance request and optionally writing back its note.
#[derive(Debug, Clone, Deserialize)]
pub struct AiRequestResolveInput {
    pub project_root: String,
    pub id: String,
    pub resolution: String,
    #[serde(default)]
    pub resolved_by: Option<String>,
    #[serde(default)]
    pub apply_note: Option<bool>,
    #[serde(default)]
    pub expected_updated_at: Option<String>,
}

/// Payload for dismissing an AI governance request.
#[derive(Debug, Clone, Deserialize)]
pub struct AiRequestDismissInput {
    pub project_root: String,
    pub id: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub resolved_by: Option<String>,
}

/// Payload for running a deterministic field standards audit on a project snapshot.
#[derive(Debug, Clone, Deserialize)]
pub struct FieldStandardsAuditInput {
    pub project_root: String,
    #[serde(default)]
    pub rule_code: Option<String>,
    #[serde(default)]
    pub table: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
}

/// Payload for evaluating Policy-as-Code custom rulepacks against a project snapshot.
#[derive(Debug, Clone, Deserialize)]
pub struct PolicyCheckRulesInput {
    pub project_root: String,
    #[serde(default)]
    pub rules_path: Option<String>,
}

/// Aggregated evaluation result and rendered Markdown for Policy-as-Code rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyRulesCheckView {
    pub found: bool,
    pub rules_dir: String,
    pub evaluated_rules: usize,
    pub error_count: usize,
    pub warning_count: usize,
    pub info_count: usize,
    pub passed: bool,
    pub violations: Vec<RuleViolation>,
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

fn parse_optional_status(raw: Option<&str>) -> Result<Option<AiRequestStatus>, DbCanonError> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(None),
        Some(value) => AiRequestStatus::parse(value).map(Some).ok_or_else(|| {
            DbCanonError::InvalidInput(format!("unknown ai request status: {value}"))
        }),
    }
}

fn parse_optional_kind(raw: Option<&str>) -> Result<Option<AiRequestKind>, DbCanonError> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(None),
        Some(value) => AiRequestKind::parse(value)
            .map(Some)
            .ok_or_else(|| DbCanonError::InvalidInput(format!("unknown ai request kind: {value}"))),
    }
}

fn list_requests_impl(input: AiRequestsListInput) -> Result<AiRequestsListResult, String> {
    command_result(|| {
        let root = require_project_root(&input.project_root)?;
        let filter = AiRequestFilter {
            status: parse_optional_status(input.status.as_deref())?,
            kind: parse_optional_kind(input.kind.as_deref())?,
            table: input
                .table
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string),
        };
        let items = list_requests(&root, &filter)?;
        let counts = request_counts(&root)?;
        Ok(AiRequestsListResult { items, counts })
    })
}

fn resolve_request_impl(
    input: AiRequestResolveInput,
    cache: &AppCache,
) -> Result<AiGovernanceRequest, String> {
    let root = command_result(|| require_project_root(&input.project_root))?;
    let trimmed_id = input.id.trim();
    if trimmed_id.is_empty() {
        return Err("ai request id must not be empty".to_string());
    }
    let trimmed_resolution = input.resolution.trim();
    if trimmed_resolution.is_empty() {
        return Err("ai request resolution must not be empty".to_string());
    }
    let actor = input
        .resolved_by
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("human");
    let store = command_result(|| load_request_store(&root))?;
    let current = store
        .requests
        .get(trimmed_id)
        .ok_or_else(|| format!("ai request not found: {trimmed_id}"))?
        .clone();
    if let Some(expected) = input
        .expected_updated_at
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if current.last_seen_at != expected {
            return Err(format!(
                "ai request conflict: expected updated_at '{expected}', actual '{}'",
                current.last_seen_at
            ));
        }
    }
    if input.apply_note == Some(true) {
        let snapshot = command_result(|| cache.get_or_load_annotated_snapshot(&root))?;
        let table_meta = snapshot
            .catalog
            .tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(&current.table))
            .ok_or_else(|| {
                format!(
                    "target table '{}' does not exist in latest snapshot; refusing to resolve with apply_note",
                    current.table
                )
            })?;
        let target_column = current
            .column
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        if let Some(column) = target_column {
            let exists = table_meta
                .columns
                .iter()
                .any(|c| c.name.eq_ignore_ascii_case(column));
            if !exists {
                return Err(format!(
                    "target column '{}.{}' does not exist in latest snapshot; refusing to resolve with apply_note",
                    table_meta.name, column
                ));
            }
            annotation_save(AnnotationSaveInput {
                project_root: input.project_root.clone(),
                table: table_meta.name.clone(),
                column: column.to_string(),
                note: Some(trimmed_resolution.to_string()),
                actor: input.resolved_by.clone(),
            })?;
        } else {
            table_note_save(TableNoteSaveInput {
                project_root: input.project_root.clone(),
                table: table_meta.name.clone(),
                note: Some(trimmed_resolution.to_string()),
                actor: input.resolved_by.clone(),
            })?;
        }
        let updated = resolve_request(&root, trimmed_id, trimmed_resolution, actor).map_err(|err| {
            format!(
                "note was saved to disk, but failed to mark ai request '{trimmed_id}' as resolved: {err}"
            )
        })?;
        cache.invalidate_project(&root);
        return Ok(updated);
    }
    let updated = command_result(|| resolve_request(&root, trimmed_id, trimmed_resolution, actor))?;
    cache.invalidate_project(&root);
    Ok(updated)
}

fn dismiss_request_impl(input: AiRequestDismissInput) -> Result<AiGovernanceRequest, String> {
    command_result(|| {
        let root = require_project_root(&input.project_root)?;
        let actor = input
            .resolved_by
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("human");
        dismiss_request(&root, &input.id, input.reason.as_deref(), actor)
    })
}

fn load_column_annotations(
    root: &Path,
) -> Result<BTreeMap<(String, String), String>, DbCanonError> {
    let entries = dbcanon_core::annotations::load_annotations_if_present(
        &ProjectPaths::new(root).annotations_path(),
    )?;
    let mut map = BTreeMap::new();
    for entry in entries {
        let Some(column) = entry
            .column
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            continue;
        };
        let Some(comment) = entry
            .comment
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            continue;
        };
        map.insert((entry.table, column.to_string()), comment.to_string());
    }
    Ok(map)
}

fn field_standards_audit_impl(
    input: FieldStandardsAuditInput,
    cache: &AppCache,
) -> Result<FieldStandardReport, String> {
    command_result(|| {
        let root = require_project_root(&input.project_root)?;
        let snapshot = cache.get_or_load_annotated_snapshot(&root)?;
        let annotations = load_column_annotations(&root)?;
        let mut report = audit_field_standards(
            &snapshot.catalog,
            (!annotations.is_empty()).then_some(&annotations),
        );
        let rule_filter = input
            .rule_code
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_ascii_lowercase);
        let table_filter = input
            .table
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_ascii_lowercase);
        if rule_filter.is_some() || table_filter.is_some() || input.limit.is_some() {
            report.findings.retain(|finding| {
                let rule_ok = rule_filter
                    .as_deref()
                    .map(|code| finding.rule_code.to_ascii_lowercase() == code)
                    .unwrap_or(true);
                let table_ok = table_filter
                    .as_deref()
                    .map(|table| finding.table.to_ascii_lowercase() == table)
                    .unwrap_or(true);
                rule_ok && table_ok
            });
            if let Some(limit) = input.limit {
                report.findings.truncate(limit);
            }
            let mut by_rule: BTreeMap<String, usize> = BTreeMap::new();
            for finding in &report.findings {
                *by_rule.entry(finding.rule_code.clone()).or_insert(0) += 1;
            }
            report.by_rule = by_rule;
            report.finding_count = report.findings.len();
        }
        Ok(report)
    })
}

/// Lists AI-to-human governance requests with optional filtering and summary counts.
#[tauri::command]
pub async fn ai_requests_list(input: AiRequestsListInput) -> Result<AiRequestsListResult, String> {
    tauri::async_runtime::spawn_blocking(move || list_requests_impl(input))
        .await
        .map_err(|error| format!("ai_requests_list task failed: {error}"))?
}

/// Resolves an AI governance request and optionally syncs the resolution to column annotations.
#[tauri::command]
pub fn ai_request_resolve(
    input: AiRequestResolveInput,
    cache_state: State<'_, AppCache>,
) -> Result<AiGovernanceRequest, String> {
    resolve_request_impl(input, &cache_state)
}

/// Dismisses an AI governance request with an optional reason.
#[tauri::command]
pub fn ai_request_dismiss(input: AiRequestDismissInput) -> Result<AiGovernanceRequest, String> {
    dismiss_request_impl(input)
}

fn find_project_rules_dir(project_dir: &Path) -> Option<PathBuf> {
    let dot_rules = project_dir.join(".dbcanon").join("rules");
    if dot_rules.exists() {
        return Some(dot_rules);
    }
    let plain_rules = project_dir.join("rules");
    if plain_rules.exists() {
        return Some(plain_rules);
    }
    None
}

fn policy_check_rules_sync(input: PolicyCheckRulesInput) -> Result<PolicyRulesCheckView, String> {
    let root = command_result(|| require_project_root(&input.project_root))?;
    let rules_dir = match input
        .rules_path
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(raw) => {
            let candidate = PathBuf::from(raw);
            let resolved = if candidate.is_absolute() || candidate.exists() {
                candidate
            } else {
                root.join(&candidate)
            };
            if !resolved.exists() {
                return Err(format!("rules path does not exist: {}", resolved.display()));
            }
            resolved
        }
        None => match find_project_rules_dir(&root) {
            Some(dir) => dir,
            None => {
                return Ok(PolicyRulesCheckView {
                    found: false,
                    rules_dir: String::new(),
                    evaluated_rules: 0,
                    error_count: 0,
                    warning_count: 0,
                    info_count: 0,
                    passed: true,
                    violations: Vec::new(),
                    markdown: String::new(),
                });
            }
        },
    };

    let paths = ProjectPaths::new(&root);
    let snapshot = command_result(|| paths.annotated_snapshot())?;
    let governance = paths.load_governance().ok();
    let rulepacks = load_rulepack_path(&rules_dir)?;
    let report = evaluate_rulepacks(&rulepacks, &snapshot, governance.as_ref());
    let markdown = render_rule_eval_markdown(&report);

    Ok(PolicyRulesCheckView {
        found: true,
        rules_dir: rules_dir.to_string_lossy().into_owned(),
        evaluated_rules: report.evaluated_rules,
        error_count: report.error_count,
        warning_count: report.warning_count,
        info_count: report.info_count,
        passed: report.passed,
        violations: report.violations,
        markdown,
    })
}

/// Runs a deterministic field standards audit against the cached annotated snapshot.
#[tauri::command]
pub async fn field_standards_audit(
    app: AppHandle,
    input: FieldStandardsAuditInput,
) -> Result<FieldStandardReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let cache = app.state::<AppCache>();
        field_standards_audit_impl(input, &cache)
    })
    .await
    .map_err(|error| format!("field_standards_audit task failed: {error}"))?
}

/// Evaluates Policy-as-Code custom rulepacks against a project snapshot.
#[tauri::command]
pub async fn policy_check_rules(
    input: PolicyCheckRulesInput,
) -> Result<PolicyRulesCheckView, String> {
    tauri::async_runtime::spawn_blocking(move || policy_check_rules_sync(input))
        .await
        .map_err(|error| format!("policy_check_rules task failed: {error}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_core::ai_requests::{submit_request, AiRequestInput, AiRequestPriority};
    use dbcanon_core::field_standards::{RULE_MISSING_COMMENT, RULE_NON_SNAKE_CASE};
    use dbcanon_core::project::{ProjectMeta, StoredSqlDocuments};
    use dbcanon_export::registry::RegistryDocument;
    use dbcanon_types::{Catalog, ColumnMeta, DriverKind, ScanSnapshot, TableMeta};
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_project(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "dbcanon_ai_requests_cmd_{label}_{}_{nonce}",
            std::process::id()
        ));
        let paths = ProjectPaths::new(&root);
        fs::create_dir_all(&root).unwrap();
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                tables: vec![
                    TableMeta {
                        name: "orders".to_string(),
                        kind: "table".to_string(),
                        comment: Some("Orders table".to_string()),
                        columns: vec![
                            ColumnMeta {
                                name: "orderId".to_string(),
                                data_type: "BIGINT".to_string(),
                                nullable: false,
                                comment: None,
                                primary_key: true,
                                unique: true,
                                comment_source: None,
                            },
                            ColumnMeta {
                                name: "created_at".to_string(),
                                data_type: "TIMESTAMP".to_string(),
                                nullable: false,
                                comment: Some("Creation time".to_string()),
                                primary_key: false,
                                unique: false,
                                comment_source: Some("database".to_string()),
                            },
                        ],
                    },
                    TableMeta {
                        name: "users".to_string(),
                        kind: "table".to_string(),
                        comment: Some("Users table".to_string()),
                        columns: vec![
                            ColumnMeta {
                                name: "userName".to_string(),
                                data_type: "VARCHAR(64)".to_string(),
                                nullable: false,
                                comment: None,
                                primary_key: false,
                                unique: false,
                                comment_source: None,
                            },
                            ColumnMeta {
                                name: "user_id".to_string(),
                                data_type: "BIGINT".to_string(),
                                nullable: false,
                                comment: None,
                                primary_key: true,
                                unique: true,
                                comment_source: None,
                            },
                        ],
                    },
                ],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let meta = ProjectMeta::new(DriverKind::Sqlite);
        let documents = StoredSqlDocuments::default();
        paths
            .save_scan_inputs(&meta, &snapshot, &documents)
            .unwrap();
        paths.save_registry(&RegistryDocument::new()).unwrap();
        root
    }

    #[test]
    fn resolve_request_with_apply_note_writes_annotation() {
        let root = make_temp_project("apply_note");
        let root_str = root.to_string_lossy().into_owned();
        let cache = AppCache::default();
        let submitted = submit_request(
            &root,
            AiRequestInput {
                kind: AiRequestKind::MissingMeaning,
                priority: AiRequestPriority::High,
                table: "orders".to_string(),
                column: Some("orderId".to_string()),
                question: "What does orderId represent?".to_string(),
                context: None,
                candidates: vec!["Primary order key".to_string()],
                requested_by: "mcp-agent".to_string(),
            },
        )
        .unwrap();

        let _ = cache.get_or_load_annotated_snapshot(&root).unwrap();
        let resolved = resolve_request_impl(
            AiRequestResolveInput {
                project_root: root_str.clone(),
                id: submitted.request.id.clone(),
                resolution: "Primary business order identifier".to_string(),
                resolved_by: Some("alice".to_string()),
                apply_note: Some(true),
                expected_updated_at: Some(submitted.request.last_seen_at.clone()),
            },
            &cache,
        )
        .unwrap();

        assert_eq!(resolved.status, AiRequestStatus::Resolved);
        assert_eq!(
            resolved.resolution.as_deref(),
            Some("Primary business order identifier")
        );
        assert_eq!(resolved.resolved_by.as_deref(), Some("alice"));

        let annotations = dbcanon_core::annotations::load_annotations_if_present(
            &ProjectPaths::new(&root).annotations_path(),
        )
        .unwrap();
        let entry = annotations
            .iter()
            .find(|item| item.table == "orders" && item.column.as_deref() == Some("orderId"))
            .expect("annotation should be written");
        assert_eq!(
            entry.comment.as_deref(),
            Some("Primary business order identifier")
        );
        assert_eq!(entry.updated_by.as_deref(), Some("alice"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn resolve_request_applies_table_level_note_when_column_absent() {
        let root = make_temp_project("resolve_table_note");
        let root_str = root.to_string_lossy().into_owned();
        let cache = AppCache::default();

        let submitted = submit_request(
            &root,
            AiRequestInput {
                kind: AiRequestKind::MissingMeaning,
                priority: AiRequestPriority::High,
                table: "orders".to_string(),
                column: None,
                question: "What does the orders table represent?".to_string(),
                context: None,
                candidates: vec![],
                requested_by: "agent".to_string(),
            },
        )
        .unwrap();

        let _ = cache.get_or_load_annotated_snapshot(&root).unwrap();
        let resolved = resolve_request_impl(
            AiRequestResolveInput {
                project_root: root_str,
                id: submitted.request.id.clone(),
                resolution: "Core customer order header table".to_string(),
                resolved_by: Some("bob".to_string()),
                apply_note: Some(true),
                expected_updated_at: None,
            },
            &cache,
        )
        .unwrap();

        assert_eq!(resolved.status, AiRequestStatus::Resolved);
        let annotations = dbcanon_core::annotations::load_annotations_if_present(
            &ProjectPaths::new(&root).annotations_path(),
        )
        .unwrap();
        let entry = annotations
            .iter()
            .find(|item| item.table == "orders" && item.column.as_deref() == Some("__table__"))
            .expect("table note should be written");
        assert_eq!(
            entry.comment.as_deref(),
            Some("Core customer order header table")
        );
        assert_eq!(entry.updated_by.as_deref(), Some("bob"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn resolve_request_rejects_missing_target_and_optimistic_lock_conflict() {
        let root = make_temp_project("resolve_guards");
        let root_str = root.to_string_lossy().into_owned();
        let cache = AppCache::default();

        let missing_col = submit_request(
            &root,
            AiRequestInput {
                kind: AiRequestKind::MissingMeaning,
                priority: AiRequestPriority::High,
                table: "orders".to_string(),
                column: Some("no_such_col".to_string()),
                question: "Missing column test".to_string(),
                context: None,
                candidates: vec![],
                requested_by: "agent".to_string(),
            },
        )
        .unwrap();

        let err = resolve_request_impl(
            AiRequestResolveInput {
                project_root: root_str.clone(),
                id: missing_col.request.id.clone(),
                resolution: "Should not apply".to_string(),
                resolved_by: Some("carol".to_string()),
                apply_note: Some(true),
                expected_updated_at: None,
            },
            &cache,
        )
        .unwrap_err();
        assert!(err.contains("does not exist"));

        let store = load_request_store(&root).unwrap();
        assert_eq!(
            store.requests.get(&missing_col.request.id).unwrap().status,
            AiRequestStatus::Open
        );

        let conflict_err = resolve_request_impl(
            AiRequestResolveInput {
                project_root: root_str,
                id: missing_col.request.id.clone(),
                resolution: "Should conflict".to_string(),
                resolved_by: Some("carol".to_string()),
                apply_note: Some(false),
                expected_updated_at: Some("1999-01-01T00:00:00Z".to_string()),
            },
            &cache,
        )
        .unwrap_err();
        assert!(conflict_err.contains("conflict"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn field_standards_audit_filters_by_rule_and_table() {
        let root = make_temp_project("audit_filter");
        let root_str = root.to_string_lossy().into_owned();
        let cache = AppCache::default();

        let full = field_standards_audit_impl(
            FieldStandardsAuditInput {
                project_root: root_str.clone(),
                rule_code: None,
                table: None,
                limit: None,
            },
            &cache,
        )
        .unwrap();
        assert_eq!(full.total_tables, 2);
        assert_eq!(full.total_columns, 4);
        assert!(full.finding_count >= 4);

        let filtered = field_standards_audit_impl(
            FieldStandardsAuditInput {
                project_root: root_str.clone(),
                rule_code: Some(RULE_NON_SNAKE_CASE.to_string()),
                table: Some("orders".to_string()),
                limit: None,
            },
            &cache,
        )
        .unwrap();
        assert_eq!(filtered.finding_count, 1);
        assert_eq!(filtered.findings[0].table, "orders");
        assert_eq!(filtered.findings[0].column, "orderId");
        assert_eq!(filtered.findings[0].rule_code, RULE_NON_SNAKE_CASE);
        assert_eq!(filtered.by_rule.get(RULE_NON_SNAKE_CASE).copied(), Some(1));
        assert!(!filtered.by_rule.contains_key(RULE_MISSING_COMMENT));

        let limited = field_standards_audit_impl(
            FieldStandardsAuditInput {
                project_root: root_str,
                rule_code: None,
                table: None,
                limit: Some(1),
            },
            &cache,
        )
        .unwrap();
        assert_eq!(limited.findings.len(), 1);
        assert_eq!(limited.finding_count, 1);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn policy_check_rules_sync_handles_missing_and_detects_violations() {
        let root = make_temp_project("policy_rules");
        let root_str = root.to_string_lossy().into_owned();

        let missing = policy_check_rules_sync(PolicyCheckRulesInput {
            project_root: root_str.clone(),
            rules_path: None,
        })
        .unwrap();
        assert!(!missing.found);
        assert!(missing.rules_dir.is_empty());
        assert_eq!(missing.evaluated_rules, 0);
        assert!(missing.passed);
        assert!(missing.violations.is_empty());
        assert!(missing.markdown.is_empty());

        let explicit_missing = policy_check_rules_sync(PolicyCheckRulesInput {
            project_root: root_str.clone(),
            rules_path: Some(
                root.join("nonexistent-rules")
                    .to_string_lossy()
                    .into_owned(),
            ),
        });
        assert!(explicit_missing.is_err());

        let rules_dir = root.join(".dbcanon").join("rules");
        fs::create_dir_all(&rules_dir).unwrap();
        fs::write(
            rules_dir.join("dw.yaml"),
            "version: \"1\"\nname: dw-policy\nrules:\n  - id: col-comment\n    name: Column requires comment\n    severity: error\n    target: column\n    require_comment: true\n",
        )
        .unwrap();

        let evaluated = policy_check_rules_sync(PolicyCheckRulesInput {
            project_root: root_str,
            rules_path: None,
        })
        .unwrap();
        assert!(evaluated.found);
        assert_eq!(evaluated.evaluated_rules, 1);
        assert!(evaluated.error_count >= 1);
        assert!(!evaluated.passed);
        assert!(!evaluated.violations.is_empty());
        assert!(evaluated.markdown.contains("## Policy Rule Check"));

        let _ = fs::remove_dir_all(&root);
    }
}
