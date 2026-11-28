//! Phase 3 commands.
//!
//! - **Contract commands** (names and arguments of docs/10-phase3-contract.md): each calls the core
//!   method of the same name. Errors are the core's `CoreError` (`{ kind, message }`).
//! - **Shell commands** (not in the contract): a media picture as a data URL, choosing a folder to
//!   share, the firewall rule, what closing the window does, opening Windows' Bluetooth settings.
//!
//! Calls are controlled through `crate::phase3::calls` (`call_control`, `call_dial`), which picks
//! the phone line or the core; the plain `call_action` and `dial` are here too.

use std::collections::HashMap;

use axihub_core::{
    ActivityEntry, CallAction, CallInfo, CallRecord, ClipboardRecord, CoreError, MediaAction, MediaState, NetworkHealth, NotificationApp,
    NotificationAppMode, PhoneApps, ScreenSession, SimInfo, SmsMessage, SmsSendRequest, SmsSettings, SmsSettingsPatch, SmsThread, StorageListing, StorageRoot,
    StorageSettings, StorageSettingsPatch, StorageSort, Transfer,
};
use tauri::{AppHandle, State};

use super::system::{self, CloseAction};
use crate::hub::{running, HubState};

type Reply<T> = Result<T, CoreError>;

// ---------------------------------------------------------------- the gaps

#[tauri::command(rename_all = "snake_case")]
pub fn get_network_health(hub_state: State<'_, HubState>) -> Reply<NetworkHealth> {
    Ok(running(&hub_state)?.get_network_health())
}

#[tauri::command(rename_all = "snake_case")]
pub fn get_last_clipboard_for(hub_state: State<'_, HubState>, device_id: String) -> Reply<Option<ClipboardRecord>> {
    running(&hub_state)?.get_last_clipboard_for(&device_id)
}

/// The phone's messaging and dialler apps, whose own notifications Messages and Calls already show.
#[tauri::command(rename_all = "snake_case")]
pub fn get_phone_apps(hub_state: State<'_, HubState>, source: String) -> Reply<PhoneApps> {
    running(&hub_state)?.get_phone_apps(&source)
}

/// Asks the source now: `unreachable` when it is not connected, `failed` for an older core.
#[tauri::command(rename_all = "snake_case")]
pub async fn list_remote_notification_apps(hub_state: State<'_, HubState>, source: String) -> Reply<Vec<NotificationApp>> {
    running(&hub_state)?.list_remote_notification_apps(&source).await
}

/// `failed` when the source keeps these choices to itself (`allow_remote_app_modes` off).
#[tauri::command(rename_all = "snake_case")]
pub async fn set_remote_notification_app_mode(hub_state: State<'_, HubState>, source: String, app_id: String, mode: NotificationAppMode) -> Reply<()> {
    running(&hub_state)?.set_remote_notification_app_mode(&source, &app_id, mode).await
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_activity(hub_state: State<'_, HubState>, device_id: Option<String>, before_id: Option<u64>, limit: u32) -> Reply<Vec<ActivityEntry>> {
    running(&hub_state)?.list_activity(device_id.as_deref(), before_id, limit)
}

#[tauri::command(rename_all = "snake_case")]
pub fn clear_activity(hub_state: State<'_, HubState>, device_id: Option<String>) -> Reply<u32> {
    running(&hub_state)?.clear_activity(device_id.as_deref())
}

/// The shell's own entries (a screen shown over adb, which the core does not see).
#[tauri::command(rename_all = "snake_case")]
pub fn add_activity(hub_state: State<'_, HubState>, kind: String, device_id: Option<String>, detail: HashMap<String, String>) -> Reply<ActivityEntry> {
    running(&hub_state)?.add_activity(&kind, device_id.as_deref(), detail)
}

// ---------------------------------------------------------------- SMS

#[tauri::command(rename_all = "snake_case")]
pub fn list_sms_threads(
    hub_state: State<'_, HubState>,
    source: String,
    before_time: Option<u64>,
    before_thread: Option<String>,
    limit: u32,
    query: Option<String>,
) -> Reply<Vec<SmsThread>> {
    running(&hub_state)?.list_sms_threads(&source, before_time, before_thread.as_deref(), limit, query.as_deref())
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_sms(hub_state: State<'_, HubState>, source: String, thread: String, before_time: Option<u64>, before_id: Option<String>, limit: u32) -> Reply<Vec<SmsMessage>> {
    running(&hub_state)?.list_sms(&source, &thread, before_time, before_id.as_deref(), limit)
}

/// Returns at once in `queued`; `sms_send_changed` follows. `unreachable` when the phone is away.
#[tauri::command(rename_all = "snake_case")]
pub async fn send_sms(hub_state: State<'_, HubState>, source: String, address: String, body: String, sim: Option<u32>) -> Reply<SmsSendRequest> {
    running(&hub_state)?.send_sms(&source, &address, &body, sim).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sms_mark_read(hub_state: State<'_, HubState>, source: String, thread: String) -> Reply<()> {
    running(&hub_state)?.sms_mark_read(&source, &thread).await
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_sms_sims(hub_state: State<'_, HubState>, source: String) -> Reply<Vec<SimInfo>> {
    running(&hub_state)?.list_sms_sims(&source)
}

#[tauri::command(rename_all = "snake_case")]
pub fn clear_sms_history(hub_state: State<'_, HubState>, source: Option<String>) -> Reply<()> {
    running(&hub_state)?.clear_sms_history(source.as_deref())
}

#[tauri::command(rename_all = "snake_case")]
pub fn get_sms_settings(hub_state: State<'_, HubState>) -> Reply<SmsSettings> {
    Ok(running(&hub_state)?.get_sms_settings())
}

#[tauri::command(rename_all = "snake_case")]
pub fn update_sms_settings(hub_state: State<'_, HubState>, patch: SmsSettingsPatch) -> Reply<SmsSettings> {
    running(&hub_state)?.update_sms_settings(patch)
}

// ---------------------------------------------------------------- calls

#[tauri::command(rename_all = "snake_case")]
pub fn list_calls(hub_state: State<'_, HubState>, source: Option<String>) -> Reply<Vec<CallInfo>> {
    running(&hub_state)?.list_calls(source.as_deref())
}

/// Through the core only (the sound stays on the phone). The UI uses `call_control`, which takes the
/// phone line when it carries the phone.
#[tauri::command(rename_all = "snake_case")]
pub async fn call_action(hub_state: State<'_, HubState>, source: String, call_id: String, action: CallAction) -> Reply<()> {
    running(&hub_state)?.call_action(&source, &call_id, action).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn dial(hub_state: State<'_, HubState>, source: String, number: String, sim: Option<u32>) -> Reply<()> {
    running(&hub_state)?.dial(&source, &number, sim).await
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_call_history(
    hub_state: State<'_, HubState>,
    source: String,
    before_time: Option<u64>,
    before_id: Option<String>,
    limit: u32,
    query: Option<String>,
) -> Reply<Vec<CallRecord>> {
    running(&hub_state)?.list_call_history(&source, before_time, before_id.as_deref(), limit, query.as_deref())
}

// ---------------------------------------------------------------- media

#[tauri::command(rename_all = "snake_case")]
pub fn list_media(hub_state: State<'_, HubState>) -> Reply<Vec<MediaState>> {
    Ok(running(&hub_state)?.list_media())
}

#[tauri::command(rename_all = "snake_case")]
pub fn get_media(hub_state: State<'_, HubState>, source: String) -> Reply<Option<MediaState>> {
    running(&hub_state)?.get_media(&source)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn media_command(hub_state: State<'_, HubState>, source: String, session_id: String, action: MediaAction, position_ms: Option<u64>) -> Reply<()> {
    running(&hub_state)?.media_command(&source, &session_id, action, position_ms).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_media_volume(hub_state: State<'_, HubState>, source: String, level: u32) -> Reply<()> {
    running(&hub_state)?.set_media_volume(&source, level).await
}

/// Path of the picture (`<data_dir>/art/<hash>.png` or `.jpg`), or null until it has arrived.
#[tauri::command(rename_all = "snake_case")]
pub fn get_media_art(hub_state: State<'_, HubState>, hash: String) -> Reply<Option<String>> {
    running(&hub_state)?.get_media_art(&hash)
}

// ---------------------------------------------------------------- storage

#[tauri::command(rename_all = "snake_case")]
pub fn get_storage_settings(hub_state: State<'_, HubState>) -> Reply<StorageSettings> {
    Ok(running(&hub_state)?.get_storage_settings())
}

#[tauri::command(rename_all = "snake_case")]
pub fn update_storage_settings(hub_state: State<'_, HubState>, patch: StorageSettingsPatch) -> Reply<StorageSettings> {
    running(&hub_state)?.update_storage_settings(patch)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn storage_roots(hub_state: State<'_, HubState>, device_id: String) -> Reply<Vec<StorageRoot>> {
    running(&hub_state)?.storage_roots(&device_id).await
}

#[allow(clippy::too_many_arguments)]
#[tauri::command(rename_all = "snake_case")]
pub async fn storage_list(
    hub_state: State<'_, HubState>,
    device_id: String,
    root: String,
    path: String,
    cursor: Option<String>,
    limit: u32,
    sort: StorageSort,
    descending: bool,
) -> Reply<StorageListing> {
    running(&hub_state)?.storage_list(&device_id, &root, &path, cursor.as_deref(), limit, sort, descending).await
}

/// Path of a cached picture in `<data_dir>/thumbs/`, or null. The web view shows it through the
/// asset protocol, which `phase3::on_core_started` allows for that folder only.
#[tauri::command(rename_all = "snake_case")]
pub async fn storage_thumbnail(hub_state: State<'_, HubState>, device_id: String, root: String, path: String, max_px: u32) -> Reply<Option<String>> {
    running(&hub_state)?.storage_thumbnail(&device_id, &root, &path, max_px).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn storage_fetch(hub_state: State<'_, HubState>, device_id: String, root: String, paths: Vec<String>, dest_dir: Option<String>) -> Reply<Transfer> {
    running(&hub_state)?.storage_fetch(&device_id, &root, &paths, dest_dir.as_deref()).await
}

/// One file (at most 256 MiB) into `<data_dir>/open/`, for a quick look.
#[tauri::command(rename_all = "snake_case")]
pub async fn storage_open(hub_state: State<'_, HubState>, device_id: String, root: String, path: String) -> Reply<String> {
    running(&hub_state)?.storage_open(&device_id, &root, &path).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn send_files_to(hub_state: State<'_, HubState>, device_id: String, paths: Vec<String>, root: String, dir_path: String) -> Reply<Transfer> {
    running(&hub_state)?.send_files_to(&device_id, &paths, &root, &dir_path).await
}

// ---------------------------------------------------------------- screen

/// Sessions that have not ended, both roles.
#[tauri::command(rename_all = "snake_case")]
pub fn list_screen_sessions(hub_state: State<'_, HubState>) -> Reply<Vec<ScreenSession>> {
    Ok(running(&hub_state)?.list_screen_sessions())
}

// ---------------------------------------------------------------- shell commands

/// The rule to allow local discovery through Windows Firewall, as text to copy. Never run here.
#[tauri::command(rename_all = "snake_case")]
pub fn firewall_rule() -> String {
    system::firewall_rule()
}

/// What closing the main window does: `tray`, `quit`, or null while the user has not chosen.
#[tauri::command(rename_all = "snake_case")]
pub fn get_close_action(app: AppHandle) -> Option<CloseAction> {
    system::load_prefs(&app).close_action
}

/// Stores the choice; with `close_now` the window is then closed that way (the first-close dialog).
#[tauri::command(rename_all = "snake_case")]
pub fn set_close_action(app: AppHandle, action: CloseAction, close_now: bool) -> Result<(), String> {
    system::update_prefs(&app, |p| p.close_action = Some(action))?;
    if close_now {
        match action {
            CloseAction::Tray => crate::window::hide_main(&app),
            CloseAction::Quit => crate::window::quit(&app),
        }
    }
    Ok(())
}

/// Windows' Bluetooth settings page (the first step of the call-sound setup). Only that page.
#[tauri::command(rename_all = "snake_case")]
pub fn open_bluetooth_settings(app: AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !cfg!(windows) {
        return Err("Open your desktop's Bluetooth settings to connect the phone.".into());
    }
    app.opener().open_url("ms-settings:bluetooth", None::<&str>).map_err(|e| e.to_string())
}
