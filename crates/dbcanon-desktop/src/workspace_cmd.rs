use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;

use dbcanon_core::concept::{AnnotationMap, ManualConfirmation};
use dbcanon_core::project::{ProjectConnection, ProjectMeta, ProjectPaths, StoredSqlDocuments};
use dbcanon_core::scan::ScanProgressSink;
use dbcanon_core::ApplicationService;
use dbcanon_driver::{Driver, DriverFactory};
use dbcanon_export::registry::RegistryDocument;
use dbcanon_types::connection::{
    ConnectionProfile, ConnectionTestResult, ConnectionTypeDescriptor,
};
use dbcanon_types::{
    ColumnRef, ConnectionConfig, ConnectionTarget, DbCanonError, DriverKind, ScanSnapshot,
    SourceKind, SqlDocument,
};
use serde::Serialize;
use tauri::State;

use crate::cache;
use crate::catalog::{
    annotation_save as save_annotation, catalog_overview as run_catalog_overview,
    export_ai_kb as run_export_ai_kb, export_standard_contract as run_export_standard_contract,
    governance_add_pii_ignore as run_governance_add_pii_ignore,
    governance_audit as run_governance_audit, governance_audit_log as run_governance_audit_log,
    governance_batch_triage as run_governance_batch_triage,
    governance_conflicts as run_governance_conflicts,
    governance_prune_stale as run_governance_prune_stale,
    governance_remove_pii_ignore as run_governance_remove_pii_ignore,
    governance_save_column as save_governance_column,
    governance_save_table as save_governance_table, table_detail as run_table_detail,
};
use crate::confirm;
use crate::connections::{
    self, app_data_dir, ConnectionSaveInput, ConnectionSaveResult, ConnectionStore, PASSWORD_KEY,
};
use crate::ignore;
use crate::lineage::{
    lineage_batch_review_sync, lineage_catalog_overview_cached,
    lineage_delete as run_lineage_delete, lineage_ego_graph_cached,
    lineage_review as run_lineage_review, lineage_save as run_lineage_save,
};
use crate::registry_query::{
    RegistryIndex, RegistryPage, RegistrySummary, SimilarCluster, SimilarReference,
};
use crate::registry_store;
use crate::secrets::{KeyringKeyProvider, SecretCodec};
use crate::system_cmd::{append_run_log, command_result, lock_error, log_text, require_text};
use crate::types_cmd::{
    BatchOutcome, ConfirmConceptInput, ConfirmGroupInput, ConfirmMappingsBatchInput,
    ConfirmPrefillBatchInput, ConnectionIdInput, ConnectionImportInput, ConnectionInput,
    ExportReportInput, IgnoreGroupsInput, LoadRegistryInput, PublishResult, RegistryDetailInput,
    RegistryPageInput, ResolveIssueInput, ScanChangesResult, ScanProgress, ScanResult,
    SimilarClustersInput, SimilarRefsInput, SnapshotSummary,
};

pub(crate) const DEFAULT_CONNECTION_NAME: &str = "desktop-scan";

pub(crate) struct DesktopScanSink<'a> {
    state: &'a DesktopState,
}

impl ScanProgressSink for DesktopScanSink<'_> {
    fn progress(&self, phase: &str, current: usize, total: usize, detail: Option<&str>) {
        let percent = match phase {
            "connect" => 3,
            "catalog" => 12,
            "routines" => 22,
            "profiles" if total == 0 => 62,
            "profiles" => 28 + ((current.min(total) * 34) / total) as u8,
            "analyze" => 76,
            "save" => 92,
            "done" => 100,
            _ => 0,
        };
        if let Ok(mut guard) = self.state.scan_progress.lock() {
            *guard = Some(ScanProgress {
                phase: phase.to_string(),
                current,
                total,
                percent,
                detail: detail.map(str::to_string),
            });
        }
    }
}

#[derive(Debug, Default)]
pub struct DesktopState {
    pub(crate) active: Mutex<Option<ActiveWorkspace>>,
    scan_progress: Mutex<Option<ScanProgress>>,
}

impl DesktopState {
    pub(crate) fn active_root(&self) -> Option<PathBuf> {
        self.active
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|active| active.root.clone()))
    }
}

#[derive(Debug, Clone)]
pub(crate) struct UndoState {
    registry: RegistryDocument,
    at: std::time::Instant,
}

pub(crate) fn share_registry(active: &ActiveWorkspace) {
    registry_store::offer(
        &ProjectPaths::new(&active.root),
        Arc::clone(&active.registry),
    );
}

pub(crate) fn build_index(root: &Path, registry: Arc<RegistryDocument>) -> RegistryIndex {
    let ignored = ignore::load(root);
    RegistryIndex::build_with_ignored(registry, &ignored)
}

#[cfg(feature = "ai")]
pub(crate) fn store_registry(
    state: &DesktopState,
    root: &Path,
    registry: RegistryDocument,
) -> Result<(), DbCanonError> {
    registry.validate()?;
    ProjectPaths::new(root).save_registry_replace(&registry)?;
    let shared = Arc::new(registry);
    if let Ok(mut active) = state.active.lock() {
        if let Some(active) = active.as_mut() {
            if active.root == root {
                push_undo(active);
                active.registry = Arc::clone(&shared);
                active.index = build_index(&active.root, Arc::clone(&shared));
            }
        }
    }
    registry_store::offer(&ProjectPaths::new(root), shared);
    Ok(())
}

pub(crate) fn push_undo(active: &mut ActiveWorkspace) {
    active.undo = Some(UndoState {
        registry: (*active.registry).clone(),
        at: std::time::Instant::now(),
    });
}

#[derive(Debug, Clone)]
pub(crate) struct ActiveWorkspace {
    pub(crate) root: PathBuf,
    pub(crate) db_type: DriverKind,
    pub(crate) registry: Arc<RegistryDocument>,
    index: RegistryIndex,
    undo: Option<UndoState>,
    batch_undo: Option<Arc<RegistryDocument>>,
}

#[tauri::command]
pub(crate) async fn scan(
    input: ConnectionInput,
    app: tauri::AppHandle,
) -> Result<ScanResult, String> {
    let project_root = input.project_root.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = tauri::Manager::state::<DesktopState>(&app);
        let output = scan_impl(input, state.inner());
        if output.is_ok() {
            tauri::Manager::state::<cache::AppCache>(&app)
                .invalidate_project(Path::new(project_root.trim()));
        }
        output
    })
    .await
    .map_err(|error| format!("scan task failed: {error}"))?;
    result
}

#[tauri::command]
pub(crate) fn cancel_running_task(
    task_id: String,
    registry: State<'_, cache::TaskCancelRegistry>,
) -> bool {
    registry.cancel(task_id.trim())
}

#[tauri::command]
pub(crate) fn scan_progress(state: State<'_, DesktopState>) -> Option<ScanProgress> {
    state
        .scan_progress
        .lock()
        .ok()
        .and_then(|guard| guard.clone())
}

pub(crate) fn scan_impl(
    input: ConnectionInput,
    state: &DesktopState,
) -> Result<ScanResult, String> {
    append_run_log(&format!(
        "scan start project={} driver={} with_profile={}",
        input.project_root, input.driver, input.with_profile
    ));
    let started = std::time::Instant::now();
    let result = command_result(|| {
        let sink = DesktopScanSink { state };
        sink.progress("connect", 0, 1, None);
        let root = PathBuf::from(require_text(Some(&input.project_root), "project root")?);
        let target = target_from(&input)?;
        let db_type = target.config.db_type;
        let factories = registered_driver_factories();
        let available_drivers = factories
            .iter()
            .map(|factory| factory.kind().as_str().to_string())
            .collect();
        let password = resolve_password(&input)?;
        let driver = connections::build_driver(&target.config, password.as_deref())?;
        let mut snapshot = run_scan_observed(driver.as_ref(), input.with_profile, Some(&sink))?;
        if let Some(connection_id) = input
            .connection_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let scope = connections::meta_for(&app_data_dir(), connection_id);
            snapshot
                .catalog
                .tables
                .retain(|table| connections::scope_allows(&scope, &table.name));
        }
        let documents = read_sql_documents(&input, &root)?;
        let service = ApplicationService::new();
        let paths = ProjectPaths::new(&root);
        let previous = if paths.has_registry() {
            Some(service.confirmed_report_from_registry(&paths.load_registry()?))
        } else {
            None
        };
        let routine_dialect = dbcanon_drivers::dialect_name(db_type).to_string();
        sink.progress("analyze", 0, 1, None);
        let mut output = service.run_pipeline_with_routine_dialect(
            &snapshot,
            &documents,
            &AnnotationMap::new(),
            previous.as_ref(),
            &routine_dialect,
        )?;
        for failure in &output.failed_documents {
            dbcanon_core::project::fold_source_failures(
                &mut output.registry,
                &[dbcanon_core::project::SqlSourceFailure {
                    source_name: failure.source_name.clone(),
                    relative_path: failure.relative_path.clone(),
                    reason: failure.reason.clone(),
                }],
            );
        }
        let mut meta = ProjectMeta::new(db_type);
        meta.connection_id = input
            .connection_id
            .clone()
            .filter(|value| !value.trim().is_empty());
        let stored = StoredSqlDocuments {
            documents: documents.clone(),
            failures: Vec::new(),
        };
        sink.progress("save", 0, 1, None);
        paths.archive_snapshot()?;
        paths.save_scan_inputs(&meta, &snapshot, &stored)?;
        paths.save_connection(&ProjectConnection::new(target.config.clone()))?;
        paths.save_registry_replace(&output.registry)?;
        let mut notes = output.merge_notes.clone();
        notes.extend(output.concept_report.notes);
        notes.insert(0, scan_mode_note(input.with_profile));
        let shared = Arc::new(output.registry.clone());
        let workspace = ActiveWorkspace {
            root: root.clone(),
            db_type,
            registry: Arc::clone(&shared),
            index: build_index(&root, Arc::clone(&shared)),
            undo: None,
            batch_undo: None,
        };
        share_registry(&workspace);
        *state.active.lock().map_err(lock_error)? = Some(workspace);
        sink.progress("done", 1, 1, None);
        Ok(ScanResult {
            project_root: root.to_string_lossy().into_owned(),
            registry: output.registry,
            available_drivers,
            notes,
            snapshot: SnapshotSummary {
                tables: snapshot
                    .catalog
                    .tables
                    .iter()
                    .filter(|table| table.kind == "table")
                    .count(),
                views: snapshot
                    .catalog
                    .tables
                    .iter()
                    .filter(|table| table.kind == "view")
                    .count(),
                routines: snapshot.routines.len(),
                profiles: snapshot.profiles.len(),
                sql_files: documents.len(),
                failed_sql_files: output.failed_documents.len(),
            },
        })
    });
    let elapsed_ms = started.elapsed().as_millis();
    match &result {
        Ok(outcome) => append_run_log(&format!(
            "scan done project={} tables={} views={} routines={} profiles={} sql_files={} elapsed_ms={}",
            input.project_root,
            outcome.snapshot.tables,
            outcome.snapshot.views,
            outcome.snapshot.routines,
            outcome.snapshot.profiles,
            outcome.snapshot.sql_files,
            elapsed_ms
        )),
        Err(error) => append_run_log(&format!(
            "scan failed project={} elapsed_ms={} error={}",
            input.project_root,
            elapsed_ms,
            log_text(error)
        )),
    }
    if let Ok(mut guard) = state.scan_progress.lock() {
        *guard = None;
    }
    result
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectRegistryOutcome {
    pub project_root: String,
    pub status: String,
    pub message: String,
    pub registry: Option<Arc<RegistryDocument>>,
    pub db_type: Option<String>,
    pub has_snapshot: bool,
}

pub(crate) fn project_registry_outcome(
    root: &Path,
) -> Result<ProjectRegistryOutcome, DbCanonError> {
    let paths = ProjectPaths::new(root);
    let db_type = paths
        .load_meta()
        .ok()
        .map(|meta| meta.db_type.as_str().to_string());
    let has_snapshot = paths.has_snapshot();
    if paths.has_registry() {
        let registry = match registry_store::get_or_load(&paths, || paths.load_registry().ok()) {
            Some(registry) => registry,
            None => return Err(DbCanonError::Io("registry is unreadable".to_string())),
        };
        return Ok(ProjectRegistryOutcome {
            project_root: root.to_string_lossy().into_owned(),
            status: "ready".to_string(),
            message: String::new(),
            registry: Some(registry),
            db_type,
            has_snapshot,
        });
    }
    let message = if has_snapshot {
        "这个项目里还没有资产清单（registry 缺失），但上次扫描的快照还在：可以一键重新生成，不用连库。".to_string()
    } else {
        "这个项目里还没有生成数据资产（registry 缺失）。用已保存的数据库连接一键生成即可恢复（只读，不改库）。".to_string()
    };
    Ok(ProjectRegistryOutcome {
        project_root: root.to_string_lossy().into_owned(),
        status: "missing_registry".to_string(),
        message,
        registry: None,
        db_type,
        has_snapshot,
    })
}

#[tauri::command]
pub(crate) fn load_registry(
    input: LoadRegistryInput,
    state: State<'_, DesktopState>,
) -> Result<ProjectRegistryOutcome, String> {
    command_result(|| {
        let root = PathBuf::from(require_text(Some(&input.project_root), "project root")?);
        let outcome = project_registry_outcome(&root)?;
        let next = match (outcome.registry.as_ref(), outcome.db_type.as_ref()) {
            (Some(registry), Some(db_type)) => {
                let shared = Arc::clone(registry);
                let workspace = ActiveWorkspace {
                    root: root.clone(),
                    db_type: DriverKind::parse(db_type)?,
                    registry: Arc::clone(&shared),
                    index: build_index(&root, shared),
                    undo: None,
                    batch_undo: None,
                };
                share_registry(&workspace);
                Some(workspace)
            }
            _ => None,
        };
        *state.active.lock().map_err(lock_error)? = next;
        Ok(outcome)
    })
}

#[tauri::command]
pub(crate) fn confirm_concept(
    input: ConfirmConceptInput,
    state: State<'_, DesktopState>,
) -> Result<RegistryDocument, String> {
    command_result(|| {
        let mut active = state.active.lock().map_err(lock_error)?;
        let active = active.as_mut().ok_or_else(|| {
            DbCanonError::InvalidInput(
                "scan or load a project before confirming a concept".to_string(),
            )
        })?;
        if active.root != Path::new(&require_text(Some(&input.project_root), "project root")?) {
            return Err(DbCanonError::InvalidInput(
                "project root does not match the active workspace".to_string(),
            ));
        }
        let service = ApplicationService::new();
        let mut report = service.confirmed_report_from_registry(&active.registry);
        let field = ColumnRef {
            table: require_text(Some(&input.table), "table")?,
            column: require_text(Some(&input.column), "column")?,
        };
        let concept_id = require_text(Some(&input.concept_id), "concept id")?;
        let applied = service.apply_manual_confirmations(
            &mut report,
            &[ManualConfirmation {
                field: field.clone(),
                concept_id: concept_id.clone(),
                note: input.note,
            }],
        );
        if applied
            .iter()
            .any(|note| note.starts_with("field_not_found:"))
        {
            return Err(DbCanonError::InvalidInput(format!(
                "field mapping not found: {}.{}",
                field.table, field.column
            )));
        }
        push_undo(active);
        let mut registry = (*active.registry).clone();
        registry.concepts = report.concepts;
        registry.field_mappings = report.field_mappings;
        registry.issues = report.issues;
        registry.validate()?;
        ProjectPaths::new(&active.root).save_registry_replace(&registry)?;
        let shared = Arc::new(registry);
        active.registry = Arc::clone(&shared);
        active.index = build_index(&active.root, shared);
        share_registry(active);
        Ok((*active.registry).clone())
    })
}

#[tauri::command]
pub(crate) fn annotation_save(
    input: crate::catalog::AnnotationSaveInput,
    state: State<'_, DesktopState>,
    cache_state: State<'_, cache::AppCache>,
) -> Result<crate::catalog::AnnotationSaveResult, String> {
    let result = save_annotation(input.clone())?;
    cache_state.invalidate_project(Path::new(input.project_root.trim()));
    if let Ok(mut guard) = state.active.lock() {
        if let Some(active) = guard.as_mut() {
            if active.root == Path::new(input.project_root.trim()) {
                if let Ok(registry) = ProjectPaths::new(&active.root).load_registry() {
                    let shared = Arc::new(registry);
                    active.registry = Arc::clone(&shared);
                    active.index = build_index(&active.root, shared);
                    share_registry(active);
                }
            }
        }
    }
    Ok(result)
}

#[tauri::command]
pub(crate) fn governance_save_table(
    input: crate::catalog::GovernanceTableInput,
) -> Result<dbcanon_types::governance::TableGovernance, String> {
    save_governance_table(input)
}

#[tauri::command]
pub(crate) fn governance_save_column(
    input: crate::catalog::GovernanceColumnInput,
) -> Result<dbcanon_types::governance::EffectiveColumnGovernance, String> {
    save_governance_column(input)
}

#[tauri::command]
pub(crate) fn governance_audit(
    input: crate::catalog::GovernanceProjectInput,
) -> Result<dbcanon_core::governance::GovernanceAuditReport, String> {
    run_governance_audit(input)
}

#[tauri::command]
pub(crate) fn governance_prune_stale(
    input: crate::catalog::GovernanceProjectInput,
) -> Result<dbcanon_core::governance::PruneStaleResult, String> {
    run_governance_prune_stale(input)
}

#[tauri::command]
pub(crate) fn governance_batch_triage(
    input: crate::catalog::GovernanceBatchTriageInput,
) -> Result<crate::catalog::GovernanceBatchTriageResult, String> {
    run_governance_batch_triage(input)
}

#[tauri::command]
pub(crate) fn governance_conflicts(
    input: crate::catalog::GovernanceProjectInput,
) -> Result<Vec<dbcanon_core::governance::GovernanceConflict>, String> {
    run_governance_conflicts(input)
}

#[tauri::command]
pub(crate) fn governance_audit_log(
    input: crate::catalog::GovernanceProjectInput,
) -> Result<crate::catalog::GovernanceAuditLogView, String> {
    run_governance_audit_log(input)
}

#[tauri::command]
pub(crate) fn governance_add_pii_ignore(
    input: crate::catalog::GovernancePiiIgnoreInput,
) -> Result<crate::catalog::GovernanceAuditLogView, String> {
    run_governance_add_pii_ignore(input)
}

#[tauri::command]
pub(crate) fn governance_remove_pii_ignore(
    input: crate::catalog::GovernancePiiIgnoreInput,
) -> Result<crate::catalog::GovernanceAuditLogView, String> {
    run_governance_remove_pii_ignore(input)
}

#[tauri::command]
pub(crate) fn export_standard_contract(
    input: crate::catalog::ExportStandardContractInput,
) -> Result<crate::catalog::ExportStandardContractResult, String> {
    run_export_standard_contract(input)
}

#[tauri::command]
pub(crate) async fn catalog_overview(
    input: crate::catalog::ProjectRootInput,
) -> Result<crate::catalog::CatalogOverview, String> {
    tauri::async_runtime::spawn_blocking(move || run_catalog_overview(input))
        .await
        .map_err(|error| format!("catalog_overview task failed: {error}"))?
}

#[tauri::command]
pub(crate) async fn table_detail(
    input: crate::catalog::TableDetailInput,
) -> Result<crate::catalog::TableDetail, String> {
    tauri::async_runtime::spawn_blocking(move || run_table_detail(input))
        .await
        .map_err(|error| format!("table_detail task failed: {error}"))?
}

#[tauri::command]
pub(crate) async fn export_ai_kb(
    input: crate::catalog::ExportAiKbInput,
) -> Result<crate::catalog::ExportAiKbResult, String> {
    tauri::async_runtime::spawn_blocking(move || run_export_ai_kb(input))
        .await
        .map_err(|error| format!("export_ai_kb task failed: {error}"))?
}

#[tauri::command]
pub(crate) async fn lineage_catalog_overview(
    input: crate::lineage::LineageProjectInput,
    app: tauri::AppHandle,
) -> Result<dbcanon_core::lineage::scale::CatalogLineageOverview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let cache_state = tauri::Manager::state::<cache::AppCache>(&app);
        lineage_catalog_overview_cached(input, cache_state.inner())
    })
    .await
    .map_err(|error| format!("lineage_catalog_overview task failed: {error}"))?
}

#[tauri::command]
pub(crate) async fn lineage_ego_graph(
    input: crate::lineage::LineageEgoInput,
    app: tauri::AppHandle,
) -> Result<dbcanon_core::lineage::scale::EgoLineageResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let cache_state = tauri::Manager::state::<cache::AppCache>(&app);
        lineage_ego_graph_cached(input, cache_state.inner())
    })
    .await
    .map_err(|error| format!("lineage_ego_graph task failed: {error}"))?
}

#[tauri::command]
pub(crate) fn lineage_save(
    input: crate::lineage::LineageSaveInput,
    cache_state: State<'_, cache::AppCache>,
) -> Result<dbcanon_core::lineage::LineageIndexEntry, String> {
    let root = input.project_root.clone();
    let result = run_lineage_save(input)?;
    cache_state.invalidate_project(Path::new(root.trim()));
    Ok(result)
}

#[tauri::command]
pub(crate) fn lineage_delete(
    input: crate::lineage::LineageIdInput,
    cache_state: State<'_, cache::AppCache>,
) -> Result<bool, String> {
    let root = input.project_root.clone();
    let result = run_lineage_delete(input)?;
    cache_state.invalidate_project(Path::new(root.trim()));
    Ok(result)
}

#[tauri::command]
pub(crate) fn lineage_review(
    input: crate::lineage::LineageReviewInput,
    cache_state: State<'_, cache::AppCache>,
) -> Result<dbcanon_core::lineage::LineageGraph, String> {
    let root = input.project_root.clone();
    let result = run_lineage_review(input)?;
    cache_state.invalidate_project(Path::new(root.trim()));
    Ok(result)
}

#[tauri::command]
pub(crate) async fn lineage_batch_review(
    input: crate::lineage::LineageBatchReviewInput,
    app: tauri::AppHandle,
) -> Result<crate::lineage::LineageBatchReviewResult, String> {
    let root = input.project_root.clone();
    let result = tauri::async_runtime::spawn_blocking(move || lineage_batch_review_sync(input))
        .await
        .map_err(|error| format!("lineage_batch_review task failed: {error}"))??;
    let cache_state = tauri::Manager::state::<cache::AppCache>(&app);
    cache_state.invalidate_project(Path::new(root.trim()));
    Ok(result)
}

#[tauri::command]
pub(crate) fn confirm_group(
    input: ConfirmGroupInput,
    state: State<'_, DesktopState>,
) -> Result<RegistrySummary, String> {
    command_result(|| {
        let mut active = state.active.lock().map_err(lock_error)?;
        let active = active.as_mut().ok_or_else(|| {
            DbCanonError::InvalidInput(
                "scan or load a project before confirming a group".to_string(),
            )
        })?;
        if active.root != Path::new(&require_text(Some(&input.project_root), "project root")?) {
            return Err(DbCanonError::InvalidInput(
                "project root does not match the active workspace".to_string(),
            ));
        }
        push_undo(active);
        let now = dbcanon_types::time::now_iso8601();
        confirm::confirm_column(
            Arc::make_mut(&mut active.registry),
            &input.column,
            &input.meaning,
            &input.actor,
            &now,
        )?;
        ignore::remove(&active.root, std::slice::from_ref(&input.column))?;
        active.registry.validate()?;
        ProjectPaths::new(&active.root).save_registry_replace(&active.registry)?;
        let shared = Arc::clone(&active.registry);
        active.index = build_index(&active.root, shared);
        share_registry(active);
        Ok(active_summary(active))
    })
}

#[tauri::command]
pub(crate) fn confirm_prefill_batch(
    input: ConfirmPrefillBatchInput,
    state: State<'_, DesktopState>,
) -> Result<BatchOutcome, String> {
    command_result(|| {
        let mut active = state.active.lock().map_err(lock_error)?;
        let active = active.as_mut().ok_or_else(|| {
            DbCanonError::InvalidInput(
                "scan or load a project before confirming groups".to_string(),
            )
        })?;
        if active.root != Path::new(&require_text(Some(&input.project_root), "project root")?) {
            return Err(DbCanonError::InvalidInput(
                "project root does not match the active workspace".to_string(),
            ));
        }
        let facet = input.facet.trim().to_string();
        if facet != "prefill" && facet != "suggest" {
            return Err(DbCanonError::InvalidInput(format!(
                "unknown facet for batch confirm: {facet}"
            )));
        }
        let limit = if input.limit == 0 {
            200
        } else {
            input.limit.min(500)
        };
        let chunk: Vec<(String, String)> = active.index.facet_groups(&facet, limit);
        if chunk.is_empty() {
            return Ok(BatchOutcome {
                groups_done: 0,
                fields_done: 0,
                remaining: 0,
            });
        }
        if active.batch_undo.is_none() {
            active.batch_undo = Some(Arc::clone(&active.registry));
        }
        let now = dbcanon_types::time::now_iso8601();
        let registry = Arc::make_mut(&mut active.registry);
        let fields_done = confirm::confirm_groups(registry, &chunk, &input.actor, &now);
        let confirmed_columns: Vec<String> =
            chunk.iter().map(|(column, _)| column.clone()).collect();
        ignore::remove(&active.root, &confirmed_columns)?;
        active.registry.validate()?;
        ProjectPaths::new(&active.root).save_registry_replace(&active.registry)?;
        let shared = Arc::clone(&active.registry);
        active.index = build_index(&active.root, shared);
        share_registry(active);
        let remaining = active.index.count_facet(&facet);
        Ok(BatchOutcome {
            groups_done: chunk.len(),
            fields_done,
            remaining,
        })
    })
}

#[tauri::command]
pub(crate) fn undo_batch(
    input: crate::catalog::ProjectRootInput,
    state: State<'_, DesktopState>,
) -> Result<RegistrySummary, String> {
    command_result(|| {
        let mut active = state.active.lock().map_err(lock_error)?;
        let active = active.as_mut().ok_or_else(|| {
            DbCanonError::InvalidInput("scan or load a project before undoing".to_string())
        })?;
        if active.root != Path::new(&require_text(Some(&input.project_root), "project root")?) {
            return Err(DbCanonError::InvalidInput(
                "project root does not match the active workspace".to_string(),
            ));
        }
        let previous = active
            .batch_undo
            .take()
            .ok_or_else(|| DbCanonError::InvalidInput("没有可撤销的批量采纳".to_string()))?;
        active.registry.validate()?;
        ProjectPaths::new(&active.root).save_registry_replace(&previous)?;
        active.registry = Arc::clone(&previous);
        active.index = build_index(&active.root, previous);
        share_registry(active);
        Ok(active_summary(active))
    })
}

#[tauri::command]
pub(crate) fn registry_ignore(
    input: IgnoreGroupsInput,
    state: State<'_, DesktopState>,
) -> Result<RegistrySummary, String> {
    command_result(|| {
        let mut active = state.active.lock().map_err(lock_error)?;
        let active = active.as_mut().ok_or_else(|| {
            DbCanonError::InvalidInput("scan or load a project before ignoring groups".to_string())
        })?;
        if active.root != Path::new(&require_text(Some(&input.project_root), "project root")?) {
            return Err(DbCanonError::InvalidInput(
                "project root does not match the active workspace".to_string(),
            ));
        }
        let mut columns = input.columns.clone();
        let facet = input.facet.trim();
        if !facet.is_empty() {
            columns.extend(active.index.facet_group_names(facet));
        }
        columns.retain(|item| !item.trim().is_empty());
        if columns.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "no groups to update".to_string(),
            ));
        }
        if input.ignored {
            ignore::add(&active.root, &columns)?;
        } else {
            ignore::remove(&active.root, &columns)?;
        }
        let shared = Arc::clone(&active.registry);
        active.index = build_index(&active.root, shared);
        Ok(active_summary(active))
    })
}

#[tauri::command]
pub(crate) fn registry_similar_clusters(
    input: SimilarClustersInput,
    state: State<'_, DesktopState>,
) -> Result<Vec<SimilarCluster>, String> {
    command_result(|| {
        let active = state.active.lock().map_err(lock_error)?;
        let active = active.as_ref().ok_or_else(|| {
            DbCanonError::InvalidInput(
                "scan or load a project before reading similar groups".to_string(),
            )
        })?;
        if active.root != Path::new(&require_text(Some(&input.project_root), "project root")?) {
            return Err(DbCanonError::InvalidInput(
                "project root does not match the active workspace".to_string(),
            ));
        }
        Ok(active.index.similar_clusters(input.facet.trim()))
    })
}

#[tauri::command]
pub(crate) fn registry_similar_refs(
    input: SimilarRefsInput,
    state: State<'_, DesktopState>,
) -> Result<Vec<SimilarReference>, String> {
    command_result(|| {
        let active = state.active.lock().map_err(lock_error)?;
        let active = active.as_ref().ok_or_else(|| {
            DbCanonError::InvalidInput(
                "scan or load a project before reading similar meanings".to_string(),
            )
        })?;
        if active.root != Path::new(&require_text(Some(&input.project_root), "project root")?) {
            return Err(DbCanonError::InvalidInput(
                "project root does not match the active workspace".to_string(),
            ));
        }
        Ok(active.index.similar_references(&input.column))
    })
}

#[tauri::command]
pub(crate) fn confirm_mappings_batch(
    input: ConfirmMappingsBatchInput,
    state: State<'_, DesktopState>,
) -> Result<RegistryDocument, String> {
    command_result(|| {
        let mut active = state.active.lock().map_err(lock_error)?;
        let active = active.as_mut().ok_or_else(|| {
            DbCanonError::InvalidInput(
                "scan or load a project before confirming concepts".to_string(),
            )
        })?;
        if active.root != Path::new(&require_text(Some(&input.project_root), "project root")?) {
            return Err(DbCanonError::InvalidInput(
                "project root does not match the active workspace".to_string(),
            ));
        }
        let service = ApplicationService::new();
        let mut report = service.confirmed_report_from_registry(&active.registry);
        let mut confirmations: Vec<ManualConfirmation> = Vec::new();
        for item in &input.confirmations {
            confirmations.push(ManualConfirmation {
                field: ColumnRef {
                    table: require_text(Some(&item.table), "table")?,
                    column: require_text(Some(&item.column), "column")?,
                },
                concept_id: require_text(Some(&item.concept_id), "concept id")?,
                note: item.note.clone(),
            });
        }
        dbcanon_core::concept::apply_manual_confirmations_atomic(&mut report, &confirmations)?;
        push_undo(active);
        let mut registry = (*active.registry).clone();
        registry.concepts = report.concepts;
        registry.field_mappings = report.field_mappings;
        registry.issues = report.issues;
        registry.validate()?;
        ProjectPaths::new(&active.root).save_registry_replace(&registry)?;
        let shared = Arc::new(registry);
        active.registry = Arc::clone(&shared);
        active.index = build_index(&active.root, shared);
        share_registry(active);
        Ok((*active.registry).clone())
    })
}

#[tauri::command]
pub(crate) fn resolve_issue(
    input: ResolveIssueInput,
    state: State<'_, DesktopState>,
) -> Result<RegistryDocument, String> {
    command_result(|| {
        let mut active = state.active.lock().map_err(lock_error)?;
        let active = active.as_mut().ok_or_else(|| {
            DbCanonError::InvalidInput(
                "scan or load a project before resolving an issue".to_string(),
            )
        })?;
        if active.root != Path::new(&require_text(Some(&input.project_root), "project root")?) {
            return Err(DbCanonError::InvalidInput(
                "project root does not match the active workspace".to_string(),
            ));
        }
        let choice = dbcanon_core::issue::IssueChoice::parse(&input.choice).ok_or_else(|| {
            DbCanonError::InvalidInput(format!("unknown resolution choice: {}", input.choice))
        })?;
        push_undo(active);
        let registry = Arc::make_mut(&mut active.registry);
        dbcanon_core::issue::resolve_issue(
            registry,
            &require_text(Some(&input.issue_id), "issue id")?,
            choice,
            input.note.as_deref(),
        )?;
        active.registry.validate()?;
        let shared = Arc::clone(&active.registry);
        active.index = build_index(&active.root, shared);
        share_registry(active);
        ProjectPaths::new(&active.root).save_registry_replace(&active.registry)?;
        Ok((*active.registry).clone())
    })
}

pub(crate) fn active_summary(active: &ActiveWorkspace) -> RegistrySummary {
    let has_snapshot = ProjectPaths::new(&active.root).has_snapshot();
    active.index.summary(
        "ready",
        "",
        &active.root.to_string_lossy(),
        Some(active.db_type.as_str().to_string()),
        has_snapshot,
        None,
    )
}

#[tauri::command]
pub(crate) fn registry_summary(
    input: LoadRegistryInput,
    state: State<'_, DesktopState>,
) -> Result<RegistrySummary, String> {
    command_result(|| {
        let active = state.active.lock().map_err(lock_error)?;
        let active = active.as_ref().ok_or_else(|| {
            DbCanonError::InvalidInput(
                "scan or load a project before reading the registry".to_string(),
            )
        })?;
        if active.root != Path::new(&require_text(Some(&input.project_root), "project root")?) {
            return Err(DbCanonError::InvalidInput(
                "project root does not match the active workspace".to_string(),
            ));
        }
        Ok(active_summary(active))
    })
}

#[tauri::command]
pub(crate) fn registry_page(
    input: RegistryPageInput,
    state: State<'_, DesktopState>,
) -> Result<RegistryPage, String> {
    command_result(|| {
        let active = state.active.lock().map_err(lock_error)?;
        let active = active.as_ref().ok_or_else(|| {
            DbCanonError::InvalidInput(
                "scan or load a project before paging the registry".to_string(),
            )
        })?;
        if active.root != Path::new(&require_text(Some(&input.project_root), "project root")?) {
            return Err(DbCanonError::InvalidInput(
                "project root does not match the active workspace".to_string(),
            ));
        }
        let limit = if input.limit == 0 {
            50
        } else {
            input.limit.min(500)
        };
        let lang = input.lang.as_deref().unwrap_or("zh");
        Ok(active.index.page(
            &input.view,
            &input.q,
            &input.facet,
            input.offset,
            limit,
            crate::registry_query::ViewContext {
                deferred: &input.deferred,
                lang,
            },
        ))
    })
}

#[tauri::command]
pub(crate) fn registry_detail(
    input: RegistryDetailInput,
    state: State<'_, DesktopState>,
) -> Result<serde_json::Value, String> {
    command_result(|| {
        let active = state.active.lock().map_err(lock_error)?;
        let active = active.as_ref().ok_or_else(|| {
            DbCanonError::InvalidInput(
                "scan or load a project before reading an entity".to_string(),
            )
        })?;
        if active.root != Path::new(&require_text(Some(&input.project_root), "project root")?) {
            return Err(DbCanonError::InvalidInput(
                "project root does not match the active workspace".to_string(),
            ));
        }
        Ok(active.index.detail(
            &input.kind,
            input.table.as_deref(),
            input.column.as_deref(),
            input.id.as_deref(),
        ))
    })
}

#[tauri::command]
pub(crate) fn registry_confirm(
    input: ConfirmMappingsBatchInput,
    state: State<'_, DesktopState>,
) -> Result<RegistrySummary, String> {
    command_result(|| {
        let mut active = state.active.lock().map_err(lock_error)?;
        let active = active.as_mut().ok_or_else(|| {
            DbCanonError::InvalidInput(
                "scan or load a project before confirming concepts".to_string(),
            )
        })?;
        if active.root != Path::new(&require_text(Some(&input.project_root), "project root")?) {
            return Err(DbCanonError::InvalidInput(
                "project root does not match the active workspace".to_string(),
            ));
        }
        let service = ApplicationService::new();
        let mut report = service.confirmed_report_from_registry(&active.registry);
        let mut confirmations: Vec<ManualConfirmation> = Vec::new();
        for item in &input.confirmations {
            confirmations.push(ManualConfirmation {
                field: ColumnRef {
                    table: require_text(Some(&item.table), "table")?,
                    column: require_text(Some(&item.column), "column")?,
                },
                concept_id: require_text(Some(&item.concept_id), "concept id")?,
                note: item.note.clone(),
            });
        }
        push_undo(active);
        dbcanon_core::concept::apply_manual_confirmations_atomic(&mut report, &confirmations)?;
        let mut registry = (*active.registry).clone();
        registry.concepts = report.concepts;
        registry.field_mappings = report.field_mappings;
        registry.issues = report.issues;
        registry.validate()?;
        ProjectPaths::new(&active.root).save_registry_replace(&registry)?;
        let shared = Arc::new(registry);
        active.registry = Arc::clone(&shared);
        active.index = build_index(&active.root, shared);
        share_registry(active);
        Ok(active_summary(active))
    })
}

#[tauri::command]
pub(crate) fn registry_resolve(
    input: ResolveIssueInput,
    state: State<'_, DesktopState>,
) -> Result<RegistrySummary, String> {
    command_result(|| {
        let mut active = state.active.lock().map_err(lock_error)?;
        let active = active.as_mut().ok_or_else(|| {
            DbCanonError::InvalidInput(
                "scan or load a project before resolving an issue".to_string(),
            )
        })?;
        if active.root != Path::new(&require_text(Some(&input.project_root), "project root")?) {
            return Err(DbCanonError::InvalidInput(
                "project root does not match the active workspace".to_string(),
            ));
        }
        let choice = dbcanon_core::issue::IssueChoice::parse(&input.choice).ok_or_else(|| {
            DbCanonError::InvalidInput(format!("unknown resolution choice: {}", input.choice))
        })?;
        push_undo(active);
        let registry = Arc::make_mut(&mut active.registry);
        dbcanon_core::issue::resolve_issue(
            registry,
            &require_text(Some(&input.issue_id), "issue id")?,
            choice,
            input.note.as_deref(),
        )?;
        active.registry.validate()?;
        ProjectPaths::new(&active.root).save_registry_replace(&active.registry)?;
        let shared = Arc::clone(&active.registry);
        active.index = build_index(&active.root, shared);
        share_registry(active);
        Ok(active_summary(active))
    })
}

#[tauri::command]
pub(crate) fn registry_undo(
    input: ExportReportInput,
    state: State<'_, DesktopState>,
) -> Result<RegistrySummary, String> {
    command_result(|| {
        let mut active = state.active.lock().map_err(lock_error)?;
        let active = active.as_mut().ok_or_else(|| {
            DbCanonError::InvalidInput("scan or load a project before undoing".to_string())
        })?;
        if active.root != Path::new(&require_text(Some(&input.project_root), "project root")?) {
            return Err(DbCanonError::InvalidInput(
                "project root does not match the active workspace".to_string(),
            ));
        }
        let undo = active
            .undo
            .take()
            .ok_or_else(|| DbCanonError::InvalidInput("没有可撤销的操作".to_string()))?;
        if undo.at.elapsed() > std::time::Duration::from_secs(10) {
            return Err(DbCanonError::InvalidInput(
                "撤销窗口已过期（10 秒内可撤销）".to_string(),
            ));
        }
        let shared = Arc::new(undo.registry);
        active.registry = Arc::clone(&shared);
        active.index = build_index(&active.root, shared);
        share_registry(active);
        ProjectPaths::new(&active.root).save_registry_replace(&active.registry)?;
        Ok(active_summary(active))
    })
}

#[tauri::command]
pub(crate) fn publish_dictionary(
    input: ExportReportInput,
    state: State<'_, DesktopState>,
) -> Result<PublishResult, String> {
    command_result(|| {
        let active = state.active.lock().map_err(lock_error)?;
        let active = active.as_ref().ok_or_else(|| {
            DbCanonError::InvalidInput("scan or load a project before publishing".to_string())
        })?;
        if active.root != Path::new(&require_text(Some(&input.project_root), "project root")?) {
            return Err(DbCanonError::InvalidInput(
                "project root does not match the active workspace".to_string(),
            ));
        }
        let paths = ProjectPaths::new(&active.root);
        let snapshot = paths.load_snapshot()?;
        let label = paths.snapshot_path().to_string_lossy().into_owned();
        let outcome = dbcanon_core::publish::publish_assets(
            &active.root,
            &snapshot,
            &active.registry,
            &label,
            dbcanon_types::ExportLang::Zh,
        )?;
        Ok(PublishResult {
            directory: outcome.directory.to_string_lossy().into_owned(),
            files: outcome
                .files
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect(),
            confirmed_fields: outcome.confirmed_fields,
            resolved_issues: outcome.resolved_issues,
            open_issues: outcome.open_issues,
            notes: outcome.notes,
        })
    })
}

#[tauri::command]
pub(crate) fn scan_changes(
    input: ExportReportInput,
    state: State<'_, DesktopState>,
) -> Result<ScanChangesResult, String> {
    command_result(|| {
        let active = state.active.lock().map_err(lock_error)?;
        let active = active.as_ref().ok_or_else(|| {
            DbCanonError::InvalidInput(
                "scan or load a project before reviewing changes".to_string(),
            )
        })?;
        if active.root != Path::new(&require_text(Some(&input.project_root), "project root")?) {
            return Err(DbCanonError::InvalidInput(
                "project root does not match the active workspace".to_string(),
            ));
        }
        let paths = ProjectPaths::new(&active.root);
        let Some(previous) = paths.load_previous_snapshot()? else {
            return Ok(ScanChangesResult {
                changes: dbcanon_types::changeset::ChangeSet::empty("当前快照", "当前快照"),
                suppressed: 0,
                has_previous: false,
                notes: vec!["还没有上一次扫描的快照，先扫描一次后再看变更".to_string()],
            });
        };
        let current = paths.load_snapshot()?;
        let (changes, suppressed) = dbcanon_core::changeset::review_changes(
            &previous,
            &current,
            &active.registry,
            "上一次扫描",
            "本次扫描",
        );
        Ok(ScanChangesResult {
            changes,
            suppressed,
            has_previous: true,
            notes: Vec::new(),
        })
    })
}

pub fn registered_driver_factories() -> Vec<Arc<dyn DriverFactory>> {
    dbcanon_drivers::factories()
}

pub(crate) fn target_from(input: &ConnectionInput) -> Result<ConnectionTarget, DbCanonError> {
    let db_type = DriverKind::parse(&input.driver)?;
    let name = input
        .name
        .clone()
        .unwrap_or_else(|| DEFAULT_CONNECTION_NAME.to_string());
    let config = match db_type {
        DriverKind::Sqlite => ConnectionConfig {
            name,
            db_type,
            database: Some(require_text(
                input.sqlite_path.as_deref(),
                "SQLite file path",
            )?),
            host: None,
            port: None,
            username: None,
        },
        DriverKind::Doris
        | DriverKind::StarRocks
        | DriverKind::Mysql
        | DriverKind::Postgres
        | DriverKind::ClickHouse
        | DriverKind::Mssql => ConnectionConfig {
            name,
            db_type,
            database: Some(require_text(input.database.as_deref(), "database")?),
            host: Some(require_text(input.host.as_deref(), "host")?),
            port: input.port,
            username: Some(require_text(input.username.as_deref(), "username")?),
        },
    };
    Ok(ConnectionTarget { config })
}

pub(crate) fn read_sql_documents(
    input: &ConnectionInput,
    root: &Path,
) -> Result<Vec<SqlDocument>, DbCanonError> {
    let directory = match input.sql_directory.as_deref() {
        Some(value) if !value.trim().is_empty() => {
            let path = PathBuf::from(value.trim());
            if path.is_absolute() {
                path
            } else {
                root.join(path)
            }
        }
        _ => root.join("queries"),
    };
    if !directory.exists() {
        return Ok(Vec::new());
    }
    if !directory.is_dir() {
        return Err(DbCanonError::InvalidInput(format!(
            "SQL source is not a directory: {}",
            directory.display()
        )));
    }
    let mut files: Vec<PathBuf> = fs::read_dir(&directory)
        .map_err(|error| DbCanonError::Io(error.to_string()))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|value| value.to_str())
                    .map(|value| value.eq_ignore_ascii_case("sql"))
                    .unwrap_or(false)
        })
        .collect();
    files.sort();
    let mut documents = Vec::new();
    for path in files {
        let relative_path = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let source_name = path
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("unknown")
            .to_string();
        documents.push(SqlDocument {
            source_kind: SourceKind::SqlFile,
            source_name,
            relative_path: Some(relative_path),
            dialect: dbcanon_drivers::dialect_name(DriverKind::parse(&input.driver)?).to_string(),
            text: fs::read_to_string(&path).map_err(|error| DbCanonError::Io(error.to_string()))?,
        });
    }
    Ok(documents)
}

pub(crate) fn scan_mode_note(with_profile: bool) -> String {
    if with_profile {
        "profiles: 已汇总列级数据特征（with_profile=true）".to_string()
    } else {
        "metadata_only: 仅采集只读元数据，未运行列画像（with_profile=false）".to_string()
    }
}

pub(crate) fn resolve_password(input: &ConnectionInput) -> Result<Option<String>, DbCanonError> {
    let db_type = DriverKind::parse(&input.driver)?;
    if db_type == DriverKind::Sqlite {
        return Ok(None);
    }
    let connection_id = input
        .connection_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let Some(connection_id) = connection_id else {
        if let Some(env_pw) = password_from_env(db_type) {
            return Ok(Some(env_pw));
        }
        if db_type == DriverKind::Doris {
            return Err(DbCanonError::InvalidInput(
                "Doris 连接需要已保存的凭据，请先在连接设置中保存连接和密码".to_string(),
            ));
        }
        return Ok(None);
    };
    password_for_connection(connection_id, db_type)
}

pub(crate) fn password_for_connection(
    connection_id: &str,
    db_type: DriverKind,
) -> Result<Option<String>, DbCanonError> {
    if db_type == DriverKind::Sqlite {
        return Ok(None);
    }
    let dir = app_data_dir();
    let store = ConnectionStore::open_for_read(&dir)?;
    let has_saved_password = store
        .get(connection_id)?
        .map(|profile| profile.has_password)
        .unwrap_or(false);
    if !has_saved_password && db_type != DriverKind::Doris {
        return Ok(password_from_env(db_type));
    }
    let codec = SecretCodec::from_provider(&KeyringKeyProvider::default_store())?;
    match store.get_secret(connection_id, PASSWORD_KEY, &codec)? {
        Some(password) if !password.trim().is_empty() => Ok(Some(password)),
        _ if db_type == DriverKind::Doris => Err(DbCanonError::InvalidInput(
            "该连接尚未保存密码，请在连接设置中填写密码后重试".to_string(),
        )),
        _ => Ok(password_from_env(db_type)),
    }
}

pub(crate) fn password_from_env(kind: DriverKind) -> Option<String> {
    let vars: &[&str] = match kind {
        DriverKind::Sqlite => return None,
        DriverKind::Mysql => &["DBCANON_MYSQL_PASSWORD"],
        DriverKind::Postgres => &["DBCANON_POSTGRES_PASSWORD"],
        DriverKind::Doris => &["DBCANON_DORIS_PASSWORD", "GOV_DORIS_PASSWORD"],
        DriverKind::StarRocks => &["DBCANON_STARROCKS_PASSWORD"],
        DriverKind::ClickHouse => &["DBCANON_CLICKHOUSE_PASSWORD"],
        DriverKind::Mssql => &["DBCANON_MSSQL_PASSWORD"],
    };
    vars.iter().find_map(|name| {
        std::env::var(name)
            .ok()
            .filter(|value| !value.trim().is_empty())
    })
}

#[cfg(test)]
pub(crate) fn run_scan(
    driver: &dyn Driver,
    with_profile: bool,
) -> Result<ScanSnapshot, DbCanonError> {
    run_scan_observed(driver, with_profile, None)
}

pub(crate) fn run_scan_observed(
    driver: &dyn Driver,
    with_profile: bool,
    sink: Option<&dyn ScanProgressSink>,
) -> Result<ScanSnapshot, DbCanonError> {
    if with_profile {
        tauri::async_runtime::block_on(dbcanon_core::scan::scan_with_driver_observed(
            driver, true, sink,
        ))
    } else {
        tauri::async_runtime::block_on(dbcanon_core::scan::scan_metadata_with_driver_observed(
            driver, sink,
        ))
    }
}

pub(crate) fn run_scan_metadata(driver: &dyn Driver) -> Result<ScanSnapshot, DbCanonError> {
    tauri::async_runtime::block_on(dbcanon_core::scan::scan_metadata_with_driver(driver))
}

#[tauri::command]
pub(crate) fn connection_catalog() -> Vec<ConnectionTypeDescriptor> {
    connections::connection_catalog()
}

#[tauri::command]
pub(crate) fn connection_list() -> Result<Vec<ConnectionProfile>, String> {
    command_result(|| connections::list_connections(&app_data_dir()))
}

#[tauri::command]
pub(crate) fn connection_save(input: ConnectionSaveInput) -> Result<ConnectionSaveResult, String> {
    command_result(|| {
        let request = connections::SaveConnectionRequest {
            id: input.id.clone(),
            name: input.name.clone(),
            type_key: require_text(Some(&input.driver), "driver")?.to_lowercase(),
            project_root: input.project_root.clone(),
            host: input.host.clone(),
            port: input.port,
            database: input.database.clone(),
            username: input.username.clone(),
            sqlite_path: input.sqlite_path.clone(),
            sql_directory: input.sql_directory.clone(),
            password: input.password.clone(),
        };
        let connection = connections::save_connection(&app_data_dir(), request)?;
        Ok(ConnectionSaveResult { connection })
    })
}

#[tauri::command]
pub(crate) fn connection_delete(input: ConnectionIdInput) -> Result<(), String> {
    command_result(|| {
        let id = require_text(Some(&input.connection_id), "connection id")?;
        connections::delete_connection(&app_data_dir(), &id)
    })
}

#[tauri::command]
pub(crate) fn connection_test(input: ConnectionIdInput) -> Result<ConnectionTestResult, String> {
    command_result(|| {
        let id = require_text(Some(&input.connection_id), "connection id")?;
        connections::test_saved_connection(&app_data_dir(), &id)
    })
}

#[tauri::command]
pub(crate) fn connection_import_legacy(input: ConnectionImportInput) -> Result<usize, String> {
    command_result(|| connections::import_legacy(&app_data_dir(), &input.profiles))
}
