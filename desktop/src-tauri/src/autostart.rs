//! Start at login, through tauri-plugin-autostart.
//!
//! Off by default: nothing here runs unless the `start_at_login` setting is
//! changed. On Windows the plugin writes a value under
//! HKCU\Software\Microsoft\Windows\CurrentVersion\Run; on Linux it writes an
//! XDG autostart entry (~/.config/autostart/AxiHub.desktop), which KDE Plasma honours.
//! The entry launches the app with `--minimized`, so it starts in the tray.

use tauri::{AppHandle, Runtime};
use tauri_plugin_autostart::ManagerExt;

/// Makes the login item match the setting. Only touches the system when they differ.
pub fn apply<R: Runtime>(app: &AppHandle<R>, enabled: bool) -> Result<(), String> {
    let launcher = app.autolaunch();
    let current = launcher.is_enabled().map_err(|e| format!("Could not read the start-at-login state: {e}"))?;
    if current == enabled {
        return Ok(());
    }
    if enabled {
        launcher.enable().map_err(|e| format!("Could not turn on start at login: {e}"))
    } else {
        launcher.disable().map_err(|e| format!("Could not turn off start at login: {e}"))
    }
}

/// Whether the login item exists right now. The hub reads it on start-up to reconcile the
/// stored setting with the system (the user may have removed the item in Task Manager or
/// System Settings). An error means "could not tell", which is not the same as "off".
pub fn query<R: Runtime>(app: &AppHandle<R>) -> Result<bool, String> {
    app.autolaunch().is_enabled().map_err(|e| format!("Could not read the start-at-login state: {e}"))
}
