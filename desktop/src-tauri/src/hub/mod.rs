//! The app contract (docs/08-app-contract.md) on the Rust side: the shared core
//! (`axihub-core`) started inside the app, its commands exposed to the UI, and its
//! events forwarded to the window.
//!
//! - **State.** [`HubState`] sits in Tauri's managed state and holds the running `Hub`.
//! - **Start.** [`start`] is called from `setup` and starts the core on Tauri's async
//!   runtime. A failure is kept and returned by `get_self` (the UI's first call), which
//!   shows the "hub did not start" screen; "Try again" calls `get_self` again, and that
//!   tries to start the core again.
//! - **Commands.** One Tauri command per contract command, with the contract's name and
//!   argument names (`rename_all = "snake_case"`). Errors are the core's `CoreError`, which
//!   serialises as `{ kind, message }`.
//! - **Events.** Every `HubEvent` is emitted under the contract's event name with the
//!   payload alone. `paired_changed` also refreshes the tray menu.
//! - **Settings.** `start_at_login` is stored by the core and acted on here, through
//!   `autostart`. On start the real login item wins over the stored value.
//! - **Exit.** [`on_exit_requested`] closes the core gracefully before the process ends, so
//!   other devices see a proper close instead of waiting for a timeout.

use std::{
    sync::{
        atomic::{AtomicU8, Ordering},
        Mutex, RwLock,
    },
    time::Duration,
};

use axihub_core::{
    CoreError, DeviceType, Hub, HubConfig, HubEvent, NearbyDevice, PairedDevice, PairingOffer, PairingSession, PingResult, SelfInfo,
    Settings, SettingsPatch, SourceRef, StartOptions, StatusProvider, SystemStatusProvider,
};
use tauri::{AppHandle, Emitter, Manager, RunEvent, Runtime, State};
use tokio::sync::broadcast::error::RecvError;

use crate::{autostart, tray};

/// The core is wired in: `backend_available` returns this.
pub const CORE_WIRED: bool = true;

/// Event names pushed to the UI. Same names as the contract.
pub mod events {
    /// Payload: `PairedDevice[]`
    pub const PAIRED_CHANGED: &str = "paired_changed";
    /// Payload: `NearbyDevice[]`
    pub const NEARBY_CHANGED: &str = "nearby_changed";
    /// Payload: `PairingSession`
    pub const PAIRING_CHANGED: &str = "pairing_changed";
    /// Payload: `SelfInfo`
    pub const SELF_CHANGED: &str = "self_changed";
    /// Payload: `{ time, level, message }`
    pub const LOG: &str = "log";
    /// Payload: `{ from, content, apply }`
    pub const CLIPBOARD_RECEIVED: &str = "clipboard_received";
    /// Payload: `{ item, is_new, backfill, stored, present }`
    pub const NOTIFICATION_CHANGED: &str = "notification_changed";
    /// Payload: `{ source }`
    pub const NOTIFICATION_HISTORY_CHANGED: &str = "notification_history_changed";
    /// Payload: `Transfer`
    pub const TRANSFER_CHANGED: &str = "transfer_changed";
    /// Payload: `{ ids }`
    pub const TRANSFERS_CLEARED: &str = "transfers_cleared";
    /// Payload: `{ from, text }`
    pub const LINK_RECEIVED: &str = "link_received";
    /// Payload: `{ from }`
    pub const RING_REQUESTED: &str = "ring_requested";
    /// Payload: `{ from }`
    pub const RING_STOPPED: &str = "ring_stopped";
    /// Payload: `{ device_id, ringing }`
    pub const RING_STATE_CHANGED: &str = "ring_state_changed";
    // Phase 3 (docs/10-phase3-contract.md). The contract's names, except `screen_changed`: that name
    // is the Android screen feature's own event (`crate::screen`), so the core's screen sessions go to
    // the UI as `screen_session_changed`.
    /// Payload: `NetworkHealth`
    pub const NETWORK_HEALTH_CHANGED: &str = "network_health_changed";
    /// Payload: `ClipboardRecord`
    pub const CLIPBOARD_EXCHANGED: &str = "clipboard_exchanged";
    /// Payload: `{ source }`
    pub const REMOTE_NOTIFICATION_APPS_CHANGED: &str = "remote_notification_apps_changed";
    pub const PHONE_APPS_CHANGED: &str = "phone_apps_changed";
    /// Payload: `ActivityEntry`
    pub const ACTIVITY_ADDED: &str = "activity_added";
    /// Payload: `{ item, is_new, backfill, present }`
    pub const SMS_CHANGED: &str = "sms_changed";
    /// Payload: `{ source, ids }`
    pub const SMS_REMOVED: &str = "sms_removed";
    /// Payload: `{ source }`
    pub const SMS_HISTORY_CHANGED: &str = "sms_history_changed";
    /// Payload: `SmsSendRequest`
    pub const SMS_SEND_CHANGED: &str = "sms_send_changed";
    /// Payload: `{ source, calls, ring }`
    pub const CALLS_CHANGED: &str = "calls_changed";
    /// Payload: `{ source }`
    pub const CALL_HISTORY_CHANGED: &str = "call_history_changed";
    /// Payload: `MediaState`
    pub const MEDIA_CHANGED: &str = "media_changed";
    /// Payload: `ScreenSession` (the contract's `screen_changed`).
    pub const SCREEN_SESSION_CHANGED: &str = "screen_session_changed";
}

const PHASE_RUNNING: u8 = 0;
const PHASE_CLOSING: u8 = 1;
const PHASE_CLOSED: u8 = 2;

/// How long exit waits for the core to say goodbye to the other devices.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(6);

type Reply<T> = Result<T, CoreError>;

/// Tauri managed state: the running core, and where start-up and shutdown stand.
pub struct HubState {
    hub: RwLock<Option<Hub>>,
    /// Serialises start attempts (setup and a retry from the UI can overlap).
    start_lock: tokio::sync::Mutex<()>,
    last_start_error: Mutex<Option<CoreError>>,
    phase: AtomicU8,
}

impl HubState {
    pub fn new() -> Self {
        Self {
            hub: RwLock::new(None),
            start_lock: tokio::sync::Mutex::new(()),
            last_start_error: Mutex::new(None),
            phase: AtomicU8::new(PHASE_RUNNING),
        }
    }

    fn current(&self) -> Option<Hub> {
        self.hub.read().unwrap().clone()
    }
}

/// The running core, if there is one (for the shell's own features).
pub fn current<R: Runtime>(app: &AppHandle<R>) -> Option<Hub> {
    app.try_state::<HubState>()?.current()
}

/// The running core, or the reason there is none.
pub fn running(state: &State<'_, HubState>) -> Reply<Hub> {
    state.current().ok_or_else(|| {
        state.last_start_error.lock().unwrap().clone().unwrap_or(CoreError::Stopped)
    })
}

// ---------------------------------------------------------------- start

/// Registers the state and starts the core in the background. Called once from `setup`.
pub fn start(app: &AppHandle) {
    app.manage(HubState::new());
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // A failure is stored; the UI reads it through `get_self`.
        let _ = ensure_started(&app).await;
    });
}

/// Starts the core unless it is running. On failure the error is kept for `hub()`.
async fn ensure_started(app: &AppHandle) -> Reply<Hub> {
    let state = app.state::<HubState>();
    let _guard = state.start_lock.lock().await;
    if let Some(hub) = state.current() {
        return Ok(hub);
    }
    if state.phase.load(Ordering::SeqCst) != PHASE_RUNNING {
        return Err(CoreError::Stopped);
    }
    match start_core(app).await {
        Ok(hub) => {
            *state.last_start_error.lock().unwrap() = None;
            *state.hub.write().unwrap() = Some(hub.clone());
            on_started(app, &hub).await;
            Ok(hub)
        }
        Err(err) => {
            *state.last_start_error.lock().unwrap() = Some(err.clone());
            Err(err)
        }
    }
}

async fn start_core(app: &AppHandle) -> Reply<Hub> {
    let data_dir = data_dir(app)?;
    let mut config = HubConfig::new(data_dir.to_string_lossy().into_owned(), device_type());
    config.default_device_name = computer_name();
    config.app_version = app.package_info().version.to_string();
    // The desktop is a notification sink only (it has no listener for its own).
    config.notification_source = false;
    config.default_receive_dir = crate::platform::files::default_receive_dir(app).to_string_lossy().into_owned();
    // Phase 3: what plays here is reported (`crate::phase3::media`), other devices' screens can be
    // viewed here, and the hello names this computer's maker and model. SMS and calls are the phone's.
    // The built-in status provider leaves the Wi-Fi name out: on Windows 11 reading it needs location
    // access, which AxiHub does not ask for (contract 10, "Device model, Wi-Fi name").
    config.media_source = true;
    config.screen_sink = true;
    config.model = crate::phase3::system::model();
    Hub::start(config, StartOptions::default()).await
}

/// `%APPDATA%\AxiHub` on Windows, `~/.local/share/axihub` on Linux. The environment variable
/// `AXIHUB_DATA_DIR` overrides it, so a test copy can run with its own identity.
fn data_dir(app: &AppHandle) -> Reply<std::path::PathBuf> {
    if let Ok(dir) = std::env::var("AXIHUB_DATA_DIR") {
        if !dir.trim().is_empty() {
            return Ok(std::path::PathBuf::from(dir.trim()));
        }
    }
    let base = app
        .path()
        .data_dir()
        .map_err(|e| CoreError::Storage(format!("Could not find the application data folder: {e}")))?;
    Ok(base.join(if cfg!(windows) { "AxiHub" } else { "axihub" }))
}

/// A laptop when the computer has a battery (the core's own status provider says so), else a desktop.
fn device_type() -> DeviceType {
    if SystemStatusProvider.current_status().battery_percent.is_some() {
        DeviceType::Laptop
    } else {
        DeviceType::Desktop
    }
}

/// The computer's name, for the device name on first run. Asks the operating system first: the
/// environment variables the core falls back to are not always set (a service, a stripped environment).
fn computer_name() -> String {
    if let Some(name) = gethostname::gethostname().to_str().map(str::trim) {
        if !name.is_empty() {
            return name.to_string();
        }
    }
    for var in ["COMPUTERNAME", "HOSTNAME"] {
        if let Ok(v) = std::env::var(var) {
            if !v.trim().is_empty() {
                return v.trim().to_string();
            }
        }
    }
    std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()).unwrap_or_default()
}

/// After the core is up: make the stored `start_at_login` match the real login item, show the
/// paired devices in the tray, and start forwarding events.
async fn on_started(app: &AppHandle, hub: &Hub) {
    // Subscribe before anything else can change state.
    let rx = hub.subscribe();

    match autostart::query(app) {
        Ok(actual) if hub.get_settings().start_at_login != actual => {
            let patch = SettingsPatch { start_at_login: Some(actual), ..Default::default() };
            let _ = hub.update_settings(patch).await;
        }
        Ok(_) => {}
        Err(message) => {
            // Leave the stored value alone: not knowing is not the same as "off".
            eprintln!("axihub: {message}");
        }
    }

    let mut shown = Vec::new();
    refresh_tray(app, &hub.list_paired(), &mut shown);
    forward_events(app.clone(), hub.clone(), rx, shown);
    crate::phase2::on_core_started(app);
    crate::phase3::on_core_started(app, hub);
}

// ---------------------------------------------------------------- events

fn forward_events(app: AppHandle, hub: Hub, mut rx: tokio::sync::broadcast::Receiver<HubEvent>, mut tray_shown: Vec<tray::DeviceLine>) {
    tauri::async_runtime::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(event) => forward(&app, &hub, event, &mut tray_shown),
                Err(RecvError::Lagged(_)) => {
                    // Events were lost; every event carries a full value, so send fresh ones.
                    forward(&app, &hub, HubEvent::SelfChanged(hub.get_self()), &mut tray_shown);
                    let paired = hub.list_paired();
                    forward(&app, &hub, HubEvent::PairedChanged(paired.clone()), &mut tray_shown);
                    forward(&app, &hub, HubEvent::NearbyChanged(hub.list_nearby()), &mut tray_shown);
                    refresh_phase2(&app, &hub, &paired, &mut tray_shown);
                }
                Err(RecvError::Closed) => break,
            }
        }
    });
}

fn forward(app: &AppHandle, hub: &Hub, event: HubEvent, tray_shown: &mut Vec<tray::DeviceLine>) {
    use crate::phase2;
    // Failing to emit means there is no window to tell; the core carries on.
    match event {
        HubEvent::PairedChanged(list) => {
            refresh_tray(app, &list, tray_shown);
            let _ = app.emit(events::PAIRED_CHANGED, &list);
            crate::screen::on_paired_changed(app);
        }
        HubEvent::NearbyChanged(list) => {
            let _ = app.emit(events::NEARBY_CHANGED, &list);
        }
        HubEvent::PairingChanged(session) => {
            let _ = app.emit(events::PAIRING_CHANGED, &session);
        }
        HubEvent::SelfChanged(info) => {
            let _ = app.emit(events::SELF_CHANGED, &visible_self(info));
        }
        HubEvent::Log(entry) => {
            let _ = app.emit(events::LOG, &entry);
        }
        // Phase 2. Each is emitted under its contract name; the five with a platform half also run it.
        HubEvent::ClipboardReceived(ev) => {
            if let Err(e) = phase2::on_clipboard_received(app, &ev) {
                phase2::report(app, "clipboard", format!("could not apply received content: {e}"));
            }
            let _ = app.emit(events::CLIPBOARD_RECEIVED, &ev);
        }
        HubEvent::NotificationChanged(mut ev) => {
            // The phone's messaging app and dialler announce what Messages and Calls already show (a text's
            // own toast, the call window): not presented a second time.
            if ev.present && hub.get_phone_apps(&ev.item.source).is_ok_and(|apps| shown_by_papers(&apps, &ev.item.app_id)) {
                ev.present = false;
            }
            // The core fetched the icon before this event (up to 3 s), so the path is there when it can be.
            let icon = ev.item.icon.as_deref().and_then(|hash| hub.get_notification_icon(hash).ok().flatten()).map(std::path::PathBuf::from);
            if let Err(e) = phase2::on_notification_changed(app, &ev, icon) {
                phase2::report(app, "notifications", format!("could not present a notification: {e}"));
            }
            let _ = app.emit(events::NOTIFICATION_CHANGED, &ev);
        }
        HubEvent::NotificationHistoryChanged(ev) => {
            let _ = app.emit(events::NOTIFICATION_HISTORY_CHANGED, &ev);
        }
        HubEvent::TransferChanged(transfer) => {
            let _ = app.emit(events::TRANSFER_CHANGED, &transfer);
        }
        HubEvent::TransfersCleared(ev) => {
            let _ = app.emit(events::TRANSFERS_CLEARED, &ev);
        }
        HubEvent::LinkReceived(ev) => {
            phase2::on_link_received(app, &ev, hub.get_file_settings().open_links);
            let _ = app.emit(events::LINK_RECEIVED, &ev);
        }
        HubEvent::RingRequested(ev) => {
            if let Err(e) = phase2::on_ring_requested(app, &ev) {
                phase2::report(app, "ring", format!("could not play the ring sound: {e}"));
            }
            let _ = app.emit(events::RING_REQUESTED, &ev);
        }
        HubEvent::RingStopped(ev) => {
            phase2::on_ring_stopped(app, Some(&ev));
            let _ = app.emit(events::RING_STOPPED, &ev);
        }
        HubEvent::RingStateChanged(ev) => {
            let _ = app.emit(events::RING_STATE_CHANGED, &ev);
        }
        // This computer is not a notification source (`notification_source` is false), so the core
        // never sends these; there is no notification of its own to act on.
        HubEvent::NotificationActionRequested(_) | HubEvent::NotificationDismissRequested(_) => {}
        // Phase 3. Emitted under the contract's names; those with a platform half run it too.
        HubEvent::NetworkHealthChanged(health) => {
            let _ = app.emit(events::NETWORK_HEALTH_CHANGED, &health);
        }
        HubEvent::ClipboardExchanged(record) => {
            let _ = app.emit(events::CLIPBOARD_EXCHANGED, &record);
        }
        HubEvent::RemoteNotificationAppsChanged(ev) => {
            let _ = app.emit(events::REMOTE_NOTIFICATION_APPS_CHANGED, &ev);
        }
        HubEvent::PhoneAppsChanged(ev) => {
            let _ = app.emit(events::PHONE_APPS_CHANGED, &ev);
        }
        HubEvent::ActivityAdded(entry) => {
            let _ = app.emit(events::ACTIVITY_ADDED, &entry);
        }
        HubEvent::SmsChanged(ev) => {
            crate::phase3::on_sms_changed(app, hub, &ev);
            let _ = app.emit(events::SMS_CHANGED, &ev);
        }
        HubEvent::SmsRemoved(ev) => {
            let _ = app.emit(events::SMS_REMOVED, &ev);
        }
        HubEvent::SmsHistoryChanged(ev) => {
            let _ = app.emit(events::SMS_HISTORY_CHANGED, &ev);
        }
        HubEvent::SmsSendChanged(request) => {
            let _ = app.emit(events::SMS_SEND_CHANGED, &request);
        }
        HubEvent::CallsChanged(ev) => {
            crate::phase3::calls::on_calls_changed(app, &ev);
            let _ = app.emit(events::CALLS_CHANGED, &ev);
        }
        HubEvent::CallHistoryChanged(ev) => {
            let _ = app.emit(events::CALL_HISTORY_CHANGED, &ev);
        }
        HubEvent::MediaChanged(state) => {
            let _ = app.emit(events::MEDIA_CHANGED, &state);
        }
        // This computer is a media source: the core asks for a picture, a command or a volume.
        HubEvent::MediaArtRequested(ev) => crate::phase3::media::on_art_requested(app, &ev.art_key),
        HubEvent::MediaCommandRequested(ev) => crate::phase3::media::on_command(app, &ev),
        HubEvent::MediaVolumeRequested(ev) => crate::phase3::media::on_volume(app, ev.level),
        HubEvent::ScreenChanged(session) => {
            crate::screen::basic::on_session_changed(app, &session);
            let _ = app.emit(events::SCREEN_SESSION_CHANGED, &session);
        }
        // This computer is not an SMS, calls or screen source (`sms_source`, `calls_source` and
        // `screen_source` are false), so the core never sends these.
        HubEvent::SmsSendRequested(_)
        | HubEvent::SmsMarkReadRequested(_)
        | HubEvent::CallActionRequested(_)
        | HubEvent::DialRequested(_)
        | HubEvent::ScreenStartRequested(_)
        | HubEvent::ScreenStopped(_) => {}
    }
}

/// Whether a phone notification's app is the messaging app or dialler whose texts and calls Messages
/// and Calls show (the core leaves an id out while that feature is off for the phone).
fn shown_by_papers(apps: &axihub_core::PhoneApps, app_id: &str) -> bool {
    [&apps.messaging_app_id, &apps.dialer_app_id].into_iter().flatten().any(|id| id == app_id)
}

/// After events were lost: tell the UI to reload what it holds for phase 2. Transfers are sent as
/// they are now; every device's stored history is reported as changed (its views reload, and so do
/// the active lists). What cannot be recovered is a clipboard item, a link or a ring request that
/// was in the lost events.
fn refresh_phase2(app: &AppHandle, hub: &Hub, paired: &[PairedDevice], tray_shown: &mut Vec<tray::DeviceLine>) {
    if !crate::phase2::CORE_PHASE2 {
        return;
    }
    for transfer in hub.list_transfers() {
        forward(app, hub, HubEvent::TransferChanged(transfer), tray_shown);
    }
    for device in paired {
        forward(app, hub, HubEvent::NotificationHistoryChanged(SourceRef { source: device.id.clone() }), tray_shown);
        // Phase 3: views of stored messages and call history reload; calls and media are sent as they are.
        let _ = app.emit(events::SMS_HISTORY_CHANGED, &SourceRef { source: device.id.clone() });
        let _ = app.emit(events::CALL_HISTORY_CHANGED, &SourceRef { source: device.id.clone() });
        let _ = app.emit(events::PHONE_APPS_CHANGED, &SourceRef { source: device.id.clone() });
        if let Ok(calls) = hub.list_calls(Some(&device.id)) {
            let _ = app.emit(events::CALLS_CHANGED, &axihub_core::CallsChanged { source: device.id.clone(), calls, ring: false });
        }
    }
    for state in hub.list_media() {
        let _ = app.emit(events::MEDIA_CHANGED, &state);
    }
    let _ = app.emit(events::NETWORK_HEALTH_CHANGED, &hub.get_network_health());
}

/// This device as the UI should see it. Until the phase 2 wiring is done (`phase2::CORE_PHASE2`),
/// a core that already offers phase 2 capabilities is shown without them: this shell cannot carry
/// them out yet, so the UI must treat them as not available rather than call commands that fail.
fn visible_self(mut info: SelfInfo) -> SelfInfo {
    if !crate::phase2::CORE_PHASE2 {
        info.capabilities.retain(|c| !crate::phase2::CAPABILITIES.contains(&c.id.as_str()));
    }
    info
}

/// One tray line per paired device, e.g. "Online · 64%". Rebuilds the menu only when a line changed.
fn refresh_tray<R: Runtime>(app: &AppHandle<R>, devices: &[PairedDevice], shown: &mut Vec<tray::DeviceLine>) {
    let lines: Vec<tray::DeviceLine> = devices
        .iter()
        .map(|d| tray::DeviceLine { id: d.id.clone(), name: d.name.clone(), detail: tray_detail(d) })
        .collect();
    if lines == *shown {
        return;
    }
    if tray::set_device_lines(app, &lines).is_ok() {
        *shown = lines;
    }
}

fn tray_detail(d: &PairedDevice) -> String {
    use axihub_core::ConnectionState::*;
    let state = match d.state {
        Online => "Online",
        Connecting => "Connecting",
        Offline => "Offline",
    };
    match d.status.as_ref().and_then(|s| s.battery_percent.map(|p| (p, s.charging))) {
        Some((percent, Some(true))) => format!("{state} · {percent}% charging"),
        Some((percent, _)) => format!("{state} · {percent}%"),
        None => state.to_string(),
    }
}

// ---------------------------------------------------------------- exit

/// Called for every `RunEvent`. When the process is asked to exit with a code (Quit, an update,
/// the OS), it first closes the core and then exits again with the same code.
pub fn on_exit_requested(app: &AppHandle, event: &RunEvent) {
    let RunEvent::ExitRequested { api, code, .. } = event else { return };
    // Exit is requested when the last window goes away; the tray keeps the app alive.
    // An explicit exit (from Quit) carries a code and is allowed through, once the core is closed.
    let Some(code) = *code else {
        api.prevent_exit();
        return;
    };
    let Some(state) = app.try_state::<HubState>() else { return };
    match state.phase.load(Ordering::SeqCst) {
        PHASE_CLOSED => {}
        PHASE_CLOSING => api.prevent_exit(),
        _ => {
            api.prevent_exit();
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                shutdown(&app).await;
                app.exit(code);
            });
        }
    }
}

/// Closes every connection gracefully, then the endpoint. Gives up after a few seconds. At the
/// same time the Screen feature closes its mirror sessions and the adb server it started.
async fn shutdown(app: &AppHandle) {
    let state = app.state::<HubState>();
    state.phase.store(PHASE_CLOSING, Ordering::SeqCst);
    let core = async {
        // A start in progress finishes first (it holds the lock), so its hub is closed too.
        let _guard = state.start_lock.lock().await;
        if let Some(hub) = state.current() {
            let _ = tokio::time::timeout(SHUTDOWN_TIMEOUT, hub.shutdown()).await;
        }
    };
    let screen = tokio::time::timeout(SHUTDOWN_TIMEOUT, crate::screen::shutdown(app));
    let _ = tokio::join!(core, screen);
    state.phase.store(PHASE_CLOSED, Ordering::SeqCst);
}

// ---------------------------------------------------------------- commands
// Names, arguments and results are the contract's. Errors are `CoreError`: `{ kind, message }`.

/// Also the retry for a failed start: if the core is not running, tries to start it.
#[tauri::command(rename_all = "snake_case")]
pub async fn get_self(app: AppHandle) -> Reply<SelfInfo> {
    Ok(visible_self(ensure_started(&app).await?.get_self()))
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_paired(state: State<'_, HubState>) -> Reply<Vec<PairedDevice>> {
    Ok(running(&state)?.list_paired())
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_nearby(state: State<'_, HubState>) -> Reply<Vec<NearbyDevice>> {
    Ok(running(&state)?.list_nearby())
}

/// Incoming confirmation-code requests are considered only while this is true.
#[tauri::command(rename_all = "snake_case")]
pub fn set_pairing_open(state: State<'_, HubState>, open: bool) -> Reply<()> {
    running(&state)?.set_pairing_open(open);
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn get_pairing_open(state: State<'_, HubState>) -> Reply<bool> {
    Ok(running(&state)?.get_pairing_open())
}

/// Pairing by confirmation code. Returns at once, in stage `connecting`.
#[tauri::command(rename_all = "snake_case")]
pub async fn pair_with_nearby(state: State<'_, HubState>, device_id: String) -> Reply<PairingSession> {
    running(&state)?.pair_with_nearby(&device_id).await
}

/// Valid for two minutes, single use.
#[tauri::command(rename_all = "snake_case")]
pub fn create_pairing_offer(state: State<'_, HubState>) -> Reply<PairingOffer> {
    running(&state)?.create_pairing_offer()
}

#[tauri::command(rename_all = "snake_case")]
pub fn cancel_pairing_offer(state: State<'_, HubState>) -> Reply<()> {
    running(&state)?.cancel_pairing_offer();
    Ok(())
}

/// From a scanned or pasted token. Returns at once. A bad or expired token is `invalid_argument`.
#[tauri::command(rename_all = "snake_case")]
pub async fn accept_pairing_token(state: State<'_, HubState>, token: String) -> Reply<PairingSession> {
    running(&state)?.accept_pairing_token(&token).await
}

/// The user's answer to a session in stage `awaiting_confirmation`.
#[tauri::command(rename_all = "snake_case")]
pub fn confirm_pairing(state: State<'_, HubState>, session_id: String, accept: bool) -> Reply<()> {
    running(&state)?.confirm_pairing(&session_id, accept)
}

/// Stops a running pairing session; it ends as `cancelled`.
#[tauri::command(rename_all = "snake_case")]
pub fn cancel_pairing(state: State<'_, HubState>, session_id: String) -> Reply<()> {
    running(&state)?.cancel_pairing(&session_id)
}

/// Sessions that have not ended, oldest first, for a UI that reloads.
#[tauri::command(rename_all = "snake_case")]
pub fn list_pairing_sessions(state: State<'_, HubState>) -> Reply<Vec<PairingSession>> {
    Ok(running(&state)?.list_pairing_sessions())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn unpair(state: State<'_, HubState>, device_id: String) -> Reply<()> {
    running(&state)?.unpair(&device_id).await
}

#[tauri::command(rename_all = "snake_case")]
pub fn set_capability_enabled(state: State<'_, HubState>, device_id: String, capability_id: String, enabled: bool) -> Reply<()> {
    running(&state)?.set_capability_enabled(&device_id, &capability_id, enabled)
}

/// Connects first if needed (can take up to about 30 seconds).
#[tauri::command(rename_all = "snake_case")]
pub async fn ping(state: State<'_, HubState>, device_id: String) -> Reply<PingResult> {
    running(&state)?.ping(&device_id).await
}

#[tauri::command(rename_all = "snake_case")]
pub fn get_settings(state: State<'_, HubState>) -> Reply<Settings> {
    Ok(running(&state)?.get_settings())
}

/// `patch: Partial<Settings>`. A change to `start_at_login` is also applied to the system's
/// login items; if that fails nothing is changed and the error is returned.
#[tauri::command(rename_all = "snake_case")]
pub async fn update_settings(app: AppHandle, state: State<'_, HubState>, patch: SettingsPatch) -> Reply<Settings> {
    let hub = running(&state)?;
    let before = hub.get_settings().start_at_login;
    let autostart_changed = match patch.start_at_login {
        Some(want) => {
            autostart::apply(&app, want).map_err(CoreError::Failed)?;
            want != before
        }
        None => false,
    };
    match hub.update_settings(patch).await {
        Ok(settings) => Ok(settings),
        Err(err) => {
            // Keep the login item and the stored setting in step.
            if autostart_changed {
                let _ = autostart::apply(&app, before);
            }
            Err(err)
        }
    }
}

/// Path of the written log file.
#[tauri::command(rename_all = "snake_case")]
pub fn export_logs(state: State<'_, HubState>) -> Reply<String> {
    running(&state)?.export_logs()
}

/// The buffered log, oldest first; `max` 0 means all. For a log view opened after start.
#[tauri::command(rename_all = "snake_case")]
pub fn recent_logs(state: State<'_, HubState>, max: usize) -> Reply<Vec<axihub_core::LogEntry>> {
    Ok(running(&state)?.recent_logs(max))
}

#[cfg(test)]
mod tests {
    use super::shown_by_papers;
    use axihub_core::PhoneApps;

    #[test]
    fn only_the_named_messaging_app_and_dialler_are_shown_by_papers() {
        let apps = PhoneApps { messaging_app_id: Some("com.example.messages".into()), dialer_app_id: None };
        assert!(shown_by_papers(&apps, "com.example.messages"));
        assert!(!shown_by_papers(&apps, "com.example.dialer"));
        assert!(!shown_by_papers(&PhoneApps::default(), "com.example.messages"));
    }
}
