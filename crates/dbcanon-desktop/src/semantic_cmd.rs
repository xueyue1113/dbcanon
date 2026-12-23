use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use dbcanon_core::project::ProjectPaths;
use dbcanon_types::DbCanonError;
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::connections;
use crate::system_cmd::{append_run_log, command_result, log_text, require_text};
use crate::types_cmd::ConnectionInput;
use crate::workspace_cmd::{resolve_password, target_from};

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
pub(crate) fn semantic_audit_progress(
    runtime: State<'_, SemanticRuntime>,
) -> Option<SemanticProgress> {
    let active = runtime.active.lock().ok()?;
    let control = active.as_ref()?;
    let progress = control.progress.lock().ok()?;
    progress.clone()
}

#[tauri::command]
pub(crate) fn semantic_audit_cancel(runtime: State<'_, SemanticRuntime>) -> bool {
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

pub(crate) fn ensure_snapshot_belongs_to_connection(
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
pub(crate) async fn semantic_audit(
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
pub(crate) fn semantic_fields(
    input: SemanticFieldsInput,
) -> Result<Vec<dbcanon_core::semantic_check::SemanticFieldPreview>, String> {
    command_result(|| {
        let root = PathBuf::from(require_text(Some(&input.project_root), "project root")?);
        ensure_snapshot_belongs_to_connection(&root, input.connection_id.as_deref())?;
        dbcanon_core::semantic_check::list_semantic_fields(&root, None)
    })
}
#[tauri::command]
pub(crate) async fn semantic_sample_fields(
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
pub(crate) fn semantic_report(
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
pub(crate) fn semantic_checklist_text(
    input: SemanticReportInput,
) -> Result<SemanticChecklistText, String> {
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
pub(crate) fn semantic_resolve(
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
pub(crate) fn semantic_reopen(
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
pub(crate) fn semantic_resolve_batch(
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
pub(crate) fn semantic_reopen_batch(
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
