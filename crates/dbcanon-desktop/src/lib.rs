mod agent;
mod ai;
mod cache;
mod catalog;
mod confirm;
mod connections;
mod ignore;
mod lineage;
mod notify;
mod patrol;
mod query;
pub mod registry_query;
mod registry_store;
mod relations;
mod remediation;
mod scheduler;
mod secrets;
mod shell;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use dbcanon_core::concept::{AnnotationMap, ManualConfirmation};
use dbcanon_core::project::{ProjectConnection, ProjectMeta, ProjectPaths, StoredSqlDocuments};
use dbcanon_core::scan::ScanProgressSink;
use dbcanon_core::ApplicationService;
use dbcanon_driver::{Driver, DriverFactory};
use dbcanon_export::fixes::FixDialect;
use dbcanon_export::registry::RegistryDocument;
use dbcanon_export::{BundleOptions, BundleResult};
use dbcanon_types::connection::{
    ConnectionProfile, ConnectionTestResult, ConnectionTypeDescriptor,
};
use dbcanon_types::{
    ColumnRef, ConnectionConfig, ConnectionTarget, DbCanonError, DriverKind, ScanSnapshot,
    SourceKind, SqlDocument,
};
use serde::Deserialize;
use serde::Serialize;
use tauri::{Manager, State};
use tauri_plugin_updater::UpdaterExt;

use crate::agent::{agent_config, agent_env};
use crate::ai::{
    ai_config_get, ai_config_save, ai_draft_accept, ai_draft_accept_batch, ai_draft_comments,
    ai_draft_reject, ai_explain_issue, ai_lineage_analyze, ai_models, ai_models_draft, ai_probe,
    ai_probe_draft,
};
use crate::catalog::{
    annotation_save as save_annotation, catalog_fields, catalog_overview as run_catalog_overview,
    export_ai_kb as run_export_ai_kb, export_inventory,
    export_standard_contract as run_export_standard_contract, gate_status,
    governance_add_pii_ignore as run_governance_add_pii_ignore,
    governance_audit as run_governance_audit, governance_audit_log as run_governance_audit_log,
    governance_batch_triage as run_governance_batch_triage,
    governance_conflicts as run_governance_conflicts,
    governance_prune_stale as run_governance_prune_stale,
    governance_remove_pii_ignore as run_governance_remove_pii_ignore,
    governance_save_column as save_governance_column,
    governance_save_table as save_governance_table, project_status, relation_mark,
    table_detail as run_table_detail,
};
use crate::connections::{
    app_data_dir, connection_test_draft, ConnectionSaveInput, ConnectionSaveResult,
    ConnectionStore, PASSWORD_KEY,
};
use crate::connections::{connection_meta_list, connection_meta_save};
use crate::lineage::{
    lineage_analyze, lineage_batch_review_sync, lineage_catalog_overview_cached,
    lineage_delete as run_lineage_delete, lineage_ego_graph_cached, lineage_export_file,
    lineage_get, lineage_list, lineage_review as run_lineage_review,
    lineage_save as run_lineage_save, lineage_search, lineage_staleness,
};
use crate::notify::{
    notify_config_get, notify_config_save, notify_preview_digest, notify_send_test,
};
use crate::patrol::{
    patrol_config_get, patrol_config_save, patrol_diff_entries, patrol_entry_detail,
    patrol_history_list, patrol_ledger, patrol_pin_entry, patrol_run_now, patrol_schedule_script,
};
use crate::query::{
    query_cancel, query_execute, query_history_list, saved_sql_list, saved_sql_open, saved_sql_save,
};
use crate::registry_query::{
    RegistryIndex, RegistryPage, RegistrySummary, SimilarCluster, SimilarReference,
};
use crate::remediation::{
    export_artifact, export_bundle, export_prefix_groups, export_status, remediation_preview,
    remediation_resolved_list,
};
use crate::secrets::{KeyringKeyProvider, SecretCodec};

const DEFAULT_CONNECTION_NAME: &str = "desktop-scan";

fn run_log_path() -> PathBuf {
    app_data_dir().join("logs").join("app.log")
}

pub(crate) fn append_run_log(line: &str) {
    let path = run_log_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let stamp = dbcanon_types::time::now_iso8601();
        let _ = writeln!(file, "{stamp} {line}");
    }
}

fn log_text(value: &str) -> String {
    value.replace(['\r', '\n'], " ")
}

#[derive(Debug, Clone, Serialize)]
pub struct RunLogView {
    pub path: String,
    pub dir: String,
    pub text: String,
    pub lines: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RunLogInput {
    #[serde(default)]
    pub limit: Option<u32>,
}

#[tauri::command]
fn run_log_tail(input: RunLogInput) -> Result<RunLogView, String> {
    command_result(|| {
        let path = run_log_path();
        let dir = path
            .parent()
            .map(|item| item.to_string_lossy().into_owned())
            .unwrap_or_default();
        let content = fs::read_to_string(&path).unwrap_or_default();
        let all: Vec<&str> = content.lines().collect();
        let limit = input.limit.unwrap_or(300).clamp(1, 2000) as usize;
        let start = all.len().saturating_sub(limit);
        let text = all[start..].join("\n");
        Ok(RunLogView {
            path: path.to_string_lossy().into_owned(),
            dir,
            text,
            lines: all.len(),
        })
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct PathCheckView {
    pub exists: bool,
    pub is_dir: bool,
    pub writable: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PathCheckInput {
    pub path: String,
}

#[tauri::command]
fn path_check(input: PathCheckInput) -> Result<PathCheckView, String> {
    command_result(|| {
        let raw = require_text(Some(&input.path), "path")?;
        let path = PathBuf::from(raw);
        let metadata = fs::metadata(&path).ok();
        let exists = metadata.is_some();
        let is_dir = metadata.as_ref().map(|item| item.is_dir()).unwrap_or(false);
        let writable = if exists && is_dir {
            let probe = path.join(format!(".dbcanon-write-check-{}", std::process::id()));
            let ok = fs::File::create(&probe).is_ok();
            if ok {
                let _ = fs::remove_file(&probe);
            }
            ok
        } else if !exists {
            path.parent()
                .filter(|parent| parent.exists() && parent.is_dir())
                .map(|parent| {
                    let probe = parent.join(format!(".dbcanon-write-check-{}", std::process::id()));
                    let ok = fs::File::create(&probe).is_ok();
                    if ok {
                        let _ = fs::remove_file(&probe);
                    }
                    ok
                })
                .unwrap_or(false)
        } else {
            false
        };
        Ok(PathCheckView {
            exists,
            is_dir,
            writable,
        })
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConnectionInput {
    pub project_root: String,
    pub driver: String,
    #[serde(default)]
    pub sqlite_path: Option<String>,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub database: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub sql_directory: Option<String>,
    #[serde(default)]
    pub connection_id: Option<String>,
    #[serde(default)]
    pub with_profile: bool,
    #[serde(default)]
    pub sample_rows: Option<u32>,
    #[serde(default)]
    pub concurrency: Option<u32>,
    #[serde(default)]
    pub timeout_seconds: Option<u64>,
    #[serde(default)]
    pub batch_columns: Option<u32>,
    #[serde(default)]
    pub pause_ms: Option<u64>,
    #[serde(default)]
    pub max_tables: Option<u32>,
    #[serde(default)]
    pub tables: Option<Vec<String>>,
    #[serde(default)]
    pub fields: Option<Vec<SemanticFieldRef>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SemanticFieldRef {
    pub table: String,
    pub column: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LoadRegistryInput {
    pub project_root: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConfirmConceptInput {
    pub project_root: String,
    pub table: String,
    pub column: String,
    pub concept_id: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExportReportInput {
    pub project_root: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConfirmItem {
    pub table: String,
    pub column: String,
    pub concept_id: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConfirmMappingsBatchInput {
    pub project_root: String,
    pub confirmations: Vec<ConfirmItem>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ResolveIssueInput {
    pub project_root: String,
    pub issue_id: String,
    pub choice: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RegistryPageInput {
    pub project_root: String,
    pub view: String,
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub facet: String,
    #[serde(default)]
    pub offset: usize,
    #[serde(default)]
    pub limit: usize,
    #[serde(default)]
    pub deferred: Vec<String>,
    #[serde(default)]
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConfirmGroupInput {
    pub project_root: String,
    pub column: String,
    pub meaning: String,
    #[serde(default)]
    pub actor: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConfirmPrefillBatchInput {
    pub project_root: String,
    pub facet: String,
    #[serde(default)]
    pub actor: String,
    #[serde(default)]
    pub limit: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct IgnoreGroupsInput {
    pub project_root: String,
    #[serde(default)]
    pub columns: Vec<String>,
    #[serde(default)]
    pub facet: String,
    pub ignored: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SimilarClustersInput {
    pub project_root: String,
    #[serde(default)]
    pub facet: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SimilarRefsInput {
    pub project_root: String,
    pub column: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BatchOutcome {
    pub groups_done: usize,
    pub fields_done: usize,
    pub remaining: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RegistryDetailInput {
    pub project_root: String,
    pub kind: String,
    #[serde(default)]
    pub table: Option<String>,
    #[serde(default)]
    pub column: Option<String>,
    #[serde(default)]
    pub id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PublishResult {
    pub directory: String,
    pub files: Vec<String>,
    pub confirmed_fields: usize,
    pub resolved_issues: usize,
    pub open_issues: usize,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanChangesResult {
    pub changes: dbcanon_types::changeset::ChangeSet,
    pub suppressed: usize,
    pub has_previous: bool,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetsGenerateInput {
    #[serde(default)]
    pub snapshot_path: Option<String>,
    pub out_dir: String,
    #[serde(default)]
    pub driver: Option<String>,
    #[serde(default)]
    pub sqlite_path: Option<String>,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub database: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub sql_directory: Option<String>,
    #[serde(default)]
    pub connection_id: Option<String>,
    #[serde(default)]
    pub with_profile: bool,
    #[serde(default)]
    pub include_temporary: bool,
    #[serde(default)]
    pub lang: Option<String>,
    #[serde(default)]
    pub targets: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ContextPreviewInput {
    pub out_dir: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContextPreviewFile {
    pub key: String,
    pub path: String,
    pub label: String,
    pub content: String,
    pub bytes: usize,
    pub estimated_tokens: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContextPreviewResult {
    pub out_dir: String,
    pub files: Vec<ContextPreviewFile>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DemoBootstrapInput {
    #[serde(default)]
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DemoBootstrapResult {
    pub project_root: String,
    pub sqlite_path: String,
    pub sql_directory: String,
    pub scan: ScanResult,
    pub assets: AssetsGenerateResult,
    pub preview: ContextPreviewResult,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssetsGenerateResult {
    pub out_dir: String,
    pub manifest: dbcanon_types::assets::AssetManifest,
    pub files: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gaps: Option<dbcanon_types::assets::GapReport>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetsImportInput {
    pub kb_dir: String,
    pub out_dir: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssetsImportResult {
    pub out_dir: String,
    pub manifest: dbcanon_types::assets::AssetManifest,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SqlDraftInput {
    pub project_root: String,
    #[serde(default)]
    pub out_dir: Option<String>,
    #[serde(default)]
    pub dialect: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConfirmContractResult {
    pub project_root: String,
    pub contract_path: String,
    pub confirmed: usize,
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub unknown_fields: Vec<String>,
    pub only_in_registry: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SqlDraftResult {
    pub draft_path: String,
    pub prompt_path: String,
    pub fields: usize,
    pub dialect: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CompareChangesResult {
    pub changes: dbcanon_types::changeset::ChangeSet,
    pub suppressed: usize,
    pub has_previous: bool,
    pub notes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanResult {
    pub project_root: String,
    pub registry: RegistryDocument,
    pub available_drivers: Vec<String>,
    pub notes: Vec<String>,
    pub snapshot: SnapshotSummary,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportResult {
    pub project_root: String,
    pub directory: String,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SnapshotSummary {
    pub tables: usize,
    pub views: usize,
    pub routines: usize,
    pub profiles: usize,
    pub sql_files: usize,
    pub failed_sql_files: usize,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ScanProgress {
    pub phase: String,
    pub current: usize,
    pub total: usize,
    pub percent: u8,
    pub detail: Option<String>,
}

struct DesktopScanSink<'a> {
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
    active: Mutex<Option<ActiveWorkspace>>,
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
struct UndoState {
    registry: RegistryDocument,
    at: std::time::Instant,
}

fn share_registry(active: &ActiveWorkspace) {
    registry_store::offer(
        &ProjectPaths::new(&active.root),
        Arc::clone(&active.registry),
    );
}

fn build_index(root: &Path, registry: Arc<RegistryDocument>) -> RegistryIndex {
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

fn push_undo(active: &mut ActiveWorkspace) {
    active.undo = Some(UndoState {
        registry: (*active.registry).clone(),
        at: std::time::Instant::now(),
    });
}

#[derive(Debug, Clone)]
struct ActiveWorkspace {
    root: PathBuf,
    db_type: DriverKind,
    registry: Arc<RegistryDocument>,
    index: RegistryIndex,
    undo: Option<UndoState>,
    batch_undo: Option<Arc<RegistryDocument>>,
}

#[tauri::command]
async fn scan(input: ConnectionInput, app: tauri::AppHandle) -> Result<ScanResult, String> {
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
fn cancel_running_task(task_id: String, registry: State<'_, cache::TaskCancelRegistry>) -> bool {
    registry.cancel(task_id.trim())
}

#[tauri::command]
fn scan_progress(state: State<'_, DesktopState>) -> Option<ScanProgress> {
    state
        .scan_progress
        .lock()
        .ok()
        .and_then(|guard| guard.clone())
}

#[derive(Debug, Clone, Serialize)]
pub struct SemanticProgress {
    pub phase: String,
    pub current: usize,
    pub total: usize,
    pub percent: u8,
    pub detail: Option<String>,
}

#[derive(Debug, Default)]
pub struct SemanticControl {
    progress: Mutex<Option<SemanticProgress>>,
    canceled: AtomicBool,
}

impl dbcanon_core::semantic_check::SemanticCheckSink for SemanticControl {
    fn progress(&self, phase: &str, current: usize, total: usize, detail: Option<&str>) {
        let percent = match phase {
            "prepare" => 4,
            "sample" if total == 0 => 70,
            "sample" => 8 + ((current.min(total) * 62) / total) as u8,
            "render" => 85,
            _ => 0,
        };
        if let Ok(mut guard) = self.progress.lock() {
            *guard = Some(SemanticProgress {
                phase: phase.to_string(),
                current,
                total,
                percent,
                detail: detail.map(str::to_string),
            });
        }
    }

    fn canceled(&self) -> bool {
        self.canceled.load(Ordering::Relaxed)
    }
}

#[derive(Debug, Default)]
pub struct SemanticRuntime {
    active: Mutex<Option<Arc<SemanticControl>>>,
}

#[tauri::command]
fn semantic_audit_progress(runtime: State<'_, SemanticRuntime>) -> Option<SemanticProgress> {
    let active = runtime.active.lock().ok()?;
    let control = active.as_ref()?;
    let progress = control.progress.lock().ok()?;
    progress.clone()
}

#[tauri::command]
fn semantic_audit_cancel(runtime: State<'_, SemanticRuntime>) -> bool {
    match runtime.active.lock() {
        Ok(guard) => match guard.as_ref() {
            Some(control) => {
                control.canceled.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        },
        Err(_) => false,
    }
}

fn ensure_snapshot_belongs_to_connection(
    root: &Path,
    connection_id: Option<&str>,
) -> Result<(), DbCanonError> {
    let Some(connection_id) = connection_id
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Ok(());
    };
    let meta = ProjectPaths::new(root).load_meta()?;
    match meta.connection_id {
        Some(snapshot_id) if snapshot_id != connection_id => Err(DbCanonError::Io(
            "当前快照来自其他数据连接，请先对该连接重新扫描".to_string(),
        )),
        _ => Ok(()),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SemanticAuditResult {
    pub report: dbcanon_core::semantic_check::SemanticCheckReport,
    pub markdown: String,
    pub ai_prompt: String,
    pub directory: String,
    pub markdown_path: String,
    pub csv_path: String,
    pub changes: dbcanon_core::semantic_check::SemanticChanges,
}

#[tauri::command]
async fn semantic_audit(
    input: ConnectionInput,
    runtime: State<'_, SemanticRuntime>,
) -> Result<SemanticAuditResult, String> {
    let control = Arc::new(SemanticControl::default());
    if let Ok(mut guard) = control.progress.lock() {
        *guard = Some(SemanticProgress {
            phase: "prepare".to_string(),
            current: 0,
            total: 0,
            percent: 1,
            detail: None,
        });
    }
    if let Ok(mut guard) = runtime.active.lock() {
        *guard = Some(Arc::clone(&control));
    }
    let cleanup = Arc::clone(&control);
    let log_project = input.project_root.clone();
    let log_tables = input.tables.as_ref().map(|items| items.len()).unwrap_or(0);
    let log_fields = input.fields.as_ref().map(|items| items.len()).unwrap_or(0);
    append_run_log(&format!(
        "semantic start project={} tables={} fields={} sample_rows={:?} max_tables={:?} concurrency={:?}",
        log_project,
        log_tables,
        log_fields,
        input.sample_rows,
        input.max_tables,
        input.concurrency
    ));
    let started = std::time::Instant::now();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        command_result(|| {
            let root = PathBuf::from(require_text(Some(&input.project_root), "project root")?);
            ensure_snapshot_belongs_to_connection(&root, input.connection_id.as_deref())?;
            let target = target_from(&input)?;
            let password = resolve_password(&input)?;
            let driver = connections::build_driver(&target.config, password.as_deref())?;
            let sample_rows = input
                .sample_rows
                .map(|value| value as usize)
                .unwrap_or(dbcanon_core::semantic_check::DEFAULT_SAMPLE_ROWS);
            let max_tables = input
                .max_tables
                .map(|value| value as usize)
                .unwrap_or(dbcanon_core::semantic_check::DEFAULT_MAX_TABLES);
            let fields: Option<Vec<(String, String)>> = input.fields.as_ref().map(|items| {
                items
                    .iter()
                    .map(|item| (item.table.clone(), item.column.clone()))
                    .collect()
            });
            let tuning = dbcanon_core::semantic_check::SemanticCheckTuning {
                concurrency: input
                    .concurrency
                    .map(|value| value as usize)
                    .unwrap_or(dbcanon_core::semantic_check::DEFAULT_CONCURRENCY),
                timeout_seconds: input
                    .timeout_seconds
                    .unwrap_or(dbcanon_core::semantic_check::DEFAULT_TIMEOUT_SECONDS),
                batch_columns: input
                    .batch_columns
                    .map(|value| value as usize)
                    .unwrap_or(dbcanon_core::semantic_check::DEFAULT_BATCH_COLUMNS),
                pause_ms: input.pause_ms.unwrap_or(0),
            }
            .normalized();
            let mut report = tauri::async_runtime::block_on(
                dbcanon_core::semantic_check::run_semantic_check_observed_with_tuning(
                    driver.as_ref(),
                    &root,
                    sample_rows,
                    max_tables,
                    input.tables.as_deref(),
                    fields.as_deref(),
                    tuning,
                    Some(&*control),
                ),
            )?;
            let changes = dbcanon_core::semantic_check::record_audit(&root, &mut report)?;
            let markdown = dbcanon_core::semantic_check::render_checklist_markdown(&report);
            let ai_prompt = dbcanon_core::semantic_check::render_ai_prompt(&report);
            let csv = dbcanon_core::semantic_check::render_checklist_csv(&report);
            let directory = root.join("semantic-check");
            fs::create_dir_all(&directory).map_err(|error| DbCanonError::Io(error.to_string()))?;
            let markdown_path = directory.join("semantic-checklist.md");
            let csv_path = directory.join("semantic-checklist.csv");
            dbcanon_export::write_text_atomic(&markdown_path, &markdown)?;
            dbcanon_export::write_text_atomic(&csv_path, &csv)?;
            let history = directory.join("history");
            fs::create_dir_all(&history).map_err(|error| DbCanonError::Io(error.to_string()))?;
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis();
            dbcanon_export::write_text_atomic(
                &history.join(format!("semantic-checklist-{stamp}.md")),
                &markdown,
            )?;
            dbcanon_export::write_text_atomic(
                &history.join(format!("semantic-checklist-{stamp}.csv")),
                &csv,
            )?;
            Ok(SemanticAuditResult {
                report,
                markdown,
                ai_prompt,
                directory: directory.to_string_lossy().into_owned(),
                markdown_path: markdown_path.to_string_lossy().into_owned(),
                csv_path: csv_path.to_string_lossy().into_owned(),
                changes,
            })
        })
    })
    .await;
    let elapsed_ms = started.elapsed().as_millis();
    match &outcome {
        Ok(Ok(result)) => append_run_log(&format!(
            "semantic done project={} fields={} mismatch={} partial={} ok={} info={} unknown={} tables={} queries={} elapsed_ms={}",
            log_project,
            result.report.checked_fields,
            result.report.mismatch_fields,
            result.report.partial_fields,
            result.report.ok_fields,
            result.report.info_fields,
            result.report.unknown_fields,
            result.report.sampled_tables,
            result.report.queries,
            elapsed_ms
        )),
        Ok(Err(error)) => append_run_log(&format!(
            "semantic failed project={} elapsed_ms={} error={}",
            log_project,
            elapsed_ms,
            log_text(error)
        )),
        Err(error) => append_run_log(&format!(
            "semantic failed project={} elapsed_ms={} error={}",
            log_project,
            elapsed_ms,
            log_text(&error.to_string())
        )),
    }
    if let Ok(mut guard) = runtime.active.lock() {
        if guard
            .as_ref()
            .is_some_and(|item| Arc::ptr_eq(item, &cleanup))
        {
            *guard = None;
        }
    }
    outcome.map_err(|error| format!("semantic audit task failed: {error}"))?
}

#[derive(Debug, Clone, Deserialize)]
pub struct SemanticFieldsInput {
    pub project_root: String,
    #[serde(default)]
    pub connection_id: Option<String>,
}

#[tauri::command]
fn semantic_fields(
    input: SemanticFieldsInput,
) -> Result<Vec<dbcanon_core::semantic_check::SemanticFieldPreview>, String> {
    command_result(|| {
        let root = PathBuf::from(require_text(Some(&input.project_root), "project root")?);
        ensure_snapshot_belongs_to_connection(&root, input.connection_id.as_deref())?;
        dbcanon_core::semantic_check::list_semantic_fields(&root, None)
    })
}
#[tauri::command]
async fn semantic_sample_fields(
    input: ConnectionInput,
) -> Result<Vec<dbcanon_core::semantic_check::SemanticCheckRow>, String> {
    let log_project = input.project_root.clone();
    let log_fields = input.fields.as_ref().map(|items| items.len()).unwrap_or(0);
    append_run_log(&format!(
        "sample start project={} fields={}",
        log_project, log_fields
    ));
    let started = std::time::Instant::now();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        command_result(|| {
            let root = PathBuf::from(require_text(Some(&input.project_root), "project root")?);
            let refs = input.fields.as_ref().ok_or_else(|| {
                DbCanonError::InvalidInput("fields are required for sampling".to_string())
            })?;
            let fields: Vec<(String, String)> = refs
                .iter()
                .map(|item| (item.table.clone(), item.column.clone()))
                .collect();
            if fields.is_empty() {
                return Err(DbCanonError::InvalidInput(
                    "at least one field is required for sampling".to_string(),
                ));
            }
            ensure_snapshot_belongs_to_connection(&root, input.connection_id.as_deref())?;
            let target = target_from(&input)?;
            let password = resolve_password(&input)?;
            let driver = connections::build_driver(&target.config, password.as_deref())?;
            let sample_rows = input
                .sample_rows
                .map(|value| value as usize)
                .unwrap_or(dbcanon_core::semantic_check::DEFAULT_SAMPLE_ROWS);
            let tuning = dbcanon_core::semantic_check::SemanticCheckTuning {
                concurrency: 2,
                timeout_seconds: input
                    .timeout_seconds
                    .unwrap_or(dbcanon_core::semantic_check::DEFAULT_TIMEOUT_SECONDS),
                batch_columns: dbcanon_core::semantic_check::DEFAULT_BATCH_COLUMNS,
                pause_ms: 0,
            }
            .normalized();
            tauri::async_runtime::block_on(dbcanon_core::semantic_check::sample_semantic_fields(
                driver.as_ref(),
                &root,
                &fields,
                sample_rows,
                tuning,
            ))
        })
    })
    .await;
    let elapsed_ms = started.elapsed().as_millis();
    match &outcome {
        Ok(Ok(rows)) => append_run_log(&format!(
            "sample done project={} fields={} rows={} elapsed_ms={}",
            log_project,
            log_fields,
            rows.len(),
            elapsed_ms
        )),
        Ok(Err(error)) => append_run_log(&format!(
            "sample failed project={} elapsed_ms={} error={}",
            log_project,
            elapsed_ms,
            log_text(error)
        )),
        Err(error) => append_run_log(&format!(
            "sample failed project={} elapsed_ms={} error={}",
            log_project,
            elapsed_ms,
            log_text(&error.to_string())
        )),
    }
    outcome.map_err(|error| format!("semantic sample task failed: {error}"))?
}

#[derive(Debug, Clone, Deserialize)]
pub struct SemanticReportInput {
    pub project_root: String,
}

#[tauri::command]
fn semantic_report(
    input: SemanticReportInput,
) -> Result<Option<dbcanon_core::semantic_check::SemanticAuditView>, String> {
    command_result(|| {
        let root = PathBuf::from(require_text(Some(&input.project_root), "project root")?);
        Ok(dbcanon_core::semantic_check::load_audit_view(&root))
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct SemanticChecklistText {
    pub markdown: String,
    pub csv: String,
    pub ai_prompt: String,
    pub directory: String,
    pub markdown_path: String,
    pub csv_path: String,
}

#[tauri::command]
fn semantic_checklist_text(input: SemanticReportInput) -> Result<SemanticChecklistText, String> {
    command_result(|| {
        let root = PathBuf::from(require_text(Some(&input.project_root), "project root")?);
        let view = dbcanon_core::semantic_check::load_audit_view(&root).ok_or_else(|| {
            DbCanonError::InvalidInput("尚未生成语义核对清单，请先开始核对".to_string())
        })?;
        let report = &view.report;
        let directory = root.join("semantic-check");
        let markdown_path = directory.join("semantic-checklist.md");
        let csv_path = directory.join("semantic-checklist.csv");
        Ok(SemanticChecklistText {
            markdown: dbcanon_core::semantic_check::render_checklist_markdown(report),
            csv: dbcanon_core::semantic_check::render_checklist_csv(report),
            ai_prompt: dbcanon_core::semantic_check::render_ai_prompt(report),
            directory: directory.to_string_lossy().into_owned(),
            markdown_path: markdown_path.to_string_lossy().into_owned(),
            csv_path: csv_path.to_string_lossy().into_owned(),
        })
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct SemanticResolveInput {
    pub project_root: String,
    pub table: String,
    pub column: String,
    pub action: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub actor: Option<String>,
}

#[tauri::command]
fn semantic_resolve(
    input: SemanticResolveInput,
) -> Result<dbcanon_core::semantic_check::SemanticAuditView, String> {
    command_result(|| {
        let root = PathBuf::from(require_text(Some(&input.project_root), "project root")?);
        dbcanon_core::semantic_check::resolve_finding(
            &root,
            &input.table,
            &input.column,
            &input.action,
            input.note.as_deref(),
            input.actor.as_deref().unwrap_or(""),
        )
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct SemanticReopenInput {
    pub project_root: String,
    pub table: String,
    pub column: String,
}

#[tauri::command]
fn semantic_reopen(
    input: SemanticReopenInput,
) -> Result<dbcanon_core::semantic_check::SemanticAuditView, String> {
    command_result(|| {
        let root = PathBuf::from(require_text(Some(&input.project_root), "project root")?);
        dbcanon_core::semantic_check::reopen_finding(&root, &input.table, &input.column)
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct SemanticFieldKeyInput {
    pub table: String,
    pub column: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SemanticResolveBatchInput {
    pub project_root: String,
    #[serde(default)]
    pub items: Vec<SemanticFieldKeyInput>,
    pub action: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub actor: Option<String>,
}

#[tauri::command]
fn semantic_resolve_batch(
    input: SemanticResolveBatchInput,
) -> Result<dbcanon_core::semantic_check::SemanticAuditView, String> {
    command_result(|| {
        let root = PathBuf::from(require_text(Some(&input.project_root), "project root")?);
        let items: Vec<(String, String)> = input
            .items
            .iter()
            .map(|item| (item.table.clone(), item.column.clone()))
            .collect();
        dbcanon_core::semantic_check::resolve_findings_batch(
            &root,
            &items,
            &input.action,
            input.note.as_deref(),
            input.actor.as_deref().unwrap_or(""),
        )
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct SemanticReopenBatchInput {
    pub project_root: String,
    #[serde(default)]
    pub items: Vec<SemanticFieldKeyInput>,
}

#[tauri::command]
fn semantic_reopen_batch(
    input: SemanticReopenBatchInput,
) -> Result<dbcanon_core::semantic_check::SemanticAuditView, String> {
    command_result(|| {
        let root = PathBuf::from(require_text(Some(&input.project_root), "project root")?);
        let items: Vec<(String, String)> = input
            .items
            .iter()
            .map(|item| (item.table.clone(), item.column.clone()))
            .collect();
        dbcanon_core::semantic_check::reopen_findings_batch(&root, &items)
    })
}

fn scan_impl(input: ConnectionInput, state: &DesktopState) -> Result<ScanResult, String> {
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

fn project_registry_outcome(root: &Path) -> Result<ProjectRegistryOutcome, DbCanonError> {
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
fn load_registry(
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
fn confirm_concept(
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
fn annotation_save(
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
fn governance_save_table(
    input: crate::catalog::GovernanceTableInput,
) -> Result<dbcanon_types::governance::TableGovernance, String> {
    save_governance_table(input)
}

#[tauri::command]
fn governance_save_column(
    input: crate::catalog::GovernanceColumnInput,
) -> Result<dbcanon_types::governance::EffectiveColumnGovernance, String> {
    save_governance_column(input)
}

#[tauri::command]
fn governance_audit(
    input: crate::catalog::GovernanceProjectInput,
) -> Result<dbcanon_core::governance::GovernanceAuditReport, String> {
    run_governance_audit(input)
}

#[tauri::command]
fn governance_prune_stale(
    input: crate::catalog::GovernanceProjectInput,
) -> Result<dbcanon_core::governance::PruneStaleResult, String> {
    run_governance_prune_stale(input)
}

#[tauri::command]
fn governance_batch_triage(
    input: crate::catalog::GovernanceBatchTriageInput,
) -> Result<crate::catalog::GovernanceBatchTriageResult, String> {
    run_governance_batch_triage(input)
}

#[tauri::command]
fn governance_conflicts(
    input: crate::catalog::GovernanceProjectInput,
) -> Result<Vec<dbcanon_core::governance::GovernanceConflict>, String> {
    run_governance_conflicts(input)
}

#[tauri::command]
fn governance_audit_log(
    input: crate::catalog::GovernanceProjectInput,
) -> Result<crate::catalog::GovernanceAuditLogView, String> {
    run_governance_audit_log(input)
}

#[tauri::command]
fn governance_add_pii_ignore(
    input: crate::catalog::GovernancePiiIgnoreInput,
) -> Result<crate::catalog::GovernanceAuditLogView, String> {
    run_governance_add_pii_ignore(input)
}

#[tauri::command]
fn governance_remove_pii_ignore(
    input: crate::catalog::GovernancePiiIgnoreInput,
) -> Result<crate::catalog::GovernanceAuditLogView, String> {
    run_governance_remove_pii_ignore(input)
}

#[tauri::command]
fn export_standard_contract(
    input: crate::catalog::ExportStandardContractInput,
) -> Result<crate::catalog::ExportStandardContractResult, String> {
    run_export_standard_contract(input)
}

#[tauri::command]
async fn catalog_overview(
    input: crate::catalog::ProjectRootInput,
) -> Result<crate::catalog::CatalogOverview, String> {
    tauri::async_runtime::spawn_blocking(move || run_catalog_overview(input))
        .await
        .map_err(|error| format!("catalog_overview task failed: {error}"))?
}

#[tauri::command]
async fn table_detail(
    input: crate::catalog::TableDetailInput,
) -> Result<crate::catalog::TableDetail, String> {
    tauri::async_runtime::spawn_blocking(move || run_table_detail(input))
        .await
        .map_err(|error| format!("table_detail task failed: {error}"))?
}

#[tauri::command]
async fn export_ai_kb(
    input: crate::catalog::ExportAiKbInput,
) -> Result<crate::catalog::ExportAiKbResult, String> {
    tauri::async_runtime::spawn_blocking(move || run_export_ai_kb(input))
        .await
        .map_err(|error| format!("export_ai_kb task failed: {error}"))?
}

#[tauri::command]
async fn lineage_catalog_overview(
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
async fn lineage_ego_graph(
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
fn lineage_save(
    input: crate::lineage::LineageSaveInput,
    cache_state: State<'_, cache::AppCache>,
) -> Result<dbcanon_core::lineage::LineageIndexEntry, String> {
    let root = input.project_root.clone();
    let result = run_lineage_save(input)?;
    cache_state.invalidate_project(Path::new(root.trim()));
    Ok(result)
}

#[tauri::command]
fn lineage_delete(
    input: crate::lineage::LineageIdInput,
    cache_state: State<'_, cache::AppCache>,
) -> Result<bool, String> {
    let root = input.project_root.clone();
    let result = run_lineage_delete(input)?;
    cache_state.invalidate_project(Path::new(root.trim()));
    Ok(result)
}

#[tauri::command]
fn lineage_review(
    input: crate::lineage::LineageReviewInput,
    cache_state: State<'_, cache::AppCache>,
) -> Result<dbcanon_core::lineage::LineageGraph, String> {
    let root = input.project_root.clone();
    let result = run_lineage_review(input)?;
    cache_state.invalidate_project(Path::new(root.trim()));
    Ok(result)
}

#[tauri::command]
async fn lineage_batch_review(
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
fn confirm_group(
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
fn confirm_prefill_batch(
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
fn undo_batch(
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
fn registry_ignore(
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
fn registry_similar_clusters(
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
fn registry_similar_refs(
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
fn confirm_mappings_batch(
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
fn resolve_issue(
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

fn active_summary(active: &ActiveWorkspace) -> RegistrySummary {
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
fn registry_summary(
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
fn registry_page(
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
fn registry_detail(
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
fn registry_confirm(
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
fn registry_resolve(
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
fn registry_undo(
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
fn publish_dictionary(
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
fn scan_changes(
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

#[tauri::command]
fn export_report(
    input: ExportReportInput,
    state: State<'_, DesktopState>,
) -> Result<ExportResult, String> {
    command_result(|| {
        let mut active = state.active.lock().map_err(lock_error)?;
        let active = active.as_mut().ok_or_else(|| {
            DbCanonError::InvalidInput(
                "scan or load a project before exporting a report".to_string(),
            )
        })?;
        if active.root != Path::new(&require_text(Some(&input.project_root), "project root")?) {
            return Err(DbCanonError::InvalidInput(
                "project root does not match the active workspace".to_string(),
            ));
        }
        let options = BundleOptions {
            fix_dialect: FixDialect::for_driver(active.db_type),
            fix_options: Default::default(),
            lang: dbcanon_types::ExportLang::Zh,
        };
        let paths = ProjectPaths::new(&active.root);
        if paths.report_dir().exists() {
            fs::remove_dir_all(paths.report_dir()).map_err(|error| {
                DbCanonError::Io(format!(
                    "cannot replace report directory {}: {error}",
                    paths.report_dir().display()
                ))
            })?;
        }
        let result: BundleResult = paths.export_report_bundle(&active.registry, options)?;
        paths.save_registry_replace(&active.registry)?;
        Ok(ExportResult {
            project_root: active.root.to_string_lossy().into_owned(),
            directory: result.directory.to_string_lossy().into_owned(),
            files: result
                .files
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect(),
        })
    })
}

#[tauri::command]
fn assets_generate(input: AssetsGenerateInput) -> Result<AssetsGenerateResult, String> {
    command_result(|| {
        let out_dir = PathBuf::from(require_text(Some(&input.out_dir), "output directory")?);
        let (snapshot, documents, dialect, source_kind, source_label) =
            match input.snapshot_path.as_deref().map(str::trim) {
                Some(path) if !path.is_empty() => {
                    let snapshot = read_snapshot_file(Path::new(path))?;
                    (
                        snapshot,
                        Vec::new(),
                        "sqlite".to_string(),
                        dbcanon_types::assets::SOURCE_SNAPSHOT_FILE,
                        path.to_string(),
                    )
                }
                _ => {
                    let connection = ConnectionInput {
                        project_root: String::new(),
                        driver: require_text(input.driver.as_deref(), "driver")?,
                        sqlite_path: input.sqlite_path.clone(),
                        host: input.host.clone(),
                        port: input.port,
                        database: input.database.clone(),
                        username: input.username.clone(),
                        name: input.name.clone(),
                        sql_directory: input.sql_directory.clone(),
                        connection_id: input.connection_id.clone(),
                        with_profile: input.with_profile,
                        sample_rows: None,
                        concurrency: None,
                        timeout_seconds: None,
                        batch_columns: None,
                        pause_ms: None,
                        max_tables: None,
                        tables: None,
                        fields: None,
                    };
                    let target = target_from(&connection)?;
                    let password = resolve_password(&connection)?;
                    let driver = connections::build_driver(&target.config, password.as_deref())?;
                    let snapshot = run_scan_metadata(driver.as_ref())?;
                    let dialect = dbcanon_drivers::dialect_name(target.config.db_type).to_string();
                    let root = out_dir.parent().unwrap_or_else(|| Path::new("."));
                    let documents = read_sql_documents(&connection, root)?;
                    (
                        snapshot,
                        documents,
                        dialect,
                        dbcanon_types::assets::SOURCE_CONNECTION,
                        target.config.name.clone(),
                    )
                }
            };
        let export_lang = match input.lang.as_deref().map(str::trim) {
            Some(value) if !value.is_empty() => dbcanon_types::ExportLang::parse(value)?,
            _ => dbcanon_types::ExportLang::En,
        };
        let agent_targets = if input.targets.is_empty() {
            vec![
                dbcanon_types::AgentTarget::Cursor,
                dbcanon_types::AgentTarget::Claude,
                dbcanon_types::AgentTarget::Agents,
            ]
        } else {
            let mut parsed = Vec::new();
            for item in &input.targets {
                let target = dbcanon_types::AgentTarget::parse(item)?;
                if !parsed.contains(&target) {
                    parsed.push(target);
                }
            }
            parsed
        };
        let annotations_path = out_dir
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("annotations.yaml");
        let loaded_annotations =
            dbcanon_core::annotations::load_annotations_if_present(&annotations_path)?;
        let request = dbcanon_core::assets::AssetRequest {
            snapshot: &snapshot,
            documents: &documents,
            routine_dialect: &dialect,
            source_kind,
            source_label: &source_label,
            notes: vec![
                "metadata_only: 资产生成只采集只读元数据；列画像不进入知识库，故不逐表汇总"
                    .to_string(),
            ],
            include_temporary: input.include_temporary,
            annotations: &loaded_annotations,
            lang: export_lang,
            targets: agent_targets,
        };
        let previous_registry = load_registry_from_dir(&out_dir)
            .or_else(|| load_registry_from_dir(out_dir.parent().unwrap_or_else(|| Path::new("."))));
        let generation = dbcanon_core::assets::generate_assets_with_previous(
            &request,
            &out_dir,
            previous_registry.as_ref(),
        )?;
        let mut files: Vec<String> = generation
            .files
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        let project_root_dir = out_dir
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        if let Some(changeset) = write_changeset_into(&project_root_dir, &out_dir) {
            files.push(changeset.to_string_lossy().into_owned());
        }
        Ok(AssetsGenerateResult {
            out_dir: generation.directory.to_string_lossy().into_owned(),
            manifest: generation.manifest,
            files,
            gaps: Some(generation.gaps),
        })
    })
}

#[tauri::command]
fn assets_import_kb(input: AssetsImportInput) -> Result<AssetsImportResult, String> {
    command_result(|| {
        let kb_dir = require_text(Some(&input.kb_dir), "knowledge base directory")?;
        let out_dir = require_text(Some(&input.out_dir), "output directory")?;
        let kb = Path::new(&kb_dir);
        if !kb.is_dir() {
            return Err(DbCanonError::InvalidInput(format!(
                "knowledge base directory not found: {}",
                kb.display()
            )));
        }
        let target = Path::new(&out_dir);
        if target.exists() {
            let empty = target
                .read_dir()
                .map(|mut entries| entries.next().is_none())
                .unwrap_or(false);
            if !empty {
                return Err(DbCanonError::InvalidInput(format!(
                    "output directory must not exist or be empty: {}",
                    target.display()
                )));
            }
        }
        let generation = dbcanon_core::assets::import_knowledge(kb, target)?;
        Ok(AssetsImportResult {
            out_dir: generation.directory.to_string_lossy().into_owned(),
            manifest: generation.manifest,
            files: generation
                .files
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect(),
        })
    })
}

fn read_snapshot_file(path: &Path) -> Result<dbcanon_types::ScanSnapshot, DbCanonError> {
    if !path.is_file() {
        return Err(DbCanonError::InvalidInput(format!(
            "scan snapshot not found: {}",
            path.display()
        )));
    }
    let text = fs::read_to_string(path).map_err(|error| DbCanonError::Io(error.to_string()))?;
    serde_json::from_str(&text).map_err(|error| {
        DbCanonError::Parse(format!(
            "scan snapshot is not valid JSON: {}: {error}",
            path.display()
        ))
    })
}

fn load_registry_from_dir(dir: &Path) -> Option<RegistryDocument> {
    for path in [dir.join("registry.yaml"), dir.join("registry.json")] {
        if path.is_file() {
            if let Ok(text) = fs::read_to_string(&path) {
                if let Ok(registry) = dbcanon_export::registry::parse_registry_yaml(&text)
                    .or_else(|_| dbcanon_export::registry::parse_registry_json(&text))
                {
                    return Some(registry);
                }
            }
        }
    }
    None
}

fn read_snapshot_optional(path: &Path) -> Option<dbcanon_types::ScanSnapshot> {
    if !path.is_file() {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn load_column_types(dir: &Path) -> std::collections::BTreeMap<(String, String), String> {
    let mut types = std::collections::BTreeMap::new();
    if let Some(snapshot) = read_snapshot_optional(&dir.join("snapshot.json")) {
        for table in &snapshot.catalog.tables {
            for column in &table.columns {
                types.insert(
                    (table.name.clone(), column.name.clone()),
                    column.data_type.clone(),
                );
            }
        }
    }
    types
}

fn write_changeset_into(project_root: &Path, out_dir: &Path) -> Option<PathBuf> {
    let previous = read_snapshot_optional(&project_root.join("snapshot.previous.json"))
        .or_else(|| read_snapshot_optional(&out_dir.join("snapshot.previous.json")))?;
    let current = read_snapshot_optional(&out_dir.join("snapshot.json"))?;
    let (changes, _suppressed) = match load_registry_from_dir(out_dir)
        .or_else(|| load_registry_from_dir(project_root))
    {
        Some(registry) => dbcanon_core::changeset::review_changes(
            &previous,
            &current,
            &registry,
            "上一快照",
            "本次快照",
        ),
        None => (
            dbcanon_core::changeset::compare_snapshots(&previous, &current, "上一快照", "本次快照"),
            0,
        ),
    };
    let body =
        dbcanon_core::reports::render_changeset_report(&changes, dbcanon_types::ExportLang::Zh);
    let rel = format!(
        "{}/{}",
        dbcanon_core::reports::ASSET_REPORT_DIR,
        dbcanon_core::reports::CHANGESET_REPORT_FILE
    );
    let path = out_dir.join(&rel);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(&path, body).ok().map(|_| path)
}

#[tauri::command]
fn confirm_contract(input: ExportReportInput) -> Result<ConfirmContractResult, String> {
    command_result(|| {
        let root = PathBuf::from(require_text(Some(&input.project_root), "project root")?);
        let mut registry = load_registry_from_dir(&root).ok_or_else(|| {
            DbCanonError::InvalidInput(format!(
                "找不到注册表 registry.yaml/json：{}",
                root.display()
            ))
        })?;
        let contract_path = dbcanon_core::reports::locate_confirmed_contract(&root);
        if !contract_path.is_file() {
            return Err(DbCanonError::InvalidInput(format!(
                "口径文件不存在：{}（先发布或生成资产，编辑 报告/05-口径确认/05-1-已确认口径.md 后读回）",
                contract_path.display()
            )));
        }
        let text = fs::read_to_string(&contract_path)
            .map_err(|error| DbCanonError::Io(error.to_string()))?;
        let rows = dbcanon_export::confirmed::parse_confirmed_contract(&text)?;
        let mut saved_times = std::collections::BTreeMap::new();
        for row in &rows {
            if !row.confirmed_at.trim().is_empty() {
                saved_times.insert(row.field.clone(), row.confirmed_at.clone());
            }
        }
        let outcome = dbcanon_core::confirmed::apply_confirmed_contract_to_registry(
            &mut registry,
            &rows,
            &dbcanon_types::time::now_iso8601(),
        )?;
        let paths = ProjectPaths::new(&root);
        paths.save_registry_replace(&registry)?;
        let mut contract_rows = dbcanon_core::confirmed::contract_rows_from_registry(&registry);
        dbcanon_core::confirmed::apply_saved_times(&mut contract_rows, &saved_times);
        let body = dbcanon_export::confirmed::render_confirmed_contract(
            &contract_rows,
            dbcanon_types::ExportLang::Zh,
        );
        let canonical = dbcanon_core::reports::confirmed_contract_path();
        let write_path = if contract_path.ends_with(&canonical) {
            contract_path.clone()
        } else {
            root.join(&canonical)
        };
        if let Some(parent) = write_path.parent() {
            fs::create_dir_all(parent).map_err(|error| DbCanonError::Io(error.to_string()))?;
        }
        fs::write(&write_path, body).map_err(|error| DbCanonError::Io(error.to_string()))?;
        Ok(ConfirmContractResult {
            project_root: root.to_string_lossy().into_owned(),
            contract_path: write_path.to_string_lossy().into_owned(),
            confirmed: outcome.confirmed,
            added: outcome.added,
            changed: outcome.changed,
            unknown_fields: outcome.unknown_fields,
            only_in_registry: outcome.only_in_registry,
            notes: outcome.notes,
        })
    })
}

#[tauri::command]
fn sql_draft(input: SqlDraftInput) -> Result<SqlDraftResult, String> {
    command_result(|| {
        let root = PathBuf::from(require_text(Some(&input.project_root), "project root")?);
        let registry = load_registry_from_dir(&root).ok_or_else(|| {
            DbCanonError::InvalidInput(format!(
                "找不到注册表 registry.yaml/json：{}",
                root.display()
            ))
        })?;
        let rows = dbcanon_core::confirmed::contract_rows_from_registry(&registry);
        if rows.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "注册表里没有已确认字段；先确认字段再生成 SQL 草稿".to_string(),
            ));
        }
        let types = load_column_types(&root);
        let dialect_label = input.dialect.as_deref().unwrap_or("mysql").to_string();
        let mut items = Vec::new();
        for row in &rows {
            let Some((table, column)) = dbcanon_export::confirmed::split_field_ref(&row.field)
            else {
                continue;
            };
            items.push(dbcanon_export::sqldraft::ConfirmedDraftItem {
                data_type: types.get(&(table.clone(), column.clone())).cloned(),
                table,
                column,
                meaning: row.meaning.clone(),
                definition: if row.definition.trim().is_empty() {
                    None
                } else {
                    Some(row.definition.clone())
                },
            });
        }
        let generated_at = dbcanon_types::time::now_iso8601();
        let draft = dbcanon_export::sqldraft::render_confirmed_sql_draft(
            &dialect_label,
            &generated_at,
            &items,
        );
        let out_dir = match input.out_dir.as_deref() {
            Some(dir) if !dir.trim().is_empty() => PathBuf::from(dir),
            _ => dbcanon_core::reports::sql_draft_path(&root),
        };
        fs::create_dir_all(&out_dir).map_err(|error| DbCanonError::Io(error.to_string()))?;
        let draft_path = out_dir.join(format!("confirmed-{dialect_label}.sql"));
        fs::write(&draft_path, draft).map_err(|error| DbCanonError::Io(error.to_string()))?;
        let contract_path = dbcanon_core::reports::locate_confirmed_contract(&root);
        let prompt = dbcanon_export::sqldraft::render_ai_prompt(
            &contract_path.to_string_lossy(),
            &dialect_label,
            &draft_path.to_string_lossy(),
        );
        let prompt_path = out_dir.join(dbcanon_export::sqldraft::AI_PROMPT_FILE);
        fs::write(&prompt_path, prompt).map_err(|error| DbCanonError::Io(error.to_string()))?;
        Ok(SqlDraftResult {
            draft_path: draft_path.to_string_lossy().into_owned(),
            prompt_path: prompt_path.to_string_lossy().into_owned(),
            fields: items.len(),
            dialect: dialect_label,
        })
    })
}

#[tauri::command]
fn compare_changes(input: ExportReportInput) -> Result<CompareChangesResult, String> {
    command_result(|| {
        let root = PathBuf::from(require_text(Some(&input.project_root), "project root")?);
        let paths = ProjectPaths::new(&root);
        let current = paths.load_snapshot()?;
        let registry = load_registry_from_dir(&root);
        let Some(previous) = paths.load_previous_snapshot()? else {
            return Ok(CompareChangesResult {
                changes: dbcanon_types::changeset::ChangeSet::empty("当前快照", "当前快照"),
                suppressed: 0,
                has_previous: false,
                notes: vec!["还没有上一次扫描的快照，先扫描一次后再看变更".to_string()],
                report_path: None,
            });
        };
        let (changes, suppressed) = match &registry {
            Some(reg) => dbcanon_core::changeset::review_changes(
                &previous,
                &current,
                reg,
                "上一次扫描",
                "本次扫描",
            ),
            None => (
                dbcanon_core::changeset::compare_snapshots(
                    &previous,
                    &current,
                    "上一次扫描",
                    "本次扫描",
                ),
                0,
            ),
        };
        let body =
            dbcanon_core::reports::render_changeset_report(&changes, dbcanon_types::ExportLang::Zh);
        let rel = format!(
            "{}/{}",
            dbcanon_core::reports::ASSET_REPORT_DIR,
            dbcanon_core::reports::CHANGESET_REPORT_FILE
        );
        let path = root.join(&rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| DbCanonError::Io(error.to_string()))?;
        }
        fs::write(&path, body).map_err(|error| DbCanonError::Io(error.to_string()))?;
        Ok(CompareChangesResult {
            changes,
            suppressed,
            has_previous: true,
            notes: Vec::new(),
            report_path: Some(path.to_string_lossy().into_owned()),
        })
    })
}

pub fn registered_driver_factories() -> Vec<Arc<dyn DriverFactory>> {
    dbcanon_drivers::factories()
}

fn target_from(input: &ConnectionInput) -> Result<ConnectionTarget, DbCanonError> {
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
        DriverKind::Doris | DriverKind::Mysql | DriverKind::Postgres | DriverKind::ClickHouse => {
            ConnectionConfig {
                name,
                db_type,
                database: Some(require_text(input.database.as_deref(), "database")?),
                host: Some(require_text(input.host.as_deref(), "host")?),
                port: input.port,
                username: Some(require_text(input.username.as_deref(), "username")?),
            }
        }
    };
    Ok(ConnectionTarget { config })
}

fn read_sql_documents(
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

fn require_text(value: Option<&str>, label: &str) -> Result<String, DbCanonError> {
    let text = value.unwrap_or_default().trim();
    if text.is_empty() {
        Err(DbCanonError::InvalidInput(format!("{label} is required")))
    } else {
        Ok(text.to_string())
    }
}

fn lock_error<T>(_error: std::sync::PoisonError<T>) -> DbCanonError {
    DbCanonError::InvalidInput("desktop state is unavailable".to_string())
}

pub(crate) fn command_result<T>(
    operation: impl FnOnce() -> Result<T, DbCanonError>,
) -> Result<T, String> {
    operation().map_err(|error| error.to_string())
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConnectionIdInput {
    pub connection_id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConnectionImportInput {
    pub profiles: Vec<connections::LegacyConnectionProfile>,
}

fn scan_mode_note(with_profile: bool) -> String {
    if with_profile {
        "profiles: 已汇总列级数据特征（with_profile=true）".to_string()
    } else {
        "metadata_only: 仅采集只读元数据，未运行列画像（with_profile=false）".to_string()
    }
}

fn resolve_password(input: &ConnectionInput) -> Result<Option<String>, DbCanonError> {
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

fn password_from_env(kind: DriverKind) -> Option<String> {
    let vars: &[&str] = match kind {
        DriverKind::Sqlite => return None,
        DriverKind::Mysql => &["DBCANON_MYSQL_PASSWORD"],
        DriverKind::Postgres => &["DBCANON_POSTGRES_PASSWORD"],
        DriverKind::Doris => &["DBCANON_DORIS_PASSWORD", "GOV_DORIS_PASSWORD"],
        DriverKind::ClickHouse => &["DBCANON_CLICKHOUSE_PASSWORD"],
    };
    vars.iter().find_map(|name| {
        std::env::var(name)
            .ok()
            .filter(|value| !value.trim().is_empty())
    })
}

#[cfg(test)]
fn run_scan(driver: &dyn Driver, with_profile: bool) -> Result<ScanSnapshot, DbCanonError> {
    run_scan_observed(driver, with_profile, None)
}

fn run_scan_observed(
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

fn run_scan_metadata(driver: &dyn Driver) -> Result<ScanSnapshot, DbCanonError> {
    tauri::async_runtime::block_on(dbcanon_core::scan::scan_metadata_with_driver(driver))
}

#[tauri::command]
fn connection_catalog() -> Vec<ConnectionTypeDescriptor> {
    connections::connection_catalog()
}

#[tauri::command]
fn connection_list() -> Result<Vec<ConnectionProfile>, String> {
    command_result(|| connections::list_connections(&app_data_dir()))
}

#[tauri::command]
fn connection_save(input: ConnectionSaveInput) -> Result<ConnectionSaveResult, String> {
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
fn connection_delete(input: ConnectionIdInput) -> Result<(), String> {
    command_result(|| {
        let id = require_text(Some(&input.connection_id), "connection id")?;
        connections::delete_connection(&app_data_dir(), &id)
    })
}

#[tauri::command]
fn connection_test(input: ConnectionIdInput) -> Result<ConnectionTestResult, String> {
    command_result(|| {
        let id = require_text(Some(&input.connection_id), "connection id")?;
        connections::test_saved_connection(&app_data_dir(), &id)
    })
}

#[tauri::command]
fn connection_import_legacy(input: ConnectionImportInput) -> Result<usize, String> {
    command_result(|| connections::import_legacy(&app_data_dir(), &input.profiles))
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetsLoadInput {
    pub out_dir: String,
}

#[tauri::command]
fn assets_load(input: AssetsLoadInput) -> Result<AssetsGenerateResult, String> {
    command_result(|| {
        let out_dir = PathBuf::from(require_text(Some(&input.out_dir), "output directory")?);
        let manifest_path = out_dir.join(dbcanon_core::assets::MANIFEST_FILE);
        if !manifest_path.is_file() {
            return Err(DbCanonError::InvalidInput(format!(
                "no generated assets found under: {}",
                out_dir.display()
            )));
        }
        let manifest_text = fs::read_to_string(&manifest_path)
            .map_err(|error| DbCanonError::Io(error.to_string()))?;
        let manifest: dbcanon_types::assets::AssetManifest = serde_json::from_str(&manifest_text)
            .map_err(|error| {
            DbCanonError::Parse(format!("manifest.json is not valid: {error}"))
        })?;
        let gaps_path = out_dir.join(dbcanon_core::assets::GAPS_JSON_FILE);
        let gaps = if gaps_path.is_file() {
            let text = fs::read_to_string(&gaps_path)
                .map_err(|error| DbCanonError::Io(error.to_string()))?;
            Some(
                serde_json::from_str::<dbcanon_types::assets::GapReport>(&text).map_err(
                    |error| DbCanonError::Parse(format!("gaps.json is not valid: {error}")),
                )?,
            )
        } else {
            None
        };
        let files = manifest
            .files
            .iter()
            .map(|file| out_dir.join(&file.path).to_string_lossy().into_owned())
            .collect();
        Ok(AssetsGenerateResult {
            out_dir: out_dir.to_string_lossy().into_owned(),
            manifest,
            files,
            gaps,
        })
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct OpenPathInput {
    pub path: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OpenUrlInput {
    pub url: String,
}

#[tauri::command]
fn open_path(input: OpenPathInput) -> Result<(), String> {
    command_result(|| {
        let path = PathBuf::from(require_text(Some(&input.path), "path")?);
        if !path.exists() {
            return Err(DbCanonError::InvalidInput(format!(
                "path not found: {}",
                path.display()
            )));
        }
        spawn_open(&path)?;
        Ok(())
    })
}

#[tauri::command]
fn open_url(input: OpenUrlInput) -> Result<(), String> {
    command_result(|| {
        let url = require_text(Some(&input.url), "url")?;
        open_external(url.trim())
    })
}

fn open_external(url: &str) -> Result<(), DbCanonError> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(DbCanonError::InvalidInput(
            "only http(s) urls can be opened".to_string(),
        ));
    }
    if url.len() > 2048
        || url
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control() || ch == '"')
    {
        return Err(DbCanonError::InvalidInput("invalid url".to_string()));
    }
    #[cfg(target_os = "windows")]
    {
        use windows::core::HSTRING;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let code = unsafe {
            ShellExecuteW(
                None,
                &HSTRING::from("open"),
                &HSTRING::from(url),
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
        if code.0 as isize <= 32 {
            return Err(DbCanonError::Io(
                "failed to open the url in the default browser".to_string(),
            ));
        }
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|error| DbCanonError::Io(error.to_string()))?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|error| DbCanonError::Io(error.to_string()))?;
        Ok(())
    }
}

fn spawn_open(path: &Path) -> Result<(), DbCanonError> {
    #[cfg(target_os = "windows")]
    {
        if path.is_dir() {
            std::process::Command::new("explorer")
                .arg(path)
                .spawn()
                .map_err(|error| DbCanonError::Io(error.to_string()))?;
            return Ok(());
        }
        std::process::Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(path)
            .spawn()
            .map_err(|error| DbCanonError::Io(error.to_string()))?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(path)
            .spawn()
            .map_err(|error| DbCanonError::Io(error.to_string()))?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|error| DbCanonError::Io(error.to_string()))?;
        Ok(())
    }
}

fn describe_update_error(error: tauri_plugin_updater::Error) -> String {
    use tauri_plugin_updater::Error;
    match error {
        Error::ReleaseNotFound => "更新源里还没有可用版本（尚未发布或地址不对）。".to_string(),
        Error::TargetNotFound(target) => format!("更新源没有列出当前平台的安装包（{target}）。"),
        Error::EmptyEndpoints => "没有配置更新源地址。".to_string(),
        Error::Network(_) | Error::Reqwest(_) => "连不上更新源，检查网络后重试。".to_string(),
        Error::Minisign(_) => "安装包签名校验没通过，已中止安装。".to_string(),
        other => format!("更新失败：{other}"),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AppVersionInfo {
    pub version: String,
    pub identifier: String,
    pub target: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateCheck {
    pub current: String,
    pub latest: Option<String>,
    pub notes: Option<String>,
    pub published: Option<String>,
    pub available: bool,
}

#[tauri::command]
fn app_version(app: tauri::AppHandle) -> AppVersionInfo {
    let package = app.package_info();
    AppVersionInfo {
        version: package.version.to_string(),
        identifier: app.config().identifier.clone(),
        target: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
    }
}

#[tauri::command]
async fn update_check(app: tauri::AppHandle) -> Result<UpdateCheck, String> {
    let current = app.package_info().version.to_string();
    let updater = app.updater().map_err(describe_update_error)?;
    let pending = updater.check().await.map_err(describe_update_error)?;
    Ok(match pending {
        Some(update) => UpdateCheck {
            current: update.current_version.clone(),
            latest: Some(update.version.clone()),
            notes: update.body.clone(),
            published: update
                .raw_json
                .get("pub_date")
                .and_then(|value| value.as_str())
                .map(|value| value.to_string()),
            available: true,
        },
        None => UpdateCheck {
            current,
            latest: None,
            notes: None,
            published: None,
            available: false,
        },
    })
}

#[tauri::command]
async fn update_install(app: tauri::AppHandle) -> Result<(), String> {
    let updater = app.updater().map_err(describe_update_error)?;
    let pending = updater.check().await.map_err(describe_update_error)?;
    let Some(update) = pending else {
        return Ok(());
    };
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(describe_update_error)?;
    Ok(())
}

#[tauri::command]
fn app_restart(app: tauri::AppHandle) {
    app.restart();
}

fn focus_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

const DEMO_SCHEMA_SQL: &str = include_str!("../../../fixtures/messy-demo/schema.sql");
const DEMO_SEED_SQL: &str = include_str!("../../../fixtures/messy-demo/seed.sql");
const DEMO_ANNOTATIONS_YAML: &str = include_str!("../../../fixtures/messy-demo/annotations.yaml");
const DEMO_QUERY_MONTHLY: &str =
    include_str!("../../../fixtures/messy-demo/queries/monthly_report.sql");
const DEMO_QUERY_REFUND: &str =
    include_str!("../../../fixtures/messy-demo/queries/refund_report.sql");

fn estimate_tokens(text: &str) -> usize {
    let chars = text.chars().count();
    chars.div_ceil(4)
}

fn read_context_preview_files(out_dir: &Path) -> ContextPreviewResult {
    let candidates: [(&str, &str, &str); 7] = [
        ("llms", "llms.txt", "llms.txt"),
        ("traps", "traps.md", "traps.md"),
        ("cursor", ".cursor/rules/db-context.mdc", "Cursor Rule"),
        ("claude", "CLAUDE.md", "CLAUDE.md"),
        ("agents", "AGENTS.md", "AGENTS.md"),
        ("mcp", "mcp.example.json", "MCP Config"),
        ("schema", "schema.json", "schema.json"),
    ];
    let mut files = Vec::new();
    for (key, rel_path, label) in candidates {
        let full = out_dir.join(rel_path);
        if let Ok(content) = fs::read_to_string(&full) {
            let bytes = content.len();
            let estimated_tokens = estimate_tokens(&content);
            files.push(ContextPreviewFile {
                key: key.to_string(),
                path: rel_path.to_string(),
                label: label.to_string(),
                content,
                bytes,
                estimated_tokens,
            });
        }
    }
    ContextPreviewResult {
        out_dir: out_dir.to_string_lossy().into_owned(),
        files,
    }
}

#[tauri::command]
fn context_preview(input: ContextPreviewInput) -> Result<ContextPreviewResult, String> {
    command_result(|| {
        let out_dir = PathBuf::from(require_text(Some(&input.out_dir), "output directory")?);
        Ok(read_context_preview_files(&out_dir))
    })
}

#[tauri::command]
fn bootstrap_demo(
    input: Option<DemoBootstrapInput>,
    state: State<'_, DesktopState>,
) -> Result<DemoBootstrapResult, String> {
    let lang = input.and_then(|item| item.lang);
    let demo_root = app_data_dir().join("demos").join("messy-demo");
    let queries_dir = demo_root.join("queries");
    fs::create_dir_all(&queries_dir).map_err(|error| error.to_string())?;
    let db_path = demo_root.join("demo.db");
    if db_path.exists() {
        let _ = fs::remove_file(&db_path);
    }
    let conn = rusqlite::Connection::open(&db_path).map_err(|error| error.to_string())?;
    conn.execute_batch(DEMO_SCHEMA_SQL)
        .map_err(|error| error.to_string())?;
    conn.execute_batch(DEMO_SEED_SQL)
        .map_err(|error| error.to_string())?;
    drop(conn);
    fs::write(demo_root.join("annotations.yaml"), DEMO_ANNOTATIONS_YAML)
        .map_err(|error| error.to_string())?;
    fs::write(queries_dir.join("monthly_report.sql"), DEMO_QUERY_MONTHLY)
        .map_err(|error| error.to_string())?;
    fs::write(queries_dir.join("refund_report.sql"), DEMO_QUERY_REFUND)
        .map_err(|error| error.to_string())?;

    let project_root = demo_root.to_string_lossy().into_owned();
    let sqlite_path = db_path.to_string_lossy().into_owned();
    let sql_directory = queries_dir.to_string_lossy().into_owned();
    let out_dir = demo_root.join("assets").to_string_lossy().into_owned();

    let scan_result = scan_impl(
        ConnectionInput {
            project_root: project_root.clone(),
            driver: "sqlite".to_string(),
            sqlite_path: Some(sqlite_path.clone()),
            host: None,
            port: None,
            database: None,
            username: None,
            name: Some("messy-demo".to_string()),
            sql_directory: Some(sql_directory.clone()),
            connection_id: None,
            with_profile: true,
            sample_rows: None,
            concurrency: None,
            timeout_seconds: None,
            batch_columns: None,
            pause_ms: None,
            max_tables: None,
            tables: None,
            fields: None,
        },
        state.inner(),
    )?;

    let assets_result = assets_generate(AssetsGenerateInput {
        snapshot_path: None,
        out_dir: out_dir.clone(),
        driver: Some("sqlite".to_string()),
        sqlite_path: Some(sqlite_path.clone()),
        host: None,
        port: None,
        database: None,
        username: None,
        name: Some("messy-demo".to_string()),
        sql_directory: Some(sql_directory.clone()),
        connection_id: None,
        with_profile: true,
        include_temporary: false,
        lang,
        targets: vec![
            "cursor".to_string(),
            "claude".to_string(),
            "agents".to_string(),
        ],
    })?;

    let preview = read_context_preview_files(Path::new(&out_dir));
    Ok(DemoBootstrapResult {
        project_root,
        sqlite_path,
        sql_directory,
        scan: scan_result,
        assets: assets_result,
        preview,
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            focus_main_window(app);
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(DesktopState::default())
        .manage(cache::AppCache::default())
        .manage(cache::TaskCancelRegistry::default())
        .manage(SemanticRuntime::default())
        .manage(query::QueryRuntime::new())
        .manage(scheduler::SchedulerRuntime::default())
        .setup(|app| {
            let _ = connections::migrate_legacy_connections(&app_data_dir());
            if let Some(window) = app.get_webview_window("main") {
                shell::configure(&window);
            }
            scheduler::install(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            scan,
            cancel_running_task,
            scan_progress,
            semantic_audit,
            semantic_fields,
            semantic_sample_fields,
            semantic_audit_progress,
            semantic_audit_cancel,
            semantic_report,
            semantic_checklist_text,
            semantic_resolve,
            semantic_reopen,
            semantic_resolve_batch,
            semantic_reopen_batch,
            app_restart,
            load_registry,
            confirm_concept,
            confirm_mappings_batch,
            resolve_issue,
            publish_dictionary,
            scan_changes,
            export_report,
            assets_generate,
            assets_import_kb,
            context_preview,
            bootstrap_demo,
            connection_catalog,
            connection_list,
            connection_save,
            connection_delete,
            connection_test,
            connection_test_draft,
            connection_import_legacy,
            assets_load,
            open_path,
            open_url,
            run_log_tail,
            path_check,
            app_version,
            update_check,
            update_install,
            confirm_contract,
            sql_draft,
            compare_changes,
            registry_summary,
            registry_page,
            registry_ignore,
            registry_similar_clusters,
            registry_similar_refs,
            confirm_group,
            confirm_prefill_batch,
            undo_batch,
            registry_detail,
            registry_confirm,
            registry_resolve,
            registry_undo,
            query_execute,
            query_cancel,
            query_history_list,
            saved_sql_list,
            saved_sql_save,
            saved_sql_open,
            catalog_overview,
            project_status,
            gate_status,
            catalog_fields,
            table_detail,
            relation_mark,
            annotation_save,
            governance_save_table,
            governance_save_column,
            governance_audit,
            governance_prune_stale,
            governance_batch_triage,
            governance_conflicts,
            governance_audit_log,
            governance_add_pii_ignore,
            governance_remove_pii_ignore,
            export_standard_contract,
            export_ai_kb,
            agent_env,
            agent_config,
            connection_meta_list,
            connection_meta_save,
            ai_config_get,
            ai_config_save,
            ai_probe,
            ai_probe_draft,
            ai_models,
            ai_models_draft,
            ai_lineage_analyze,
            lineage_analyze,
            lineage_save,
            lineage_list,
            lineage_get,
            lineage_delete,
            lineage_review,
            lineage_batch_review,
            lineage_search,
            lineage_staleness,
            lineage_catalog_overview,
            lineage_ego_graph,
            lineage_export_file,
            ai_explain_issue,
            ai_draft_comments,
            ai_draft_accept,
            ai_draft_accept_batch,
            ai_draft_reject,
            patrol_config_get,
            patrol_config_save,
            patrol_run_now,
            patrol_history_list,
            patrol_ledger,
            patrol_entry_detail,
            patrol_diff_entries,
            patrol_pin_entry,
            patrol_schedule_script,
            notify_config_get,
            notify_config_save,
            notify_send_test,
            notify_preview_digest,
            export_prefix_groups,
            export_bundle,
            export_status,
            export_artifact,
            remediation_preview,
            remediation_resolved_list,
            export_inventory
        ])
        .run(tauri::generate_context!())
        .expect("error while running dbcanon desktop");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    use dbcanon_driver::DriverInfo;
    use dbcanon_types::{
        Catalog, ConnectionStatus, ProfileRequest, QueryLimits, QueryResult, Routine, TableMeta,
        TableProfile,
    };

    static DATA_ENV_LOCK: Mutex<()> = Mutex::new(());

    fn input() -> ConnectionInput {
        ConnectionInput {
            project_root: "workspace".to_string(),
            driver: "sqlite".to_string(),
            sqlite_path: Some("fixtures/messy-demo/messy.db".to_string()),
            host: None,
            port: None,
            database: None,
            username: None,
            name: None,
            sql_directory: Some("fixtures/messy-demo/queries".to_string()),
            connection_id: None,
            with_profile: false,
            sample_rows: None,
            concurrency: None,
            timeout_seconds: None,
            batch_columns: None,
            pause_ms: None,
            max_tables: None,
            tables: None,
            fields: None,
        }
    }

    #[test]
    fn open_url_rejects_non_http_and_unsafe_urls() {
        assert!(open_external("file:///C:/Windows/win.ini").is_err());
        assert!(open_external("javascript:alert(1)").is_err());
        assert!(open_external("https://github.com/xueyue1113/dbcanon \"x").is_err());
        assert!(open_external("https://example.com/a b").is_err());
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-desktop-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn missing_registry_returns_friendly_state_instead_of_io_error() {
        let dir = temp_dir("missing-registry");
        let outcome = project_registry_outcome(&dir).unwrap();
        assert_eq!(outcome.status, "missing_registry");
        assert!(outcome.registry.is_none());
        assert!(!outcome.message.contains("no registry file found"));
        assert!(outcome.message.contains("一键"));
        assert!(!outcome.has_snapshot);
    }

    #[test]
    fn registry_present_reports_ready() {
        let dir = temp_dir("ready-registry");
        let paths = ProjectPaths::new(&dir);
        paths.save_registry(&RegistryDocument::new()).unwrap();
        let outcome = project_registry_outcome(&dir).unwrap();
        assert_eq!(outcome.status, "ready");
        assert!(outcome.registry.is_some());
        assert!(outcome.message.is_empty());
    }

    struct RecordingDriver {
        profile_calls: Arc<AtomicUsize>,
    }

    #[async_trait::async_trait]
    impl Driver for RecordingDriver {
        fn kind(&self) -> DriverKind {
            DriverKind::Sqlite
        }

        fn try_from_config(_config: &ConnectionTarget) -> Result<Self, DbCanonError> {
            Ok(Self {
                profile_calls: Arc::new(AtomicUsize::new(0)),
            })
        }

        fn info(&self) -> DriverInfo {
            DriverInfo {
                kind: DriverKind::Sqlite,
                name: "recording".to_string(),
                description: "read-only recorder".to_string(),
                default_port: None,
            }
        }

        async fn test(&self) -> Result<ConnectionStatus, DbCanonError> {
            Ok(ConnectionStatus {
                ok: true,
                message: "ok".to_string(),
            })
        }

        async fn catalog(&self) -> Result<Catalog, DbCanonError> {
            Ok(Catalog {
                foreign_keys: Default::default(),
                tables: vec![TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: Vec::new(),
                }],
            })
        }

        async fn routines(&self) -> Result<Vec<Routine>, DbCanonError> {
            Ok(Vec::new())
        }

        async fn profile(&self, _request: ProfileRequest) -> Result<TableProfile, DbCanonError> {
            self.profile_calls.fetch_add(1, Ordering::Relaxed);
            Ok(TableProfile::default())
        }

        async fn execute_readonly(
            &self,
            _sql: &str,
            _limits: QueryLimits,
        ) -> Result<QueryResult, DbCanonError> {
            Ok(QueryResult::default())
        }
    }

    #[test]
    fn scan_mode_note_marks_metadata_only() {
        assert!(scan_mode_note(false).contains("metadata_only"));
        assert!(scan_mode_note(true).contains("with_profile=true"));
    }

    #[test]
    fn metadata_scan_skips_profiling_by_default() {
        let counter = Arc::new(AtomicUsize::new(0));
        let driver = RecordingDriver {
            profile_calls: Arc::clone(&counter),
        };
        let snapshot = run_scan(&driver, false).unwrap();
        assert_eq!(counter.load(Ordering::Relaxed), 0);
        assert!(snapshot.profiles.is_empty());
        assert_eq!(snapshot.catalog.tables.len(), 1);
    }

    #[test]
    fn profiling_scan_runs_when_with_profile_is_true() {
        let counter = Arc::new(AtomicUsize::new(0));
        let driver = RecordingDriver {
            profile_calls: Arc::clone(&counter),
        };
        let snapshot = run_scan(&driver, true).unwrap();
        assert_eq!(counter.load(Ordering::Relaxed), 1);
        assert_eq!(snapshot.profiles.len(), 1);
    }

    #[test]
    fn connection_catalog_lists_enabled_and_pending_drivers() {
        let catalog = connection_catalog();
        let sqlite = catalog.iter().find(|item| item.key == "sqlite").unwrap();
        assert_eq!(sqlite.enabled, cfg!(feature = "sqlite"));
        let mysql = catalog.iter().find(|item| item.key == "mysql").unwrap();
        assert_eq!(mysql.enabled, cfg!(feature = "mysql"));
        assert_eq!(mysql.default_port, Some(3306));
        let postgres = catalog.iter().find(|item| item.key == "postgres").unwrap();
        assert_eq!(postgres.enabled, cfg!(feature = "postgres"));
        assert_eq!(postgres.default_port, Some(5432));
        let doris = catalog.iter().find(|item| item.key == "doris").unwrap();
        assert_eq!(doris.default_port, Some(9030));
        assert!(doris
            .fields
            .iter()
            .any(|field| field.key == "password" && field.secret));
    }

    #[test]
    fn with_profile_defaults_to_false_on_connection_input() {
        let payload =
            serde_json::json!({ "input": { "project_root": "E:/work/gov", "driver": "sqlite" } });
        let input = connection_input(&payload);
        assert!(!input.with_profile);
        assert_eq!(input.connection_id, None);
    }

    #[test]
    fn sqlite_target_uses_only_the_local_path() {
        let target = target_from(&input()).unwrap();
        assert_eq!(
            target.config.database.as_deref(),
            Some("fixtures/messy-demo/messy.db")
        );
        assert_eq!(target.config.host, None);
        assert_eq!(target.config.username, None);
    }

    #[test]
    fn doris_target_rejects_missing_fields() {
        let mut value = input();
        value.driver = "doris".to_string();
        value.database = Some("sales".to_string());
        value.host = Some("fe.internal".to_string());
        value.port = Some(9030);
        value.username = None;
        assert!(target_from(&value).is_err());
    }

    #[test]
    fn sql_documents_are_read_from_the_source_directory() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../");
        let documents = read_sql_documents(&input(), &root).unwrap();
        let names: Vec<&str> = documents
            .iter()
            .map(|item| item.source_name.as_str())
            .collect();
        assert_eq!(names, vec!["monthly_report", "refund_report"]);
        assert!(documents
            .iter()
            .all(|item| item.source_kind == SourceKind::SqlFile));
    }

    #[test]
    fn missing_sql_directory_produces_no_documents() {
        let mut value = input();
        value.sql_directory = Some("no/such/path".to_string());
        let documents = read_sql_documents(&value, Path::new("workspace")).unwrap();
        assert!(documents.is_empty());
    }

    #[test]
    fn registered_factories_follow_enabled_features() {
        let kinds: Vec<DriverKind> = registered_driver_factories()
            .iter()
            .map(|factory| factory.kind())
            .collect();
        let expected: Vec<DriverKind> = vec![
            #[cfg(feature = "sqlite")]
            DriverKind::Sqlite,
            #[cfg(feature = "mysql")]
            DriverKind::Mysql,
            #[cfg(feature = "postgres")]
            DriverKind::Postgres,
            #[cfg(feature = "doris")]
            DriverKind::Doris,
            #[cfg(feature = "clickhouse")]
            DriverKind::ClickHouse,
        ];
        assert_eq!(kinds, expected);
        assert_eq!(kinds, dbcanon_drivers::available_kinds());
    }

    #[test]
    fn mysql_and_postgres_targets_preserve_host_port_database_and_username() {
        for (driver, port) in [("mysql", 3306), ("postgres", 5432)] {
            let mut value = input();
            value.driver = driver.to_string();
            value.sqlite_path = None;
            value.database = Some("app".to_string());
            value.host = Some("db.internal".to_string());
            value.port = Some(port);
            value.username = Some("reader".to_string());
            let target = target_from(&value).unwrap();
            assert_eq!(target.config.db_type.as_str(), driver);
            assert_eq!(target.config.port, Some(port));
            assert_eq!(target.config.database.as_deref(), Some("app"));
        }
    }

    #[test]
    fn doris_target_keeps_explicit_port_3306() {
        let mut value = input();
        value.driver = "doris".to_string();
        value.sqlite_path = None;
        value.database = Some("sales".to_string());
        value.host = Some("fe.internal".to_string());
        value.port = Some(3306);
        value.username = Some("reader".to_string());
        let target = target_from(&value).unwrap();
        assert_eq!(target.config.db_type, DriverKind::Doris);
        assert_eq!(target.config.port, Some(3306));
    }

    #[test]
    fn block_on_runs_async_core_calls() {
        let status = tauri::async_runtime::block_on(async {
            Ok::<ConnectionStatus, DbCanonError>(ConnectionStatus {
                ok: true,
                message: "ok".to_string(),
            })
        })
        .unwrap();
        assert!(status.ok);
    }

    fn argument(payload: &serde_json::Value, key: &str) -> Result<serde_json::Value, String> {
        payload
            .get(key)
            .cloned()
            .ok_or_else(|| format!("command missing required key {key}"))
    }

    fn sqlite_payload() -> serde_json::Value {
        serde_json::json!({
            "input": {
                "project_root": "E:/work/gov",
                "driver": "sqlite",
                "sqlite_path": "fixtures/messy-demo/messy.db",
                "host": null,
                "port": null,
                "database": null,
                "username": null,
                "sql_directory": "fixtures/messy-demo/queries",
                "with_profile": true
            }
        })
    }

    fn doris_payload() -> serde_json::Value {
        serde_json::json!({
            "input": {
                "project_root": "E:/work/gov",
                "driver": "doris",
                "name": "desktop-doris",
                "sqlite_path": null,
                "host": "fe.internal",
                "port": 9030,
                "database": "sales",
                "username": "reader",
                "sql_directory": null,
                "with_profile": false
            }
        })
    }

    fn connection_input(payload: &serde_json::Value) -> ConnectionInput {
        serde_json::from_value(argument(payload, "input").unwrap()).unwrap()
    }

    #[test]
    fn scan_reads_the_sqlite_request_from_the_input_envelope() {
        let input = connection_input(&sqlite_payload());
        assert_eq!(input.project_root, "E:/work/gov");
        assert_eq!(input.driver, "sqlite");
        assert_eq!(
            input.sqlite_path.as_deref(),
            Some("fixtures/messy-demo/messy.db")
        );
        assert_eq!(
            input.sql_directory.as_deref(),
            Some("fixtures/messy-demo/queries")
        );
        assert!(input.with_profile);
        assert_eq!(input.host, None);
        assert_eq!(input.port, None);
        assert_eq!(input.database, None);
        assert_eq!(input.username, None);
    }

    #[test]
    fn sqlite_request_reaches_the_driver_target() {
        let target = target_from(&connection_input(&sqlite_payload())).unwrap();
        assert_eq!(target.config.db_type, DriverKind::Sqlite);
        assert_eq!(
            target.config.database.as_deref(),
            Some("fixtures/messy-demo/messy.db")
        );
        assert_eq!(target.config.host, None);
        assert_eq!(target.config.username, None);
        assert_eq!(target.config.name, "desktop-scan");
    }

    #[test]
    fn scan_rejects_a_flat_payload() {
        let payload = serde_json::json!({
            "project_root": "E:/work/gov",
            "driver": "sqlite",
            "sqlite_path": "fixtures/messy-demo/messy.db",
            "host": null,
            "port": null,
            "database": null,
            "username": null,
            "sql_directory": null,
            "with_profile": false
        });
        assert_eq!(
            argument(&payload, "input").unwrap_err(),
            "command missing required key input"
        );
    }

    #[test]
    fn connection_input_requires_driver() {
        let payload = serde_json::json!({ "project_root": "E:/work/gov" });
        let error = serde_json::from_value::<ConnectionInput>(payload)
            .unwrap_err()
            .to_string();
        assert!(error.contains("missing field `driver`"), "{error}");
    }

    #[test]
    fn optional_connection_fields_may_be_omitted() {
        let payload = serde_json::json!({
            "input": {
                "project_root": "E:/work/gov",
                "driver": "sqlite"
            }
        });
        let input = connection_input(&payload);
        assert_eq!(input.sqlite_path, None);
        assert_eq!(input.name, None);
        assert_eq!(input.port, None);
        assert_eq!(input.sql_directory, None);
        assert!(!input.with_profile);
    }

    #[test]
    fn doris_request_carries_the_connection_fields() {
        let input = connection_input(&doris_payload());
        assert_eq!(input.driver, "doris");
        assert_eq!(input.host.as_deref(), Some("fe.internal"));
        assert_eq!(input.port, Some(9030));
        assert_eq!(input.database.as_deref(), Some("sales"));
        assert_eq!(input.username.as_deref(), Some("reader"));
        assert_eq!(input.sqlite_path, None);
        assert!(!input.with_profile);
    }

    #[test]
    fn doris_target_uses_the_requested_fe_connection() {
        let target = target_from(&connection_input(&doris_payload())).unwrap();
        assert_eq!(target.config.db_type, DriverKind::Doris);
        assert_eq!(target.config.name, "desktop-doris");
        assert_eq!(target.config.host.as_deref(), Some("fe.internal"));
        assert_eq!(target.config.port, Some(9030));
        assert_eq!(target.config.database.as_deref(), Some("sales"));
        assert_eq!(target.config.username.as_deref(), Some("reader"));
    }

    #[test]
    fn doris_request_requires_host_database_and_username() {
        for key in ["host", "database", "username"] {
            let mut payload = doris_payload();
            payload["input"][key] = serde_json::json!(null);
            let error = target_from(&connection_input(&payload))
                .unwrap_err()
                .to_string();
            assert!(error.contains(key), "{error}");
        }
        let mut payload = doris_payload();
        payload["input"]["port"] = serde_json::json!(null);
        let target = target_from(&connection_input(&payload)).unwrap();
        assert_eq!(target.config.port, None);
    }

    #[test]
    fn doris_port_outside_the_u16_range_fails_deserialization() {
        let mut payload = doris_payload();
        payload["input"]["port"] = serde_json::json!(70000);
        let error = serde_json::from_value::<ConnectionInput>(argument(&payload, "input").unwrap())
            .unwrap_err()
            .to_string();
        assert!(error.contains("invalid value"));
    }

    #[cfg(feature = "sqlite")]
    #[test]
    fn password_keys_are_ignored() {
        let mut payload = sqlite_payload();
        payload["input"]["password"] = serde_json::json!("secret");
        let with_password = target_from(&connection_input(&payload)).unwrap();
        let without_password = target_from(&connection_input(&sqlite_payload())).unwrap();
        assert_eq!(with_password, without_password);
        assert_eq!(with_password.config.username, None);
    }

    #[test]
    fn confirm_concept_reads_the_field_confirmation_envelope() {
        let payload = serde_json::json!({
            "input": {
                "project_root": "E:/work/gov",
                "table": "orders",
                "column": "amount",
                "concept_id": "concept_amount",
                "note": "工作台人工确认"
            }
        });
        let input: ConfirmConceptInput =
            serde_json::from_value(argument(&payload, "input").unwrap()).unwrap();
        assert_eq!(input.project_root, "E:/work/gov");
        assert_eq!(input.table, "orders");
        assert_eq!(input.column, "amount");
        assert_eq!(input.concept_id, "concept_amount");
        assert_eq!(input.note.as_deref(), Some("工作台人工确认"));
    }

    #[test]
    fn confirm_concept_note_is_optional() {
        let payload = serde_json::json!({
            "input": {
                "project_root": "E:/work/gov",
                "table": "orders",
                "column": "amount",
                "concept_id": "concept_amount"
            }
        });
        let input: ConfirmConceptInput =
            serde_json::from_value(argument(&payload, "input").unwrap()).unwrap();
        assert_eq!(input.note, None);
    }

    #[test]
    fn confirm_concept_requires_the_field_and_the_concept() {
        let payload = serde_json::json!({
            "input": {
                "project_root": "E:/work/gov",
                "table": "orders"
            }
        });
        let error =
            serde_json::from_value::<ConfirmConceptInput>(argument(&payload, "input").unwrap())
                .unwrap_err()
                .to_string();
        assert!(error.contains("missing field"));
    }

    #[test]
    fn blank_confirmation_values_are_rejected() {
        assert!(require_text(Some("  "), "table")
            .unwrap_err()
            .to_string()
            .contains("table is required"));
        assert!(require_text(Some(""), "concept id")
            .unwrap_err()
            .to_string()
            .contains("concept id is required"));
        assert_eq!(require_text(Some(" amount "), "column").unwrap(), "amount");
    }

    #[test]
    fn load_and_export_share_the_project_root_envelope() {
        let load = serde_json::json!({ "input": { "project_root": "E:/work/gov" } });
        let report = serde_json::json!({ "input": { "project_root": "E:/work/gov" } });
        let load_input: LoadRegistryInput =
            serde_json::from_value(argument(&load, "input").unwrap()).unwrap();
        let report_input: ExportReportInput =
            serde_json::from_value(argument(&report, "input").unwrap()).unwrap();
        assert_eq!(load_input.project_root, "E:/work/gov");
        assert_eq!(report_input.project_root, "E:/work/gov");
        assert_eq!(
            PathBuf::from(&load_input.project_root),
            PathBuf::from(&report_input.project_root)
        );
    }

    #[test]
    fn project_root_is_required_and_trimmed() {
        let empty = serde_json::json!({ "input": { "project_root": "   " } });
        let input: LoadRegistryInput =
            serde_json::from_value(argument(&empty, "input").unwrap()).unwrap();
        assert!(require_text(Some(&input.project_root), "project root")
            .unwrap_err()
            .to_string()
            .contains("project root is required"));
        let padded = serde_json::json!({ "input": { "project_root": " E:/work/gov/ " } });
        let input: ExportReportInput =
            serde_json::from_value(argument(&padded, "input").unwrap()).unwrap();
        let trimmed = require_text(Some(&input.project_root), "project root").unwrap();
        assert_eq!(trimmed, "E:/work/gov/");
        assert_eq!(PathBuf::from(&trimmed), PathBuf::from("E:/work/gov"));
    }

    fn assets_payload(snapshot: &str, out: &str) -> serde_json::Value {
        serde_json::json!({
            "input": {
                "snapshot_path": snapshot,
                "out_dir": out
            }
        })
    }

    #[test]
    fn assets_generate_reads_the_input_envelope() {
        let payload = assets_payload("snapshot.json", "out");
        let input: AssetsGenerateInput =
            serde_json::from_value(argument(&payload, "input").unwrap()).unwrap();
        assert_eq!(input.snapshot_path.as_deref(), Some("snapshot.json"));
        assert_eq!(input.out_dir, "out");
        assert_eq!(input.driver, None);
        assert!(!input.with_profile);
    }

    fn sample_snapshot() -> dbcanon_types::ScanSnapshot {
        dbcanon_types::ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                foreign_keys: Default::default(),
                tables: vec![dbcanon_types::TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: Some("订单".to_string()),
                    columns: vec![dbcanon_types::ColumnMeta {
                        name: "amount".to_string(),
                        data_type: "DECIMAL".to_string(),
                        nullable: true,
                        comment: Some("金额".to_string()),
                        primary_key: false,
                        unique: false,
                        comment_source: None,
                    }],
                }],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        }
    }

    fn sample_assets_input(root: &Path, snapshot_path: &Path, out: &Path) -> AssetsGenerateInput {
        let _ = root;
        AssetsGenerateInput {
            snapshot_path: Some(snapshot_path.to_string_lossy().into_owned()),
            out_dir: out.to_string_lossy().into_owned(),
            driver: None,
            sqlite_path: None,
            host: None,
            port: None,
            database: None,
            username: None,
            name: None,
            sql_directory: None,
            connection_id: None,
            with_profile: false,
            include_temporary: false,
            lang: None,
            targets: Vec::new(),
        }
    }

    #[test]
    fn assets_generate_writes_a_package_from_a_snapshot_file() {
        let root = temp_dir("assets");
        let snapshot_path = root.join("snapshot.json");
        fs::write(
            &snapshot_path,
            serde_json::to_string(&sample_snapshot()).unwrap(),
        )
        .unwrap();
        let out = root.join("assets");
        let result = assets_generate(sample_assets_input(&root, &snapshot_path, &out)).unwrap();
        assert_eq!(result.manifest.counts.tables, 1);
        assert_eq!(result.manifest.counts.fields, 1);
        assert_eq!(result.manifest.counts.missing_field_comments, 0);
        assert!(out.join("manifest.json").is_file());
        assert!(out
            .join("knowledge")
            .join("tables")
            .join("orders.md")
            .is_file());
        assert!(result
            .files
            .iter()
            .any(|path| path.ends_with("registry.yaml")));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn assets_manifest_marks_metadata_only_by_default() {
        let root = temp_dir("assetsnote");
        let snapshot_path = root.join("snapshot.json");
        fs::write(
            &snapshot_path,
            serde_json::to_string(&sample_snapshot()).unwrap(),
        )
        .unwrap();
        let out = root.join("assets");
        let result = assets_generate(sample_assets_input(&root, &snapshot_path, &out)).unwrap();
        assert!(
            result
                .manifest
                .notes
                .iter()
                .any(|note| note.contains("metadata_only")),
            "{:?}",
            result.manifest.notes
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn assets_generate_rejects_a_missing_snapshot_file() {
        let root = temp_dir("assetsmissing");
        let input = sample_assets_input(
            &root,
            &root.join("no/such/snapshot.json"),
            &root.join("out"),
        );
        let error = assets_generate(input).unwrap_err();
        assert!(error.contains("scan snapshot not found"), "{error}");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn assets_import_kb_reads_the_input_envelope() {
        let payload = serde_json::json!({
            "input": {
                "kb_dir": "first/knowledge",
                "out_dir": "second"
            }
        });
        let input: AssetsImportInput =
            serde_json::from_value(argument(&payload, "input").unwrap()).unwrap();
        assert_eq!(input.kb_dir, "first/knowledge");
        assert_eq!(input.out_dir, "second");
    }

    #[test]
    fn assets_import_kb_writes_a_package_from_a_knowledge_directory() {
        let root = temp_dir("import");
        let snapshot_path = root.join("snapshot.json");
        fs::write(
            &snapshot_path,
            serde_json::to_string(&sample_snapshot()).unwrap(),
        )
        .unwrap();
        let first = root.join("first");
        let generated =
            assets_generate(sample_assets_input(&root, &snapshot_path, &first)).unwrap();
        let kb = first.join("knowledge");
        let second = root.join("second");
        let imported = assets_import_kb(AssetsImportInput {
            kb_dir: kb.to_string_lossy().into_owned(),
            out_dir: second.to_string_lossy().into_owned(),
        })
        .unwrap();
        assert_eq!(
            imported.manifest.counts.tables,
            generated.manifest.counts.tables
        );
        assert_eq!(
            imported.manifest.counts.fields,
            generated.manifest.counts.fields
        );
        assert!(second.join("manifest.json").is_file());
        assert!(second
            .join("knowledge")
            .join("tables")
            .join("orders.md")
            .is_file());
        fs::remove_dir_all(&root).unwrap();
    }

    fn save_input(
        dir: &Path,
        driver: &str,
        sqlite_path: Option<String>,
        password: Option<String>,
    ) -> ConnectionSaveInput {
        ConnectionSaveInput {
            id: None,
            name: "local".to_string(),
            driver: driver.to_string(),
            project_root: dir.to_string_lossy().into_owned(),
            host: None,
            port: None,
            database: None,
            username: None,
            sqlite_path,
            sql_directory: None,
            password,
        }
    }

    #[test]
    fn connection_save_list_delete_round_trip_without_password() {
        let _guard = DATA_ENV_LOCK.lock().unwrap();
        let dir = temp_dir("ipcsave");
        std::env::set_var("DBCANON_DATA_DIR", &dir);
        let saved =
            connection_save(save_input(&dir, "sqlite", Some("a.db".to_string()), None)).unwrap();
        assert!(!saved.connection.has_password);
        assert_eq!(connection_list().unwrap().len(), 1);
        connection_delete(ConnectionIdInput {
            connection_id: saved.connection.id.clone(),
        })
        .unwrap();
        assert_eq!(connection_list().unwrap().len(), 0);
        std::env::remove_var("DBCANON_DATA_DIR");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn connection_test_reports_missing_connection() {
        let _guard = DATA_ENV_LOCK.lock().unwrap();
        let dir = temp_dir("ipcmissing");
        std::env::set_var("DBCANON_DATA_DIR", &dir);
        let error = connection_test(ConnectionIdInput {
            connection_id: "nope".to_string(),
        })
        .unwrap_err();
        assert!(error.contains("连接不存在"), "{error}");
        std::env::remove_var("DBCANON_DATA_DIR");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(feature = "sqlite")]
    #[test]
    fn connection_test_succeeds_for_saved_sqlite_connection() {
        let _guard = DATA_ENV_LOCK.lock().unwrap();
        let dir = temp_dir("ipctest");
        std::env::set_var("DBCANON_DATA_DIR", &dir);
        let db_path = dir.join("demo.db");
        fs::File::create(&db_path).unwrap();
        let saved = connection_save(save_input(
            &dir,
            "sqlite",
            Some(db_path.to_string_lossy().into_owned()),
            None,
        ))
        .unwrap();
        let result = connection_test(ConnectionIdInput {
            connection_id: saved.connection.id.clone(),
        })
        .unwrap();
        assert!(result.ok, "{}", result.message);
        std::env::remove_var("DBCANON_DATA_DIR");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn confirm_contract_and_sql_draft_round_trip() {
        let root = temp_dir("confirmflow");
        let snapshot_path = root.join("snapshot.json");
        fs::write(
            &snapshot_path,
            serde_json::to_string(&sample_snapshot()).unwrap(),
        )
        .unwrap();
        let out = root.join("assets");
        assets_generate(sample_assets_input(&root, &snapshot_path, &out)).unwrap();

        let rows = vec![dbcanon_export::confirmed::ConfirmedFieldRow {
            field: "orders.amount".to_string(),
            meaning: "订单金额".to_string(),
            definition: "含税口径".to_string(),
            source: dbcanon_export::confirmed::SOURCE_HUMAN.to_string(),
            confirmed_at: String::new(),
        }];
        let contract = dbcanon_export::confirmed::render_confirmed_contract(
            &rows,
            dbcanon_types::ExportLang::Zh,
        );
        let contract_path = out.join(dbcanon_core::reports::confirmed_contract_path());
        fs::create_dir_all(contract_path.parent().unwrap()).unwrap();
        fs::write(&contract_path, contract).unwrap();

        let result = confirm_contract(ExportReportInput {
            project_root: out.to_string_lossy().into_owned(),
        })
        .unwrap();
        assert!(result.confirmed >= 1, "{result:?}");

        let registry = load_registry_from_dir(&out).expect("registry after confirm");
        let mapping = registry
            .field_mappings
            .iter()
            .find(|item| item.field.table == "orders" && item.field.column == "amount")
            .expect("orders.amount mapping");
        assert_eq!(mapping.status, dbcanon_types::AssetStatus::Confirmed);
        let concept_id = mapping.concept_id.clone().unwrap();
        let concept = registry
            .concepts
            .iter()
            .find(|item| item.id == concept_id)
            .expect("confirmed concept");
        assert_eq!(concept.name, "订单金额");

        let draft = sql_draft(SqlDraftInput {
            project_root: out.to_string_lossy().into_owned(),
            out_dir: None,
            dialect: Some("mysql".to_string()),
        })
        .unwrap();
        assert!(std::path::Path::new(&draft.draft_path).is_file());
        assert!(std::path::Path::new(&draft.prompt_path).is_file());
        assert!(draft.fields >= 1, "{draft:?}");

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn compare_changes_writes_report_from_previous_snapshot() {
        let root = temp_dir("compareflow");
        let earlier = sample_snapshot();
        let mut later = sample_snapshot();
        later.catalog.tables[0].columns[0].comment = Some("含税金额".to_string());
        fs::write(
            root.join("snapshot.json"),
            serde_json::to_string(&later).unwrap(),
        )
        .unwrap();
        fs::write(
            root.join("snapshot.previous.json"),
            serde_json::to_string(&earlier).unwrap(),
        )
        .unwrap();
        let result = compare_changes(ExportReportInput {
            project_root: root.to_string_lossy().into_owned(),
        })
        .unwrap();
        assert!(result.has_previous);
        let path = result.report_path.expect("changeset report path");
        assert!(std::path::Path::new(&path).is_file());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn regenerate_into_non_empty_dir_preserves_confirmed_fields() {
        let root = temp_dir("regen");
        let snapshot_path = root.join("snapshot.json");
        fs::write(
            &snapshot_path,
            serde_json::to_string(&sample_snapshot()).unwrap(),
        )
        .unwrap();
        let out = root.join("assets");
        assets_generate(sample_assets_input(&root, &snapshot_path, &out)).unwrap();

        let rows = vec![dbcanon_export::confirmed::ConfirmedFieldRow {
            field: "orders.amount".to_string(),
            meaning: "订单金额".to_string(),
            definition: "含税口径".to_string(),
            source: dbcanon_export::confirmed::SOURCE_HUMAN.to_string(),
            confirmed_at: String::new(),
        }];
        let contract = dbcanon_export::confirmed::render_confirmed_contract(
            &rows,
            dbcanon_types::ExportLang::Zh,
        );
        let contract_path = out.join(dbcanon_core::reports::confirmed_contract_path());
        fs::create_dir_all(contract_path.parent().unwrap()).unwrap();
        fs::write(&contract_path, contract).unwrap();
        let confirmed = confirm_contract(ExportReportInput {
            project_root: out.to_string_lossy().into_owned(),
        })
        .unwrap();
        assert!(confirmed.confirmed >= 1, "{confirmed:?}");

        let file_count = fs::read_dir(&out).unwrap().count();
        assert!(file_count > 0, "target dir should be non-empty");

        assets_generate(sample_assets_input(&root, &snapshot_path, &out))
            .expect("regeneration into a non-empty dir must not fail");

        let registry = load_registry_from_dir(&out).expect("registry after regen");
        let mapping = registry
            .field_mappings
            .iter()
            .find(|item| item.field.table == "orders" && item.field.column == "amount")
            .expect("orders.amount mapping after regen");
        assert_eq!(mapping.status, dbcanon_types::AssetStatus::Confirmed);
        let concept_id = mapping.concept_id.clone().unwrap();
        let concept = registry
            .concepts
            .iter()
            .find(|item| item.id == concept_id)
            .expect("confirmed concept after regen");
        assert_eq!(concept.name, "订单金额");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn semantic_scope_rejects_a_snapshot_from_another_connection() {
        let dir = temp_dir("semantic-scope");
        fs::create_dir_all(&dir).unwrap();
        let paths = ProjectPaths::new(&dir);
        fs::write(
            paths.meta_path(),
            r#"{"db_type":"sqlite","connection_id":"conn-a"}"#,
        )
        .unwrap();
        assert!(ensure_snapshot_belongs_to_connection(&dir, Some("conn-b")).is_err());
        assert!(ensure_snapshot_belongs_to_connection(&dir, Some("conn-a")).is_ok());
        assert!(ensure_snapshot_belongs_to_connection(&dir, None).is_ok());
        fs::remove_dir_all(&dir).unwrap();
    }
}
