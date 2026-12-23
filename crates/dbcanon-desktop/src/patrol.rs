use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use dbcanon_core::project::ProjectPaths;
use dbcanon_export::registry::RegistryDocument;
use dbcanon_patrol::{
    commit_archive, entry_id, new_issue_count, ArchiveEntry, ArchiveStore, CommitContext,
    GitCommitOptions, GitOutcome, RecordRequest, DEFAULT_ARCHIVE_DIR, DEFAULT_RETAIN,
};
use dbcanon_types::{DbCanonError, ExportLang};
use serde::{Deserialize, Serialize};

use crate::command_result;
use crate::notify::{build_config as build_notify_config, language, read_stored as read_notify};

pub const PATROL_FILE: &str = "patrol.json";
pub const DEFAULT_INTERVAL_HOURS: u32 = 24;
pub const SCHEDULE_WINDOWS: &str = "dbcanon-patrol.ps1";
pub const SCHEDULE_MACOS: &str = "com.dbcanon.patrol.plist";
pub const SCHEDULE_LINUX: &str = "dbcanon-patrol.service";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredPatrol {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_interval")]
    pub interval_hours: u32,
    #[serde(default = "default_retain")]
    pub retain: usize,
    #[serde(default)]
    pub archive_dir: Option<String>,
    #[serde(default)]
    pub git_commit: bool,
    #[serde(default)]
    pub git_template: Option<String>,
    #[serde(default)]
    pub policy: dbcanon_notify::TriggerPolicy,
}

fn default_interval() -> u32 {
    DEFAULT_INTERVAL_HOURS
}

fn default_retain() -> usize {
    DEFAULT_RETAIN
}

impl Default for StoredPatrol {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_hours: DEFAULT_INTERVAL_HOURS,
            retain: DEFAULT_RETAIN,
            archive_dir: None,
            git_commit: false,
            git_template: None,
            policy: dbcanon_notify::TriggerPolicy::default(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct PatrolRootInput {
    pub project_root: String,
    #[serde(default)]
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PatrolSaveInput {
    pub project_root: String,
    pub enabled: bool,
    #[serde(default)]
    pub interval_hours: Option<u32>,
    #[serde(default)]
    pub retain: Option<usize>,
    #[serde(default)]
    pub archive_dir: Option<String>,
    #[serde(default)]
    pub git_commit: bool,
    #[serde(default)]
    pub git_template: Option<String>,
    #[serde(default)]
    pub policy: Option<dbcanon_notify::TriggerPolicy>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PatrolEntryInput {
    pub project_root: String,
    pub id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PatrolDiffInput {
    pub project_root: String,
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PatrolPinInput {
    pub project_root: String,
    pub id: String,
    pub pinned: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PatrolScriptInput {
    pub project_root: String,
    #[serde(default)]
    pub os: Option<String>,
    #[serde(default)]
    pub cli_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PatrolView {
    pub enabled: bool,
    pub interval_hours: u32,
    pub retain: usize,
    pub archive_dir: String,
    pub git_commit: bool,
    pub git_template: String,
    pub policy: dbcanon_notify::TriggerPolicy,
    pub entries: usize,
    pub latest_at: Option<String>,
    pub next_run_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PatrolRunResult {
    pub entry: ArchiveEntry,
    pub new_issues: usize,
    pub structural_changes: usize,
    pub change_total: usize,
    pub pruned: Vec<String>,
    pub git: String,
    pub git_committed: bool,
    pub notify_decision: String,
    pub notify_channels: Vec<String>,
    pub first_run: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PatrolHistory {
    pub archive_dir: String,
    pub entries: Vec<ArchiveEntry>,
    pub latest_at: Option<String>,
    pub next_run_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PatrolDetail {
    pub entry: ArchiveEntry,
    pub issues_markdown: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PatrolDiff {
    pub from: String,
    pub to: String,
    pub markdown: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PatrolScript {
    pub file_name: String,
    pub content: String,
    pub written_path: String,
}

fn config_path(root: &Path) -> PathBuf {
    root.join(PATROL_FILE)
}

pub fn read_stored(root: &Path) -> StoredPatrol {
    std::fs::read_to_string(config_path(root))
        .ok()
        .and_then(|text| serde_json::from_str::<StoredPatrol>(&text).ok())
        .unwrap_or_default()
}

fn write_stored(root: &Path, stored: &StoredPatrol) -> Result<(), DbCanonError> {
    let text = serde_json::to_string_pretty(stored)
        .map_err(|error| DbCanonError::Parse(format!("patrol config serialize failed: {error}")))?;
    std::fs::write(config_path(root), text).map_err(|error| DbCanonError::Io(error.to_string()))
}

fn require_root(input: &str) -> Result<PathBuf, DbCanonError> {
    let text = input.trim();
    if text.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "project root is required".to_string(),
        ));
    }
    Ok(PathBuf::from(text))
}

fn archive_root(root: &Path, stored: &StoredPatrol) -> PathBuf {
    match stored.archive_dir.as_deref().map(str::trim) {
        Some(value) if !value.is_empty() => {
            let path = PathBuf::from(value);
            if path.is_absolute() {
                path
            } else {
                root.join(path)
            }
        }
        _ => root.join(DEFAULT_ARCHIVE_DIR),
    }
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let shifted = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * shifted + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn iso_epoch(text: &str) -> Option<u64> {
    if text.len() < 19 {
        return None;
    }
    let year: i64 = text.get(0..4)?.parse().ok()?;
    let month: i64 = text.get(5..7)?.parse().ok()?;
    let day: i64 = text.get(8..10)?.parse().ok()?;
    let hour: u64 = text.get(11..13)?.parse().ok()?;
    let minute: u64 = text.get(14..16)?.parse().ok()?;
    let second: u64 = text.get(17..19)?.parse().ok()?;
    let days = days_from_civil(year, month, day);
    if days < 0 {
        return None;
    }
    Some(days as u64 * 86_400 + hour * 3_600 + minute * 60 + second)
}

fn hours_since(created_at: &str, interval_hours: u32, _now: SystemTime) -> Option<String> {
    let epoch = iso_epoch(created_at)?;
    let due = epoch + u64::from(interval_hours) * 3_600;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let next = if now >= due { now } else { due };
    Some(dbcanon_types::time::iso8601_utc(
        UNIX_EPOCH + Duration::from_secs(next),
    ))
}

pub(crate) fn view_of(root: &Path, stored: &StoredPatrol) -> PatrolView {
    let archive = archive_root(root, stored);
    let store = ArchiveStore::open(&archive).ok();
    let entries = store.as_ref().map(|item| item.entries().len()).unwrap_or(0);
    let latest_at = store
        .as_ref()
        .and_then(|item| item.latest().map(|entry| entry.created_at.clone()));
    let next_run_at = latest_at
        .as_deref()
        .and_then(|value| hours_since(value, stored.interval_hours.max(1), SystemTime::now()));
    PatrolView {
        enabled: stored.enabled,
        interval_hours: stored.interval_hours.max(1),
        retain: stored.retain.max(1),
        archive_dir: archive.to_string_lossy().into_owned(),
        git_commit: stored.git_commit,
        git_template: stored
            .git_template
            .clone()
            .unwrap_or_else(|| dbcanon_patrol::DEFAULT_COMMIT_TEMPLATE.to_string()),
        policy: stored.policy,
        entries,
        latest_at,
        next_run_at,
    }
}

#[tauri::command]
pub fn patrol_config_get(input: PatrolRootInput) -> Result<PatrolView, String> {
    command_result(|| {
        let root = require_root(&input.project_root)?;
        Ok(view_of(&root, &read_stored(&root)))
    })
}

#[tauri::command]
pub fn patrol_config_save(input: PatrolSaveInput) -> Result<PatrolView, String> {
    command_result(|| {
        let root = require_root(&input.project_root)?;
        let mut stored = read_stored(&root);
        stored.enabled = input.enabled;
        if let Some(hours) = input.interval_hours {
            stored.interval_hours = hours.clamp(1, 24 * 30);
        }
        if let Some(retain) = input.retain {
            stored.retain = retain.clamp(1, 365);
        }
        stored.archive_dir = input
            .archive_dir
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        stored.git_commit = input.git_commit;
        stored.git_template = input
            .git_template
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        if let Some(policy) = input.policy {
            stored.policy = policy;
        }
        write_stored(&root, &stored)?;
        Ok(view_of(&root, &stored))
    })
}

fn load_inputs(
    root: &Path,
) -> Result<(dbcanon_types::ScanSnapshot, RegistryDocument), DbCanonError> {
    let paths = ProjectPaths::new(root);
    if !paths.has_snapshot() {
        return Err(DbCanonError::Io(
            "no scan snapshot in project; run a scan first".to_string(),
        ));
    }
    let snapshot = paths.load_snapshot()?;
    let registry = paths
        .load_registry()
        .unwrap_or_else(|_| RegistryDocument::new());
    Ok((snapshot, registry))
}

fn dispatch_notification(
    root: &Path,
    digest: dbcanon_notify::NotificationDigest,
    details: &[String],
    downstream_impact: &[dbcanon_patrol::DownstreamImpact],
    lang: ExportLang,
) -> (String, Vec<String>) {
    let stored = read_notify();
    if stored.smtp.is_none() && stored.webhooks.is_empty() {
        return ("未配置通知通道，已跳过推送".to_string(), Vec::new());
    }
    let decision = stored.policy.decide(&digest, lang);
    if !decision.is_send() {
        return (decision.reason().to_string(), Vec::new());
    }
    let Ok(config) = build_notify_config(&stored) else {
        return ("通知配置无法解析，已跳过推送".to_string(), Vec::new());
    };
    let project = root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string());
    let (title, text) = dbcanon_notify::render(
        &dbcanon_notify::MessageContext {
            project: &project,
            archive: &entry_id(SystemTime::now()),
            digest,
            details,
            downstream_impact,
        },
        lang,
    );
    match dbcanon_notify::Dispatcher::from_config(&config) {
        Ok(dispatcher) => {
            let report = dispatcher.send(&title, &text);
            (
                decision.reason().to_string(),
                report
                    .results
                    .iter()
                    .map(|result| result.describe())
                    .collect(),
            )
        }
        Err(error) => (format!("通知派发失败: {error}"), Vec::new()),
    }
}

#[tauri::command]
pub fn patrol_run_now(input: PatrolRootInput) -> Result<PatrolRunResult, String> {
    command_result(|| {
        let root = require_root(&input.project_root)?;
        let stored = read_stored(&root);
        let lang = language(input.lang.as_deref());
        let (snapshot, registry) = load_inputs(&root)?;
        let archive = archive_root(&root, &stored);
        let mut store = ArchiveStore::open(&archive)
            .map_err(|error| DbCanonError::Io(format!("留档目录不可用: {error}")))?;
        let previous = store
            .latest_snapshot()
            .map_err(|error| DbCanonError::Io(error.to_string()))?;
        let first_run = previous.is_none();
        let previous_entry = store.latest().cloned();
        let changes = previous.as_ref().map(|(entry, prev)| {
            dbcanon_core::changeset::review_changes(
                prev,
                &snapshot,
                &registry,
                &entry.id,
                "本次扫描",
            )
            .0
        });
        let change_total = changes
            .as_ref()
            .map(dbcanon_patrol::structural_changes)
            .unwrap_or(0);
        let new_issues = new_issue_count(previous_entry.as_ref(), &registry.issues);
        let paths = ProjectPaths::new(&root);
        let gov = paths.load_governance().ok();
        let saved_graphs = dbcanon_core::lineage::list_graphs(&root)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|entry| dbcanon_core::lineage::load_graph(&root, &entry.id).ok())
            .collect::<Vec<_>>();
        let downstream_impact = dbcanon_patrol::compute_downstream_impact(
            &snapshot,
            changes.as_ref(),
            gov.as_ref(),
            &saved_graphs,
        );
        let gate_metrics = dbcanon_core::gate::metrics_for_project(&paths).ok();
        let archive_metrics = gate_metrics.map(|metrics| dbcanon_patrol::ArchiveMetrics {
            tables: metrics.total_tables,
            views: metrics.total_views,
            columns: metrics.total_columns,
            documented_columns: metrics.documented_columns,
            comment_coverage_pct: metrics.comment_coverage_pct,
            missing_columns: metrics.missing_columns,
            missing_tables: metrics.missing_tables,
            missing_views: metrics.missing_views,
            conflicts: metrics.conflicts,
            open_issues: metrics.open_issues,
        });
        let entry = store
            .record(RecordRequest {
                snapshot: &snapshot,
                changes: changes.as_ref(),
                issues: &registry.issues,
                lang,
                now: SystemTime::now(),
                metrics: archive_metrics.as_ref(),
                downstream_impact: &downstream_impact,
            })
            .map_err(|error| DbCanonError::Io(error.to_string()))?;
        let pruned = store
            .prune(stored.retain.max(1))
            .map_err(|error| DbCanonError::Io(error.to_string()))?;
        let git_outcome = if stored.git_commit {
            commit_archive(
                &root,
                &CommitContext {
                    entry_id: entry.id.clone(),
                    created_at: entry.created_at.clone(),
                    table_count: entry.table_count,
                    column_count: entry.column_count,
                    issue_count: entry.issue_count,
                    new_issues,
                    change_total,
                },
                &GitCommitOptions::enabled(stored.git_template.clone()),
            )
        } else {
            GitOutcome::Disabled
        };
        let digest = dbcanon_notify::NotificationDigest {
            first_run,
            new_issues,
            total_issues: registry.issues.len(),
            structural_changes: change_total,
        };
        let details: Vec<String> = registry
            .issues
            .iter()
            .take(6)
            .map(|issue| {
                let fields = dbcanon_export::remediation::issue_field_refs(issue)
                    .into_iter()
                    .map(|(table, column)| format!("{table}.{column}"))
                    .take(3)
                    .collect::<Vec<_>>();
                if fields.is_empty() {
                    format!("{} · {}", issue.kind, issue.severity)
                } else {
                    format!(
                        "{} · {} · {}",
                        issue.kind,
                        issue.severity,
                        fields.join(", ")
                    )
                }
            })
            .collect();
        let (notify_decision, notify_channels) =
            dispatch_notification(&root, digest, &details, &downstream_impact, lang);
        Ok(PatrolRunResult {
            entry,
            new_issues,
            structural_changes: change_total,
            change_total,
            pruned,
            git: git_outcome.describe(),
            git_committed: git_outcome.is_committed(),
            notify_decision,
            notify_channels,
            first_run,
        })
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct LedgerPoint {
    pub id: String,
    pub created_at: String,
    pub starred: bool,
    pub change_total: usize,
    pub issue_count: usize,
    pub tables: usize,
    pub views: usize,
    pub columns: usize,
    pub documented_columns: usize,
    pub comment_coverage_pct: f64,
    pub missing_columns: usize,
    pub missing_tables: usize,
    pub missing_views: usize,
    pub conflicts: Option<usize>,
    pub open_issues: Option<usize>,
    pub estimated: bool,
}

#[tauri::command]
pub fn patrol_ledger(input: PatrolRootInput) -> Result<Vec<LedgerPoint>, String> {
    command_result(|| {
        let root = require_root(&input.project_root)?;
        let stored = read_stored(&root);
        let archive = archive_root(&root, &stored);
        let Ok(store) = ArchiveStore::open(&archive) else {
            return Ok(Vec::new());
        };
        let mut points = Vec::new();
        for entry in store.entries() {
            let (metrics, conflicts, open_issues, estimated) = match &entry.metrics {
                Some(metrics) => (
                    metrics.clone(),
                    Some(metrics.conflicts),
                    Some(metrics.open_issues),
                    false,
                ),
                None => {
                    let snapshot = store
                        .load_snapshot(&entry.id)
                        .map_err(|error| DbCanonError::Io(error.to_string()))?;
                    (
                        dbcanon_patrol::compute_metrics(&snapshot, &[]),
                        None,
                        None,
                        true,
                    )
                }
            };
            points.push(LedgerPoint {
                id: entry.id.clone(),
                created_at: entry.created_at.clone(),
                starred: entry.starred,
                change_total: entry.change_total,
                issue_count: entry.issue_count,
                tables: metrics.tables,
                views: metrics.views,
                columns: metrics.columns,
                documented_columns: metrics.documented_columns,
                comment_coverage_pct: metrics.comment_coverage_pct,
                missing_columns: metrics.missing_columns,
                missing_tables: metrics.missing_tables,
                missing_views: metrics.missing_views,
                conflicts,
                open_issues,
                estimated,
            });
        }
        points.sort_by(|left, right| left.created_at.cmp(&right.created_at));
        Ok(points)
    })
}

#[tauri::command]
pub fn patrol_history_list(input: PatrolRootInput) -> Result<PatrolHistory, String> {
    command_result(|| {
        let root = require_root(&input.project_root)?;
        let stored = read_stored(&root);
        let archive = archive_root(&root, &stored);
        let mut entries = Vec::new();
        if let Ok(store) = ArchiveStore::open(&archive) {
            entries = store.entries().to_vec();
            entries.sort_by(|left, right| right.created_at.cmp(&left.created_at));
        }
        let latest_at = entries.first().map(|entry| entry.created_at.clone());
        let next_run_at = latest_at
            .as_deref()
            .and_then(|value| hours_since(value, stored.interval_hours.max(1), SystemTime::now()));
        Ok(PatrolHistory {
            archive_dir: archive.to_string_lossy().into_owned(),
            entries,
            latest_at,
            next_run_at,
        })
    })
}

#[tauri::command]
pub fn patrol_entry_detail(input: PatrolEntryInput) -> Result<PatrolDetail, String> {
    command_result(|| {
        let root = require_root(&input.project_root)?;
        let stored = read_stored(&root);
        let archive = archive_root(&root, &stored);
        let store = ArchiveStore::open(&archive)
            .map_err(|error| DbCanonError::Io(format!("留档目录不可用: {error}")))?;
        let entry = store
            .get(input.id.trim())
            .cloned()
            .ok_or_else(|| DbCanonError::InvalidInput(format!("留档不存在: {}", input.id)))?;
        let issues_markdown = store
            .load_issues_markdown(input.id.trim())
            .map_err(|error| DbCanonError::Io(error.to_string()))?;
        Ok(PatrolDetail {
            entry,
            issues_markdown,
        })
    })
}

#[tauri::command]
pub fn patrol_diff_entries(input: PatrolDiffInput) -> Result<PatrolDiff, String> {
    command_result(|| {
        let root = require_root(&input.project_root)?;
        let stored = read_stored(&root);
        let archive = archive_root(&root, &stored);
        let store = ArchiveStore::open(&archive)
            .map_err(|error| DbCanonError::Io(format!("留档目录不可用: {error}")))?;
        let markdown = store
            .diff(
                input.from.trim(),
                input.to.trim(),
                language(input.lang.as_deref()),
            )
            .map_err(|error| DbCanonError::Io(error.to_string()))?;
        Ok(PatrolDiff {
            from: input.from,
            to: input.to,
            markdown,
        })
    })
}

#[tauri::command]
pub fn patrol_pin_entry(input: PatrolPinInput) -> Result<PatrolView, String> {
    command_result(|| {
        let root = require_root(&input.project_root)?;
        let stored = read_stored(&root);
        let archive = archive_root(&root, &stored);
        let mut store = ArchiveStore::open(&archive)
            .map_err(|error| DbCanonError::Io(format!("留档目录不可用: {error}")))?;
        if input.pinned {
            store
                .star(input.id.trim())
                .map_err(|error| DbCanonError::Io(error.to_string()))?;
        } else {
            store
                .unstar(input.id.trim())
                .map_err(|error| DbCanonError::Io(error.to_string()))?;
        }
        Ok(view_of(&root, &stored))
    })
}

fn resolve_cli_exe(explicit: Option<&str>) -> Result<String, DbCanonError> {
    if let Some(value) = explicit.map(str::trim).filter(|text| !text.is_empty()) {
        let path = PathBuf::from(value);
        if path.is_file() {
            return Ok(path.to_string_lossy().into_owned());
        }
        return Err(DbCanonError::InvalidInput(format!(
            "命令行路径不存在: {value}"
        )));
    }
    match crate::agent::resolve_cli() {
        Some(path) => Ok(path.to_string_lossy().into_owned()),
        None => Err(DbCanonError::InvalidInput(format!(
            "未找到 {} 命令行，定时任务无法执行；请先安装 CLI，或用 {} 指向可执行文件",
            crate::agent::CLI_NAME,
            crate::agent::CLI_ENV
        ))),
    }
}

fn systemd_quote(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    if escaped.contains(' ') || escaped.contains('\t') {
        format!("\"{escaped}\"")
    } else {
        escaped
    }
}

fn ps_single_quote(value: &str) -> String {
    value.replace('\'', "''")
}

fn windows_script(exe: &str, project: &str, archive: &str) -> String {
    format!(
        "$ErrorActionPreference = \"Stop\"\n\
$exe = '{exe}'\n\
$project = '{project}'\n\
$archive = '{archive}'\n\
& $exe patrol run --project-dir $project --archive-dir $archive --git\n\
",
        exe = ps_single_quote(exe),
        project = ps_single_quote(project),
        archive = ps_single_quote(archive)
    )
}

fn macos_plist(exe: &str, project: &str, archive: &str, interval_hours: u32) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\"><dict>\n\
  <key>Label</key><string>com.dbcanon.patrol</string>\n\
  <key>ProgramArguments</key><array>\n\
    <string>{exe}</string><string>patrol</string><string>run</string>\n\
    <string>--project-dir</string><string>{project}</string>\n\
    <string>--archive-dir</string><string>{archive}</string>\n\
    <string>--git</string>\n\
  </array>\n\
  <key>StartInterval</key><integer>{seconds}</integer>\n\
  <key>RunAtLoad</key><true/>\n\
</dict></plist>\n",
        exe = xml_escape(exe),
        project = xml_escape(project),
        archive = xml_escape(archive),
        seconds = u64::from(interval_hours) * 3600
    )
}

fn linux_unit(exe: &str, project: &str, archive: &str) -> String {
    format!(
        "[Unit]\nDescription=dbcanon read-only patrol\n\n\
[Service]\nType=oneshot\n\
ExecStart={exe} patrol run --project-dir {project} --archive-dir {archive} --git\n",
        exe = systemd_quote(exe),
        project = systemd_quote(project),
        archive = systemd_quote(archive)
    )
}

fn linux_timer(interval_hours: u32) -> String {
    format!(
        "[Unit]\nDescription=dbcanon patrol schedule\n\n\
[Timer]\nOnUnitActiveSec={hours}h\nPersistent=true\n\n\
[Install]\nWantedBy=timers.target\n",
        hours = interval_hours.max(1)
    )
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[tauri::command]
pub fn patrol_schedule_script(input: PatrolScriptInput) -> Result<PatrolScript, String> {
    command_result(|| {
        let root = require_root(&input.project_root)?;
        let stored = read_stored(&root);
        let archive = archive_root(&root, &stored);
        let exe = resolve_cli_exe(input.cli_path.as_deref())?;
        let project = root.to_string_lossy().into_owned();
        let archive_text = archive.to_string_lossy().into_owned();
        let target = input
            .os
            .as_deref()
            .map(|value| value.trim().to_ascii_lowercase())
            .unwrap_or_else(|| {
                if cfg!(windows) {
                    "windows".to_string()
                } else if cfg!(target_os = "macos") {
                    "macos".to_string()
                } else {
                    "linux".to_string()
                }
            });
        let hours = stored.interval_hours.max(1);
        let (file_name, content) = match target.as_str() {
            "windows" => (
                SCHEDULE_WINDOWS.to_string(),
                windows_script(&exe, &project, &archive_text),
            ),
            "macos" => (
                SCHEDULE_MACOS.to_string(),
                macos_plist(&exe, &project, &archive_text, hours),
            ),
            "linux" => (
                SCHEDULE_LINUX.to_string(),
                format!(
                    "{}\n{}",
                    linux_unit(&exe, &project, &archive_text),
                    linux_timer(hours)
                ),
            ),
            other => {
                return Err(DbCanonError::InvalidInput(format!(
                    "不支持的系统: {other}；可选 windows / macos / linux"
                )))
            }
        };
        let target_dir = root.join(".dbcanon").join("schedule");
        std::fs::create_dir_all(&target_dir)
            .map_err(|error| DbCanonError::Io(error.to_string()))?;
        let path = target_dir.join(&file_name);
        std::fs::write(&path, &content).map_err(|error| DbCanonError::Io(error.to_string()))?;
        Ok(PatrolScript {
            file_name,
            content,
            written_path: path.to_string_lossy().into_owned(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_core::project::{ProjectMeta, StoredSqlDocuments};
    use dbcanon_types::{Catalog, ColumnMeta, DriverKind, ScanSnapshot, TableMeta};

    fn fixture(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dbcanon-patrol-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let paths = ProjectPaths::new(&dir);
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                tables: vec![TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: Some("订单".to_string()),
                    columns: vec![ColumnMeta {
                        name: "id".to_string(),
                        data_type: "bigint".to_string(),
                        nullable: false,
                        comment: Some("主键".to_string()),
                        primary_key: true,
                        unique: true,
                        comment_source: Some("database".to_string()),
                    }],
                }],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        paths
            .save_scan_inputs(
                &ProjectMeta::new(DriverKind::Sqlite),
                &snapshot,
                &StoredSqlDocuments::default(),
            )
            .unwrap();
        paths
            .save_registry_replace(&RegistryDocument::new())
            .unwrap();
        dir
    }

    #[test]
    fn run_now_writes_an_archive_entry_and_lists_it() {
        let dir = fixture("run");
        let root = dir.to_string_lossy().into_owned();
        let result = patrol_run_now(PatrolRootInput {
            project_root: root.clone(),
            lang: None,
        })
        .unwrap();
        assert!(result.first_run);
        assert_eq!(result.entry.table_count, 1);
        assert!(result.entry.issue_count == 0);
        let archive = dir.join(DEFAULT_ARCHIVE_DIR).join(&result.entry.id);
        assert!(archive
            .join(dbcanon_patrol::ARCHIVE_SNAPSHOT_FILE)
            .is_file());
        assert!(archive.join(dbcanon_patrol::ARCHIVE_DIFF_FILE).is_file());

        let history = patrol_history_list(PatrolRootInput {
            project_root: root.clone(),
            lang: None,
        })
        .unwrap();
        assert_eq!(history.entries.len(), 1);
        assert_eq!(history.entries[0].id, result.entry.id);
        assert!(history.next_run_at.is_some());

        let detail = patrol_entry_detail(PatrolEntryInput {
            project_root: root.clone(),
            id: result.entry.id.clone(),
        })
        .unwrap();
        assert_eq!(detail.entry.id, result.entry.id);

        let second = patrol_run_now(PatrolRootInput {
            project_root: root,
            lang: None,
        })
        .unwrap();
        assert!(!second.first_run);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pin_protects_an_entry_from_retention() {
        let dir = fixture("pin");
        let root = dir.to_string_lossy().into_owned();
        let stored = StoredPatrol {
            retain: 1,
            ..StoredPatrol::default()
        };
        write_stored(&dir, &stored).unwrap();
        let first = patrol_run_now(PatrolRootInput {
            project_root: root.clone(),
            lang: None,
        })
        .unwrap();
        patrol_pin_entry(PatrolPinInput {
            project_root: root.clone(),
            id: first.entry.id.clone(),
            pinned: true,
        })
        .unwrap();
        patrol_run_now(PatrolRootInput {
            project_root: root.clone(),
            lang: None,
        })
        .unwrap();
        let history = patrol_history_list(PatrolRootInput {
            project_root: root,
            lang: None,
        })
        .unwrap();
        assert!(history
            .entries
            .iter()
            .any(|entry| entry.id == first.entry.id));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn diff_between_two_entries_returns_markdown() {
        let dir = fixture("diff");
        let root = dir.to_string_lossy().into_owned();
        let first = patrol_run_now(PatrolRootInput {
            project_root: root.clone(),
            lang: Some("zh".to_string()),
        })
        .unwrap();
        let second = patrol_run_now(PatrolRootInput {
            project_root: root.clone(),
            lang: Some("zh".to_string()),
        })
        .unwrap();
        let diff = patrol_diff_entries(PatrolDiffInput {
            project_root: root,
            from: first.entry.id,
            to: second.entry.id,
            lang: Some("zh".to_string()),
        })
        .unwrap();
        assert!(!diff.markdown.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn schedule_scripts_are_generated_per_platform() {
        let dir = fixture("script");
        let root = dir.to_string_lossy().into_owned();
        let cli = dir.join("path with space").join("dbcanon");
        std::fs::create_dir_all(cli.parent().unwrap()).unwrap();
        std::fs::write(&cli, b"bin").unwrap();
        let cli_text = cli.to_string_lossy().into_owned();
        let windows = patrol_schedule_script(PatrolScriptInput {
            project_root: root.clone(),
            os: Some("windows".to_string()),
            cli_path: Some(cli_text.clone()),
        })
        .unwrap();
        assert_eq!(windows.file_name, SCHEDULE_WINDOWS);
        assert!(windows.content.contains("patrol run --project-dir"));
        assert!(windows.content.contains("--archive-dir"));
        assert!(windows.content.contains("--git"));
        assert!(!windows.content.contains("--commit"));
        assert!(windows.content.contains(&cli_text.replace('\'', "''")));
        assert!(std::path::Path::new(&windows.written_path).is_file());
        let macos = patrol_schedule_script(PatrolScriptInput {
            project_root: root.clone(),
            os: Some("macos".to_string()),
            cli_path: Some(cli_text.clone()),
        })
        .unwrap();
        assert!(macos.content.contains("<key>StartInterval</key>"));
        assert!(macos.content.contains("<string>--git</string>"));
        assert!(!macos.content.contains("--commit"));
        let linux = patrol_schedule_script(PatrolScriptInput {
            project_root: root.clone(),
            os: Some("linux".to_string()),
            cli_path: Some(cli_text.clone()),
        })
        .unwrap();
        assert!(linux.content.contains("OnUnitActiveSec"));
        assert!(linux.content.contains(" --git"));
        assert!(linux.content.contains("ExecStart="));
        assert!(linux.content.contains("path with space"));
        let missing = patrol_schedule_script(PatrolScriptInput {
            project_root: root,
            os: Some("linux".to_string()),
            cli_path: Some(dir.join("nowhere").to_string_lossy().into_owned()),
        })
        .unwrap_err();
        assert!(missing.contains("命令行路径不存在"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn systemd_quoting_only_kicks_in_when_needed() {
        assert_eq!(
            systemd_quote("/usr/local/bin/dbcanon"),
            "/usr/local/bin/dbcanon"
        );
        assert_eq!(
            systemd_quote("/opt/my tools/dbcanon"),
            "\"/opt/my tools/dbcanon\""
        );
        assert_eq!(
            systemd_quote("C:\\tools\\dbcanon.exe"),
            "C:\\\\tools\\\\dbcanon.exe"
        );
    }

    #[test]
    fn ledger_reports_metrics_for_each_archive_entry() {
        let dir = fixture("ledger");
        let root = dir.to_string_lossy().into_owned();
        for _ in 0..2 {
            patrol_run_now(PatrolRootInput {
                project_root: root.clone(),
                lang: None,
            })
            .unwrap();
        }
        let points = patrol_ledger(PatrolRootInput {
            project_root: root,
            lang: None,
        })
        .unwrap();
        assert_eq!(points.len(), 2);
        assert!(points[0].created_at <= points[1].created_at);
        assert_eq!(points[0].tables, 1);
        assert_eq!(points[0].columns, 1);
        assert_eq!(points[0].documented_columns, 1);
        assert_eq!(points[0].comment_coverage_pct, 100.0);
        assert!(!points[0].estimated);
        assert_eq!(points[0].conflicts, Some(0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ledger_is_empty_without_archives() {
        let dir = fixture("ledger-empty");
        let points = patrol_ledger(PatrolRootInput {
            project_root: dir.to_string_lossy().into_owned(),
            lang: None,
        })
        .unwrap();
        assert!(points.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_without_snapshot_is_reported() {
        let dir = std::env::temp_dir().join(format!("dbcanon-patrol-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let error = patrol_run_now(PatrolRootInput {
            project_root: dir.to_string_lossy().into_owned(),
            lang: None,
        })
        .unwrap_err();
        assert!(error.contains("snapshot"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
