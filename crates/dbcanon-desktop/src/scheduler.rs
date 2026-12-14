//! In-app patrol scheduling and the tray entry point.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::patrol::{patrol_run_now, read_stored, view_of, PatrolRootInput};

pub const TICK: Duration = Duration::from_secs(60);
const RETRY_COOLDOWN: Duration = Duration::from_secs(600);
const TRAY_ID: &str = "dbcanon-tray";
const MENU_OPEN: &str = "tray-open";
const MENU_PATROL: &str = "tray-patrol";
const MENU_QUIT: &str = "tray-quit";

#[derive(Default)]
pub struct SchedulerRuntime {
    busy: AtomicBool,
    failures: Mutex<HashMap<String, Instant>>,
}

pub fn install(app: &AppHandle) {
    if let Err(error) = install_tray(app) {
        eprintln!("dbcanon: tray unavailable: {error}");
    }
    let handle = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(TICK);
        run_due(&handle);
    });
}

fn install_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, MENU_OPEN, "打开 dbcanon", true, None::<&str>)?;
    let patrol = MenuItem::with_id(app, MENU_PATROL, "立即巡查当前项目", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, MENU_QUIT, "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &patrol, &quit])?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("dbcanon")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            MENU_OPEN => reveal_main(app),
            MENU_PATROL => run_active(app),
            MENU_QUIT => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                reveal_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }
    builder.build(app)?;
    Ok(())
}

fn reveal_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn run_active(app: &AppHandle) {
    let Some(root) = app.state::<crate::DesktopState>().active_root() else {
        return;
    };
    std::thread::spawn(move || {
        let input = PatrolRootInput {
            project_root: root.to_string_lossy().into_owned(),
            lang: None,
        };
        if let Err(error) = patrol_run_now(input) {
            eprintln!("dbcanon: patrol from tray failed: {error}");
        }
    });
}

pub(crate) fn run_due(app: &AppHandle) {
    let runtime = app.state::<SchedulerRuntime>();
    if runtime.busy.swap(true, Ordering::SeqCst) {
        return;
    }
    let now_iso = dbcanon_types::time::iso8601_utc(SystemTime::now());
    for root in configured_roots() {
        if !take_due(&runtime, &root, &now_iso) {
            continue;
        }
        let input = PatrolRootInput {
            project_root: root.clone(),
            lang: None,
        };
        match patrol_run_now(input) {
            Ok(_) => {
                if let Ok(mut map) = runtime.failures.lock() {
                    map.remove(&root);
                }
            }
            Err(error) => {
                eprintln!("dbcanon: scheduled patrol failed for {root}: {error}");
                if let Ok(mut map) = runtime.failures.lock() {
                    map.insert(root, Instant::now());
                }
            }
        }
    }
    runtime.busy.store(false, Ordering::SeqCst);
}

fn configured_roots() -> Vec<String> {
    let data_dir = crate::app_data_dir();
    match crate::connections::list_connections(&data_dir) {
        Ok(list) => dedup_roots(list.into_iter().map(|item| item.project_root)),
        Err(_) => Vec::new(),
    }
}

pub(crate) fn dedup_roots<I: IntoIterator<Item = String>>(roots: I) -> Vec<String> {
    let mut seen: Vec<(String, String)> = Vec::new();
    for root in roots {
        let trimmed = root.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_ascii_lowercase();
        if !seen.iter().any(|item| item.0 == key) {
            seen.push((key, trimmed.to_string()));
        }
    }
    seen.into_iter().map(|item| item.1).collect()
}

fn take_due(runtime: &SchedulerRuntime, root: &str, now_iso: &str) -> bool {
    let path = Path::new(root);
    let stored = read_stored(path);
    if !stored.enabled {
        return false;
    }
    let view = view_of(path, &stored);
    if !is_due(view.next_run_at.as_deref(), now_iso) {
        return false;
    }
    if let Ok(map) = runtime.failures.lock() {
        if let Some(at) = map.get(root) {
            if at.elapsed() < RETRY_COOLDOWN {
                return false;
            }
        }
    }
    true
}

pub(crate) fn is_due(next_run_at: Option<&str>, now_iso: &str) -> bool {
    match next_run_at {
        None => true,
        Some(value) => value <= now_iso,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_without_an_archive_is_due_for_a_baseline() {
        assert!(is_due(None, "2026-12-14T04:00:00Z"));
    }

    #[test]
    fn a_future_plan_is_not_due_and_a_past_one_is() {
        assert!(!is_due(
            Some("2026-12-14T08:00:00Z"),
            "2026-12-14T04:00:00Z"
        ));
        assert!(is_due(Some("2026-12-14T04:00:00Z"), "2026-12-14T04:00:00Z"));
        assert!(is_due(Some("2026-12-13T23:00:00Z"), "2026-12-14T04:00:00Z"));
    }

    #[test]
    fn duplicate_and_blank_project_roots_collapse() {
        let roots = dedup_roots(vec![
            "E:/work/demo".to_string(),
            " E:/work/demo ".to_string(),
            "".to_string(),
            "e:/WORK/demo".to_string(),
            "E:/work/other".to_string(),
        ]);
        assert_eq!(roots, vec!["E:/work/demo", "E:/work/other"]);
    }

    #[test]
    fn a_disabled_project_is_never_scheduled() {
        let dir = std::env::temp_dir().join(format!("dbcanon-sched-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let runtime = SchedulerRuntime::default();
        assert!(!take_due(
            &runtime,
            &dir.to_string_lossy(),
            "2026-12-14T04:00:00Z"
        ));
        std::fs::write(
            dir.join("patrol.json"),
            r#"{"enabled":true,"interval_hours":6}"#,
        )
        .unwrap();
        assert!(take_due(
            &runtime,
            &dir.to_string_lossy(),
            "2026-12-14T04:00:00Z"
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
