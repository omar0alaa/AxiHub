//! Phase 2 commands.
//!
//! - **Contract commands** (names and arguments of docs/09-phase2-contract.md): each calls the core
//!   method of the same name. Errors are the core's `CoreError`, which serialises as
//!   `{ kind, message }`. `send_clipboard` reads the local clipboard first.
//! - **Shell commands** (not in the contract): pickers, "show in folder", opening a link, the
//!   default receive folder, a notification icon as a data URL for the web view, and stopping a
//!   ring on this computer.

use axihub_core::{
    ClipboardContent, ClipboardSettings, ClipboardSettingsPatch, CoreError, FileSettings, FileSettingsPatch, HistoryApp, NotificationItem,
    NotificationListState, NotificationSettings, NotificationSettingsPatch, Transfer,
};
use tauri::{AppHandle, State};

use crate::{
    hub::{running, HubState},
    platform::{clipboard, files},
};

type Reply<T> = Result<T, CoreError>;

// ---------------------------------------------------------------- clipboard

/// Sends the current local clipboard to one device or to every connected one. The clipboard is read
/// first, so what is sent is what is on it now: private content is reported as such and nothing is
/// sent; something AxiHub does not sync (files, other formats) and content that just arrived from
/// another device are refused instead of sending an older copy.
#[tauri::command(rename_all = "snake_case")]
pub async fn send_clipboard(app: AppHandle, hub_state: State<'_, HubState>, device_id: Option<String>) -> Reply<()> {
    let hub = running(&hub_state)?;
    let read = tauri::async_runtime::spawn_blocking(clipboard::read)
        .await
        .map_err(|e| CoreError::Failed(e.to_string()))?
        .map_err(|e| CoreError::Failed(format!("could not read the clipboard: {e}")))?;
    if read.sensitive {
        hub.clipboard_local_changed(None, true)?;
        return Err(CoreError::NotFound("the clipboard holds something marked private, which is never sent".into()));
    }
    if read.own {
        return Err(CoreError::Failed("the clipboard holds what another device just sent; copy something here first".into()));
    }
    let Some(content) = read.content else {
        let why = read.skipped.unwrap_or_else(|| "it holds nothing AxiHub can send (text or an image)".into());
        return Err(CoreError::NotFound(format!("nothing to send: {why}")));
    };
    // The same content reported again is ignored by the core, so this does not send it twice.
    super::hand_to_core(&app, &content).map_err(CoreError::Failed)?;
    hub.send_clipboard(device_id.as_deref()).await
}

#[tauri::command(rename_all = "snake_case")]
pub fn get_clipboard_settings(hub_state: State<'_, HubState>) -> Reply<ClipboardSettings> {
    Ok(running(&hub_state)?.get_clipboard_settings())
}

#[tauri::command(rename_all = "snake_case")]
pub fn update_clipboard_settings(hub_state: State<'_, HubState>, patch: ClipboardSettingsPatch) -> Reply<ClipboardSettings> {
    running(&hub_state)?.update_clipboard_settings(patch)
}

#[tauri::command(rename_all = "snake_case")]
pub fn get_last_clipboard(hub_state: State<'_, HubState>) -> Reply<Option<ClipboardContent>> {
    Ok(running(&hub_state)?.get_last_clipboard())
}

// ---------------------------------------------------------------- notifications

#[tauri::command(rename_all = "snake_case")]
pub fn list_notifications(
    hub_state: State<'_, HubState>,
    source: String,
    state: NotificationListState,
    before_seq: Option<u64>,
    limit: u32,
    query: Option<String>,
    app_id: Option<String>,
) -> Reply<Vec<NotificationItem>> {
    running(&hub_state)?.list_notifications(&source, state, before_seq, limit, query.as_deref(), app_id.as_deref())
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_notification_history_apps(hub_state: State<'_, HubState>, source: String) -> Reply<Vec<HistoryApp>> {
    running(&hub_state)?.list_notification_history_apps(&source)
}

/// Fails `unreachable` while the source is offline.
#[tauri::command(rename_all = "snake_case")]
pub async fn notification_action(hub_state: State<'_, HubState>, source: String, key: String, action_id: String, text: Option<String>) -> Reply<()> {
    running(&hub_state)?.notification_action(&source, &key, &action_id, text).await
}

/// Dismisses here at once (the core's `notification_changed` withdraws this computer's system
/// notification) and on the source, now or when it is back.
#[tauri::command(rename_all = "snake_case")]
pub async fn notification_dismiss(hub_state: State<'_, HubState>, source: String, key: String) -> Reply<()> {
    running(&hub_state)?.notification_dismiss(&source, &key).await
}

/// Path of the PNG, always `<data_dir>/icons/<hash>.png`, or null until it has been fetched.
#[tauri::command(rename_all = "snake_case")]
pub fn get_notification_icon(hub_state: State<'_, HubState>, hash: String) -> Reply<Option<String>> {
    running(&hub_state)?.get_notification_icon(&hash)
}

/// The icon as a `data:image/png;base64,...` URL, which the web view can show under its content
/// security policy (it allows `data:` images but not files). Null until it has been fetched.
#[tauri::command(rename_all = "snake_case")]
pub fn notification_icon_url(hub_state: State<'_, HubState>, hash: String) -> Reply<Option<String>> {
    Ok(running(&hub_state)?.get_notification_icon_png(&hash)?.map(|png| format!("data:image/png;base64,{}", base64(&png))))
}

/// Deletes this computer's copy of dismissed notifications; active ones stay.
#[tauri::command(rename_all = "snake_case")]
pub fn clear_notification_history(hub_state: State<'_, HubState>, source: Option<String>) -> Reply<()> {
    running(&hub_state)?.clear_notification_history(source.as_deref())
}

#[tauri::command(rename_all = "snake_case")]
pub fn get_notification_settings(hub_state: State<'_, HubState>) -> Reply<NotificationSettings> {
    Ok(running(&hub_state)?.get_notification_settings())
}

#[tauri::command(rename_all = "snake_case")]
pub fn update_notification_settings(hub_state: State<'_, HubState>, patch: NotificationSettingsPatch) -> Reply<NotificationSettings> {
    running(&hub_state)?.update_notification_settings(patch)
}

// ---------------------------------------------------------------- files and links

#[tauri::command(rename_all = "snake_case")]
pub async fn send_files(hub_state: State<'_, HubState>, device_id: String, paths: Vec<String>) -> Reply<Transfer> {
    running(&hub_state)?.send_files(&device_id, &paths).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn accept_transfer(hub_state: State<'_, HubState>, id: String) -> Reply<()> {
    running(&hub_state)?.accept_transfer(&id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn decline_transfer(hub_state: State<'_, HubState>, id: String) -> Reply<()> {
    running(&hub_state)?.decline_transfer(&id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn cancel_transfer(hub_state: State<'_, HubState>, id: String) -> Reply<()> {
    running(&hub_state)?.cancel_transfer(&id).await
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_transfers(hub_state: State<'_, HubState>) -> Reply<Vec<Transfer>> {
    Ok(running(&hub_state)?.list_transfers())
}

/// Forgets finished transfers; returns how many.
#[tauri::command(rename_all = "snake_case")]
pub fn clear_finished_transfers(hub_state: State<'_, HubState>) -> Reply<u32> {
    Ok(running(&hub_state)?.clear_finished_transfers())
}

#[tauri::command(rename_all = "snake_case")]
pub fn get_file_settings(hub_state: State<'_, HubState>) -> Reply<FileSettings> {
    Ok(running(&hub_state)?.get_file_settings())
}

#[tauri::command(rename_all = "snake_case")]
pub fn update_file_settings(hub_state: State<'_, HubState>, patch: FileSettingsPatch) -> Reply<FileSettings> {
    running(&hub_state)?.update_file_settings(patch)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn send_link(hub_state: State<'_, HubState>, device_id: String, text: String) -> Reply<()> {
    running(&hub_state)?.send_link(&device_id, &text).await
}

// ---------------------------------------------------------------- ring

#[tauri::command(rename_all = "snake_case")]
pub async fn ring(hub_state: State<'_, HubState>, device_id: String) -> Reply<()> {
    running(&hub_state)?.ring(&device_id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn stop_ring(hub_state: State<'_, HubState>, device_id: String) -> Reply<()> {
    running(&hub_state)?.stop_ring(&device_id).await
}

/// Stops this computer's ring sound (the Stop button of the ringing prompt) and tells every device
/// that asked it to ring (`ring_ended`).
#[tauri::command(rename_all = "snake_case")]
pub async fn stop_local_ring(app: AppHandle, hub_state: State<'_, HubState>) -> Reply<()> {
    super::on_ring_stopped(&app, None);
    running(&hub_state)?.ring_ended(None).await
}

// ---------------------------------------------------------------- shell commands

/// The system's file picker. Empty when cancelled.
#[tauri::command(rename_all = "snake_case")]
pub async fn pick_files(app: AppHandle, title: Option<String>) -> Result<Vec<String>, String> {
    let title = title.unwrap_or_else(|| "Choose files to send".into());
    tauri::async_runtime::spawn_blocking(move || files::pick_files(&app, &title))
        .await
        .map(|paths| paths.into_iter().map(|p| p.to_string_lossy().into_owned()).collect())
        .map_err(|e| e.to_string())
}

/// The system's folder picker. Null when cancelled.
#[tauri::command(rename_all = "snake_case")]
pub async fn pick_folder(app: AppHandle, title: Option<String>, start: Option<String>) -> Result<Option<String>, String> {
    let title = title.unwrap_or_else(|| "Choose a folder".into());
    tauri::async_runtime::spawn_blocking(move || files::pick_folder(&app, &title, start.as_deref().map(std::path::Path::new)))
        .await
        .map(|p| p.map(|p| p.to_string_lossy().into_owned()))
        .map_err(|e| e.to_string())
}

/// Opens the file manager with the file selected.
#[tauri::command(rename_all = "snake_case")]
pub fn reveal_path(app: AppHandle, path: String) -> Result<(), String> {
    files::reveal(&app, std::path::Path::new(&path))
}

/// Opens a folder in the file manager, creating it when missing (the receive folder).
#[tauri::command(rename_all = "snake_case")]
pub fn open_folder(app: AppHandle, path: String) -> Result<(), String> {
    files::open_folder(&app, std::path::Path::new(&path))
}

/// `Downloads/AxiHub` on this computer.
#[tauri::command(rename_all = "snake_case")]
pub fn default_receive_dir(app: AppHandle) -> String {
    files::default_receive_dir(&app).to_string_lossy().into_owned()
}

/// Opens a web link in the default browser. Anything that is not an `http(s)` link is refused.
#[tauri::command(rename_all = "snake_case")]
pub fn open_link(app: AppHandle, text: String) -> Result<(), String> {
    super::open_url(&app, &text)
}

/// Whether the developer panel's commands work in this build (debug builds only).
#[tauri::command(rename_all = "snake_case")]
pub fn dev_tools_available() -> bool {
    cfg!(debug_assertions)
}

/// Standard base64 with padding.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { ALPHABET[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { ALPHABET[n as usize & 63] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::base64;

    #[test]
    fn base64_matches_the_standard_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foob"), "Zm9vYg==");
        assert_eq!(base64(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xfb, 0xff, 0xfe]), "+//+");
    }
}
