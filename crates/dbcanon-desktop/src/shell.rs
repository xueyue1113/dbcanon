#[cfg(windows)]
pub fn configure(window: &tauri::WebviewWindow) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings;

    let _ = window.with_webview(|webview| unsafe {
        let controller = webview.controller();
        if let Ok(core) = controller.CoreWebView2() {
            if let Ok(settings) = core.Settings() {
                let settings: &ICoreWebView2Settings = &settings;
                let _ = settings.SetAreDevToolsEnabled(false);
                let _ = settings.SetAreDefaultContextMenusEnabled(false);
                let _ = settings.SetIsStatusBarEnabled(false);
                let _ = settings.SetIsZoomControlEnabled(false);
                let _ = settings.SetIsBuiltInErrorPageEnabled(false);
            }
        }
    });

    let handle = window.clone();
    let suspended = std::cell::Cell::new(false);
    window.on_window_event(move |event| {
        let relevant = matches!(
            event,
            tauri::WindowEvent::Resized(_) | tauri::WindowEvent::Focused(_)
        );
        if !relevant {
            return;
        }
        let minimized = handle.is_minimized().unwrap_or(false);
        if minimized == suspended.get() {
            return;
        }
        suspended.set(minimized);
        let _ = handle.with_webview(move |webview| {
            use webview2_com::Microsoft::Web::WebView2::Win32::{
                ICoreWebView2TrySuspendCompletedHandler, ICoreWebView2_3,
            };
            unsafe {
                let controller = webview.controller();
                let Ok(core) = controller.CoreWebView2() else {
                    return;
                };
                use windows_core::Interface;
                let Ok(core) = core.cast::<ICoreWebView2_3>() else {
                    return;
                };
                if minimized {
                    let _ = controller.SetIsVisible(false);
                    let _ = core.TrySuspend(None::<&ICoreWebView2TrySuspendCompletedHandler>);
                } else {
                    let _ = core.Resume();
                    let _ = controller.SetIsVisible(true);
                }
            }
        });
    });
}

#[cfg(not(windows))]
pub fn configure(_window: &tauri::WebviewWindow) {}
