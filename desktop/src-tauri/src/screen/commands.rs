//! The Screen feature's commands. Not part of the core's contract: the shell owns adb and scrcpy.
//! Arguments are snake_case like every other command; failures reject with `{ kind, message }`.

use std::time::Duration;

use axihub_devicetools::parse::{ServiceKind, WirelessService};
use axihub_devicetools::{GrantOutcome, InputMode, SwitchReport, WorkerStart};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::prefs::AdbServerMode;
use super::view::{ScreenSnapshot, WirelessView};
use super::{logic, Reply, ScreenError, ScreenState};

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ScreenSettingsPatch {
    pub adb_server: Option<AdbServerMode>,
    pub worker_autostart: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PairReply {
    pub message: String,
    /// The address AxiHub connected to after pairing, when it found one.
    pub connected: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConnectReply {
    pub address: String,
    pub already_connected: bool,
}

fn adb_of(state: &State<'_, ScreenState>) -> Reply<axihub_devicetools::Adb> {
    state.0.adb().ok_or_else(|| ScreenError::new("no_tools", "The Android tools are not downloaded yet."))
}

/// Everything at once; `screen_changed` carries the same after each change.
#[tauri::command(rename_all = "snake_case")]
pub fn screen_state(state: State<'_, ScreenState>) -> ScreenSnapshot {
    state.0.current_snapshot()
}

/// Downloads, verifies and unpacks the pinned scrcpy and adb (progress arrives in the snapshot).
/// Does nothing when they are already there.
#[tauri::command(rename_all = "snake_case")]
pub fn screen_fetch_tools(state: State<'_, ScreenState>) {
    state.0.fetch_tools();
}

/// Installs the screen tools from a file the user picks (the pinned release archive, checked by its
/// SHA-256), for a computer that cannot download it. Returns false when the picker was cancelled.
#[tauri::command(rename_all = "snake_case")]
pub async fn screen_install_tools_file(app: tauri::AppHandle, state: State<'_, ScreenState>) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog().file().set_title("Choose the screen tools archive").add_filter("Archive", &["zip", "tar", "gz", "xz"]).blocking_pick_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(path) = picked.and_then(|f| f.into_path().ok()) else { return Ok(false) };
    state.0.install_tools_from(path);
    Ok(true)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn screen_update_settings(state: State<'_, ScreenState>, patch: ScreenSettingsPatch) -> Reply<ScreenSnapshot> {
    let inner = state.0.clone();
    if let Some(on) = patch.worker_autostart {
        inner.with_prefs(|p| p.worker_autostart = on);
        if on {
            // Devices already reachable whose worker is not running get it now.
            let paired = super::paired_devices(&inner.app);
            let due: Vec<String> = {
                let m = inner.model.lock().unwrap();
                m.reachable
                    .iter()
                    .filter(|id| matches!(m.workers.get(*id).map(|w| &w.state), Some(super::view::WorkerState::NotRunning)))
                    .filter(|id| paired.iter().any(|p| &p.id == *id && super::offers_clipboard(p)))
                    .cloned()
                    .collect()
            };
            for id in due {
                let inner = inner.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = inner.start_worker(&id).await;
                });
            }
        }
    }
    if let Some(mode) = patch.adb_server {
        inner.set_adb_server(mode).await;
    }
    inner.emit();
    Ok(inner.current_snapshot())
}

/// Only with the user's consent: stops the other adb server holding the port (a different
/// protocol version) and starts the bundled one in its place.
#[tauri::command(rename_all = "snake_case")]
pub async fn screen_replace_adb_server(state: State<'_, ScreenState>) -> Reply<()> {
    state.0.clone().replace_adb_server().await
}

/// Wireless-debugging services on the network (adb's own discovery).
#[tauri::command(rename_all = "snake_case")]
pub async fn screen_discover(state: State<'_, ScreenState>) -> Reply<Vec<WirelessService>> {
    Ok(adb_of(&state)?.discover_wireless().await?)
}

/// Pairs with the address and six-digit code from the device's "Pair device with pairing code"
/// dialog, then connects to the same device if its connect service shows up within a few seconds
/// (adb usually connects by itself as well).
#[tauri::command(rename_all = "snake_case")]
pub async fn screen_pair(state: State<'_, ScreenState>, address: String, code: String) -> Reply<PairReply> {
    let adb = adb_of(&state)?;
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let paired = adb.pair(address.trim(), &code).await?;
    let host = address.trim().rsplit_once(':').map(|(h, _)| h.to_string()).unwrap_or_default();
    let mut connected = None;
    for _ in 0..6 {
        if let Ok(services) = adb.discover_wireless().await {
            if let Some(s) = services.iter().find(|s| s.kind == ServiceKind::Connect && s.host == host) {
                if adb.connect(&s.address).await.is_ok() {
                    connected = Some(s.address.clone());
                    break;
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    Ok(PairReply { message: paired.message, connected })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn screen_connect(state: State<'_, ScreenState>, address: String) -> Reply<ConnectReply> {
    let r = adb_of(&state)?.connect(address.trim()).await?;
    Ok(ConnectReply { address: r.address, already_connected: r.already_connected })
}

/// The user says which paired device a connected adb device is. Remembered by its serial.
#[tauri::command(rename_all = "snake_case")]
pub fn screen_assign(state: State<'_, ScreenState>, device_id: String, serial: String) -> Reply<()> {
    let inner = state.0.clone();
    let dev = {
        let m = inner.model.lock().unwrap();
        m.devices.iter().find(|d| d.serial == serial || d.alternate_serials.contains(&serial)).cloned()
    }
    .ok_or_else(|| ScreenError::new("not_found", "That device is no longer connected."))?;
    inner.with_prefs(|p| {
        let all: Vec<String> = std::iter::once(dev.serial.clone()).chain(dev.alternate_serials.iter().cloned()).collect();
        for (id, mem) in p.devices.iter_mut() {
            if *id != device_id {
                mem.serials.retain(|s| !all.contains(s));
                if let Some(hs) = &dev.hardware_serial {
                    mem.hardware_serials.retain(|x| x != hs);
                }
            }
        }
        let mem = p.devices.entry(device_id.clone()).or_default();
        mem.manual = true;
        for s in all {
            if !mem.serials.contains(&s) {
                mem.serials.push(s);
            }
        }
        if let Some(hs) = &dev.hardware_serial {
            if !mem.hardware_serials.contains(hs) {
                mem.hardware_serials.push(hs.clone());
            }
        }
    });
    inner.rematch();
    Ok(())
}

/// Forgets which adb device this paired device is (a wrong manual choice).
#[tauri::command(rename_all = "snake_case")]
pub fn screen_forget(state: State<'_, ScreenState>, device_id: String) {
    let inner = state.0.clone();
    inner.with_prefs(|p| {
        if let Some(mem) = p.devices.get_mut(&device_id) {
            mem.serials.clear();
            mem.hardware_serials.clear();
            mem.manual = false;
        }
    });
    inner.rematch();
}

#[tauri::command(rename_all = "snake_case")]
pub async fn screen_start(state: State<'_, ScreenState>, device_id: String) -> Reply<()> {
    state.0.clone().start_mirror(&device_id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn screen_stop(state: State<'_, ScreenState>, device_id: String) -> Reply<()> {
    state.0.clone().stop_mirror(&device_id).await
}

/// Remembers the mode for the device and switches an open session (about a second).
#[tauri::command(rename_all = "snake_case")]
pub async fn screen_set_input_mode(state: State<'_, ScreenState>, device_id: String, mode: InputMode) -> Reply<Option<SwitchReport>> {
    state.0.clone().set_input_mode(&device_id, mode).await
}

/// Sound and screen-off; an open session restarts to apply them.
#[tauri::command(rename_all = "snake_case")]
pub async fn screen_set_options(state: State<'_, ScreenState>, device_id: String, audio: Option<bool>, turn_screen_off: Option<bool>) -> Reply<()> {
    state.0.clone().set_mirror_options(&device_id, audio, turn_screen_off).await
}

#[tauri::command(rename_all = "snake_case")]
pub fn screen_show_window(state: State<'_, ScreenState>, device_id: String) -> Reply<()> {
    state.0.show_window(&device_id)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn screen_worker_start(state: State<'_, ScreenState>, device_id: String) -> Reply<WorkerStart> {
    state.0.clone().start_worker(&device_id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn screen_worker_stop(state: State<'_, ScreenState>, device_id: String) -> Reply<()> {
    state.0.clone().stop_worker(&device_id).await
}

/// Reads the worker's status now: true running, false not running, null unknown.
#[tauri::command(rename_all = "snake_case")]
pub async fn screen_worker_check(state: State<'_, ScreenState>, device_id: String) -> Reply<Option<bool>> {
    Ok(state.0.clone().check_worker(&device_id).await)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn screen_wireless_check(state: State<'_, ScreenState>, device_id: String) -> Reply<WirelessView> {
    state.0.clone().check_wireless(&device_id).await
}

/// Grants the AxiHub app WRITE_SECURE_SETTINGS over adb, so it can switch wireless debugging
/// back on by itself. Changes a permission on the device; only on the user's request.
#[tauri::command(rename_all = "snake_case")]
pub async fn screen_wireless_grant(state: State<'_, ScreenState>, device_id: String) -> Reply<GrantOutcome> {
    state.0.clone().grant_wireless(&device_id).await
}

impl super::Inner {
    /// Matches again from the devices already known (after the user changed a match).
    pub(crate) fn rematch(&self) {
        {
            let paired = super::paired_devices(&self.app);
            let refs = super::paired_refs(&paired);
            let mut m = self.model.lock().unwrap();
            // `reachable` is left to the next look at adb, which then treats a newly matched
            // device as just connected (its worker is checked and offered).
            m.matches = logic::match_devices(&m.devices, &refs, &m.prefs.devices);
        }
        self.emit();
    }
}
