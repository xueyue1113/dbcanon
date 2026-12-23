use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use dbcanon_types::DbCanonError;
use serde::{Deserialize, Serialize};
use tauri::Manager;
use tauri_plugin_updater::UpdaterExt;

use crate::connections::app_data_dir;

pub(crate) fn run_log_path() -> PathBuf {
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

pub(crate) fn log_text(value: &str) -> String {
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
pub(crate) fn run_log_tail(input: RunLogInput) -> Result<RunLogView, String> {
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
pub(crate) fn path_check(input: PathCheckInput) -> Result<PathCheckView, String> {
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

pub(crate) fn require_text(value: Option<&str>, label: &str) -> Result<String, DbCanonError> {
    let text = value.unwrap_or_default().trim();
    if text.is_empty() {
        Err(DbCanonError::InvalidInput(format!("{label} is required")))
    } else {
        Ok(text.to_string())
    }
}

pub(crate) fn lock_error<T>(_error: std::sync::PoisonError<T>) -> DbCanonError {
    DbCanonError::InvalidInput("desktop state is unavailable".to_string())
}

pub(crate) fn command_result<T>(
    operation: impl FnOnce() -> Result<T, DbCanonError>,
) -> Result<T, String> {
    operation().map_err(|error| error.to_string())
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
pub(crate) fn open_path(input: OpenPathInput) -> Result<(), String> {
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
pub(crate) fn open_url(input: OpenUrlInput) -> Result<(), String> {
    command_result(|| {
        let url = require_text(Some(&input.url), "url")?;
        open_external(url.trim())
    })
}

pub(crate) fn open_external(url: &str) -> Result<(), DbCanonError> {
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

pub(crate) fn spawn_open(path: &Path) -> Result<(), DbCanonError> {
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

pub(crate) fn describe_update_error(error: tauri_plugin_updater::Error) -> String {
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
pub(crate) fn app_version(app: tauri::AppHandle) -> AppVersionInfo {
    let package = app.package_info();
    AppVersionInfo {
        version: package.version.to_string(),
        identifier: app.config().identifier.clone(),
        target: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
    }
}

#[tauri::command]
pub(crate) async fn update_check(app: tauri::AppHandle) -> Result<UpdateCheck, String> {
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
pub(crate) async fn update_install(app: tauri::AppHandle) -> Result<(), String> {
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
pub(crate) fn app_restart(app: tauri::AppHandle) {
    app.restart();
}

pub(crate) fn focus_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}
