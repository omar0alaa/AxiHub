//! The main window: show, focus, hide.

use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_window_state::AppHandleExt;

pub const MAIN: &str = "main";

/// Shows the main window and brings it to the front, restoring it if minimised.
pub fn show_main<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Hides the main window to the tray, saving its size and position first.
pub fn hide_main<R: Runtime>(app: &AppHandle<R>) {
    if !crate::test_copy() {
        let _ = app.save_window_state(crate::window_state_flags());
    }
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.hide();
    }
}

/// Toggles between shown-and-focused and hidden. Used by a click on the tray icon.
pub fn toggle_main<R: Runtime>(app: &AppHandle<R>) {
    match app.get_webview_window(MAIN) {
        Some(window) if window.is_visible().unwrap_or(false) && window.is_focused().unwrap_or(false) => hide_main(app),
        _ => show_main(app),
    }
}

/// Saves window state and ends the process. The only way out besides the OS.
pub fn quit<R: Runtime>(app: &AppHandle<R>) {
    if !crate::test_copy() {
        let _ = app.save_window_state(crate::window_state_flags());
    }
    app.exit(0);
}

/// Whether the main window is visible and has the focus: the user is looking at the app.
pub fn is_in_front<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.get_webview_window(MAIN).is_some_and(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false) && !w.is_minimized().unwrap_or(false))
}
