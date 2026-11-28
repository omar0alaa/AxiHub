//! Phase 2 (docs/09-phase2-contract.md) in the desktop shell: clipboard, notification sync,
//! files and links, ring.
//!
//! The shell does the platform half and the core does the rest:
//!
//! - **Commands** ([`commands`]): every phase 2 contract command the UI calls is a Tauri command
//!   with the contract's name and arguments, mapped to the core method of the same name.
//! - **Calls into the core from OS threads** (the clipboard listener, toast activation) go through
//!   [`seam::CoreSeam`]; [`seam::HubSeam`] is the implementation over the running core.
//! - **Core events** are handled by [`on_clipboard_received`], [`on_notification_changed`],
//!   [`on_link_received`], [`on_ring_requested`] and [`on_ring_stopped`]: the platform half of
//!   each event (write the clipboard, show or withdraw a system notification, open a link, play or
//!   stop the sound). `hub::forward` calls them next to emitting the event to the UI.
//!   `transfer_changed`, `notification_history_changed` and `ring_state_changed` are UI-only.
//! - **The local clipboard** feeds the core through [`start_clipboard_sync`], started when the
//!   core is up ([`on_core_started`], gated by [`CORE_PHASE2`]).
//!
//! The developer panel (`crate::dev`, debug builds) drives these same functions with test data,
//! so each platform piece can be checked without a device.

pub mod commands;
pub mod seam;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use axihub_core::{ClipboardContent, ClipboardKind, ClipboardReceived, DeviceRef, LinkReceived, NotificationChanged, NotificationState};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::platform::{
    clipboard::{self, ClipboardChange, ClipboardWatcher, LocalContent},
    link,
    notify::{self, AppIdentity, NotificationSink, Presented, PresentedAction, SinkEvent},
    ring::RingPlayer,
};
use seam::{CoreSeam, HubSeam};

/// Whether phase 2 is switched on in this shell: it starts the clipboard listener when the core is
/// up and stops hiding the phase 2 capabilities (`hub::visible_self`) from the UI.
pub const CORE_PHASE2: bool = true;

/// The capability IDs phase 2 adds (contract). Hidden from the UI while [`CORE_PHASE2`] is off.
pub const CAPABILITIES: [&str; 5] = ["clipboard", "notifications", "files", "link", "ring"];

/// Events the shell itself sends to the UI (the core's phase 2 events keep the contract's names).
pub mod events {
    /// Payload: `{ device_id, tab }`. A presented notification was clicked: open that device.
    pub const SHELL_OPEN_DEVICE: &str = "shell_open_device";
    /// Payload: [`super::DevEvent`]. Debug builds only: what the platform pieces did.
    pub const DEV_PLATFORM_EVENT: &str = "dev_platform_event";
}

/// What a presented system notification stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    /// A synced notification: replies, actions and dismissal go back to the core.
    Notification { source: String, key: String },
    /// A received link or text the window was not showing: "Open" opens it.
    Link { from: String, text: String },
}

/// Tauri managed state for phase 2.
pub struct Phase2 {
    seam: Arc<dyn CoreSeam>,
    watcher: Mutex<Option<ClipboardWatcher>>,
    sink: Mutex<Option<Arc<dyn NotificationSink>>>,
    /// Presentation id to what it stands for, for what the user does with it.
    presented: Arc<Mutex<HashMap<String, Target>>>,
    pub ring: RingPlayer,
    /// The paths of the last files dropped on the window (developer panel).
    pub last_drop: Mutex<Vec<String>>,
}

impl Phase2 {
    pub fn new(seam: Arc<dyn CoreSeam>) -> Self {
        Self {
            seam,
            watcher: Mutex::new(None),
            sink: Mutex::new(None),
            presented: Arc::new(Mutex::new(HashMap::new())),
            ring: RingPlayer::default(),
            last_drop: Mutex::new(Vec::new()),
        }
    }
}

/// Registers the state. Called once from `setup`, before the core starts.
pub fn init(app: &AppHandle) {
    app.manage(Phase2::new(Arc::new(HubSeam::new(app.clone()))));
}

/// The core is up: start listening to the local clipboard.
pub fn on_core_started(app: &AppHandle) {
    if CORE_PHASE2 {
        if let Err(e) = start_clipboard_sync(app) {
            report(app, "clipboard", format!("could not listen to the clipboard: {e}"));
        }
    }
}

// ---------------------------------------------------------------- developer events

#[derive(Debug, Clone, Serialize)]
pub struct DevEvent {
    pub piece: &'static str,
    pub message: String,
    pub time: i64,
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Reports what a platform piece did: to the developer panel in debug builds, and to stderr.
pub fn report<R: Runtime>(app: &AppHandle<R>, piece: &'static str, message: impl Into<String>) {
    let message = message.into();
    eprintln!("axihub: {piece}: {message}");
    if cfg!(debug_assertions) {
        let _ = app.emit(events::DEV_PLATFORM_EVENT, DevEvent { piece, message, time: now_ms() });
    }
}

// ---------------------------------------------------------------- clipboard

/// Starts listening to the local clipboard and handing changes to the core.
pub fn start_clipboard_sync(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<Phase2>();
    let mut slot = state.watcher.lock().unwrap();
    if slot.is_some() {
        return Ok(());
    }
    let handle = app.clone();
    let watcher = ClipboardWatcher::start(Box::new(move |change| on_local_clipboard(&handle, change))).map_err(|e| e.to_string())?;
    *slot = Some(watcher);
    report(app, "clipboard", "listening to the clipboard");
    Ok(())
}

pub fn stop_clipboard_sync(app: &AppHandle) {
    let state = app.state::<Phase2>();
    let watcher = state.watcher.lock().unwrap().take();
    if let Some(w) = watcher {
        w.stop();
        report(app, "clipboard", "stopped listening to the clipboard");
    }
}

pub fn clipboard_sync_running(app: &AppHandle) -> bool {
    app.state::<Phase2>().watcher.lock().unwrap().is_some()
}

fn on_local_clipboard(app: &AppHandle, change: ClipboardChange) {
    let state = app.state::<Phase2>();
    if change.sensitive {
        // The shell did not read it; the core forgets what it held, so a later "send" cannot send stale content.
        report(app, "clipboard", "local change marked private by its source: not read, not sent");
        if let Err(e) = state.seam.clipboard_local_changed(None, true) {
            report(app, "clipboard", format!("core: {e}"));
        }
        return;
    }
    let Some(content) = change.content else {
        let why = change.skipped.unwrap_or_else(|| format!("nothing to sync (formats: {})", change.formats.join(", ")));
        report(app, "clipboard", format!("local change skipped: {why}"));
        return;
    };
    report(app, "clipboard", format!("local change: {}", content.summary()));
    if let Err(e) = hand_to_core(app, &content) {
        report(app, "clipboard", format!("core: {e}"));
    }
}

/// Gives local content to the core (`clipboard_local_changed`). An image goes through a PNG file in
/// the app's cache, which the core copies at once and which is deleted again here.
pub fn hand_to_core(app: &AppHandle, content: &LocalContent) -> Result<(), String> {
    let state = app.state::<Phase2>();
    let origin = state.seam.self_id().unwrap_or_default();
    let contract = to_contract_content(app, content, origin)?;
    let result = state.seam.clipboard_local_changed(Some(contract.clone()), false).map_err(|e| e.to_string());
    if let Some(path) = &contract.data_path {
        let _ = std::fs::remove_file(path);
    }
    result
}

/// The contract's `ClipboardContent` for local content. Images are written to the app's cache as
/// PNG, because the contract hands images over as a file (`data_path`).
pub fn to_contract_content<R: Runtime>(app: &AppHandle<R>, content: &LocalContent, origin: String) -> Result<ClipboardContent, String> {
    let (text, data_path) = match content {
        LocalContent::Text(t) => (Some(t.clone()), None),
        LocalContent::Image { png, .. } => {
            let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("clipboard");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let path = dir.join(format!("{:016x}.png", content.hash()));
            std::fs::write(&path, png).map_err(|e| e.to_string())?;
            (None, Some(path.to_string_lossy().into_owned()))
        }
    };
    Ok(ClipboardContent {
        kind: if content.kind() == "text" { ClipboardKind::Text } else { ClipboardKind::Image },
        mime: content.mime().to_string(),
        text,
        data_path,
        size: content.size() as u64,
        origin,
        time: now_ms() as u64,
    })
}

/// The platform half of `clipboard_received`: put the content on the local clipboard when `apply`
/// is set, marked so the listener does not send it back.
pub fn on_clipboard_received<R: Runtime>(app: &AppHandle<R>, ev: &ClipboardReceived) -> Result<(), String> {
    if !ev.apply {
        return Ok(());
    }
    let local = match ev.content.kind {
        ClipboardKind::Text => LocalContent::Text(ev.content.text.clone().unwrap_or_default()),
        ClipboardKind::Image => {
            let path = ev.content.data_path.as_deref().ok_or("an image without a file")?;
            let png = std::fs::read(path).map_err(|e| format!("could not read {path}: {e}"))?;
            let (width, height) = clipboard::dib::png_dimensions(&png).ok_or("the received image is not a PNG")?;
            LocalContent::Image { png, width, height }
        }
    };
    clipboard::write(&local).map_err(|e| e.to_string())?;
    report(app, "clipboard", format!("applied received content: {}", local.summary()));
    Ok(())
}

// ---------------------------------------------------------------- notifications

/// The system notification sink, created on first use. What the user does with a notification
/// comes back here and goes to the core through the seam.
fn sink(app: &AppHandle) -> Result<Arc<dyn NotificationSink>, String> {
    let state = app.state::<Phase2>();
    let mut slot = state.sink.lock().unwrap();
    if let Some(s) = slot.as_ref() {
        return Ok(s.clone());
    }
    let identity = AppIdentity {
        app_id: app.config().identifier.clone(),
        display_name: app.package_info().name.clone(),
        icon_png: notification_icon(app),
    };
    let handle = app.clone();
    let presented = state.presented.clone();
    let seam = state.seam.clone();
    let created = notify::system_sink(
        identity,
        Arc::new(move |event| {
            let target = |id: &str| presented.lock().unwrap().get(id).cloned();
            match event {
                SinkEvent::Opened { id } => {
                    report(&handle, "notifications", format!("opened {id}"));
                    crate::window::show_main(&handle);
                    let (device, tab) = match target(&id) {
                        Some(Target::Notification { source, .. }) => (Some(source), "notifications"),
                        Some(Target::Link { from, .. }) => (Some(from), "files"),
                        None => (None, ""),
                    };
                    if let Some(device_id) = device {
                        let _ = handle.emit(events::SHELL_OPEN_DEVICE, serde_json::json!({ "device_id": device_id, "tab": tab }));
                    }
                }
                SinkEvent::Action { id, action_id, text } => {
                    report(&handle, "notifications", format!("action \"{action_id}\" on {id}{}", text.as_deref().map(|t| format!(" with reply \"{t}\"")).unwrap_or_default()));
                    match target(&id) {
                        Some(Target::Notification { source, key }) => {
                            if let Err(e) = seam.notification_action(&source, &key, &action_id, text) {
                                report(&handle, "notifications", format!("core: {e}"));
                            }
                        }
                        Some(Target::Link { text, .. }) => {
                            if let Err(e) = open_url(&handle, &text) {
                                report(&handle, "link", e);
                            }
                        }
                        None => {}
                    }
                }
                SinkEvent::Dismissed { id } => {
                    report(&handle, "notifications", format!("dismissed {id}"));
                    match presented.lock().unwrap().remove(&id) {
                        Some(Target::Notification { source, key }) => {
                            if let Err(e) = seam.notification_dismiss(&source, &key) {
                                report(&handle, "notifications", format!("core: {e}"));
                            }
                        }
                        Some(Target::Link { .. }) | None => {}
                    }
                }
            }
        }),
    )
    .map_err(|e| e.to_string())?;
    *slot = Some(created.clone());
    Ok(created)
}

/// The app icon as a PNG file in the cache, for the notification header.
fn notification_icon(app: &AppHandle) -> Option<PathBuf> {
    let path = app.path().app_cache_dir().ok()?.join("notification-icon.png");
    if !path.exists() {
        std::fs::create_dir_all(path.parent()?).ok()?;
        std::fs::write(&path, include_bytes!("../../icons/128x128.png")).ok()?;
    }
    Some(path)
}

/// The platform half of `notification_changed`: present it when the core says to (`present`);
/// withdraw the presentation when the notification was dismissed (here or on its device).
/// `icon_path` is what `get_notification_icon(item.icon)` returned, if anything.
pub fn on_notification_changed(app: &AppHandle, ev: &NotificationChanged, icon_path: Option<PathBuf>) -> Result<(), String> {
    let state = app.state::<Phase2>();
    let device_name = state.seam.device_name(&ev.item.source).unwrap_or_else(|| "another device".into());
    present(app, ev, &device_name, icon_path)
}

/// Shared by [`on_notification_changed`] and the developer panel.
pub fn present(app: &AppHandle, ev: &NotificationChanged, device_name: &str, icon_path: Option<PathBuf>) -> Result<(), String> {
    let state = app.state::<Phase2>();
    let item = &ev.item;
    let id = notify::presentation_id(&item.source, &item.key);
    if item.state == NotificationState::Dismissed {
        let was_shown = state.presented.lock().unwrap().remove(&id).is_some();
        if was_shown {
            sink(app)?.withdraw(&id).map_err(|e| e.to_string())?;
            report(app, "notifications", format!("withdrew {id}: dismissed elsewhere"));
        }
        return Ok(());
    }
    if !ev.present {
        return Ok(());
    }
    let presented = Presented {
        id: id.clone(),
        title: item.title.clone(),
        text: item.text.clone(),
        app_name: item.app_name.clone(),
        device_name: device_name.to_string(),
        actions: item.actions.iter().map(|a| PresentedAction { id: a.id.clone(), label: a.label.clone(), input: a.input }).collect(),
        icon_path,
        dismiss: true,
    };
    sink(app)?.show(&presented).map_err(|e| e.to_string())?;
    state.presented.lock().unwrap().insert(id.clone(), Target::Notification { source: item.source.clone(), key: item.key.clone() });
    report(app, "notifications", format!("showed {id}: \"{}\" from {device_name}", item.title));
    Ok(())
}

// ---------------------------------------------------------------- links

/// Opens a web link in the default browser. Anything that is not an `http(s)` link is refused.
pub fn open_url(app: &AppHandle, text: &str) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let url = link::web_url(text).ok_or("Only web links (http or https) are opened.")?;
    app.opener().open_url(&url, None::<&str>).map_err(|e| format!("could not open the browser: {e}"))?;
    report(app, "link", format!("opened {url}"));
    Ok(())
}

/// The platform half of `link_received`, whatever the window is doing: with `open_links` on
/// (stored by the core, so it holds with the window hidden) a web link is opened at once; without,
/// or for text that is not a web link, a system notification offers it while the window is not in
/// front. The UI records every link itself, from the same event.
pub fn on_link_received(app: &AppHandle, ev: &LinkReceived, open_links: bool) {
    let is_web = link::web_url(&ev.text).is_some();
    if open_links && is_web {
        if let Err(e) = open_url(app, &ev.text) {
            report(app, "link", format!("could not open the link: {e}"));
        }
        return;
    }
    if crate::window::is_in_front(app) {
        return;
    }
    let state = app.state::<Phase2>();
    let device_name = state.seam.device_name(&ev.from).unwrap_or_else(|| "another device".into());
    let id = notify::presentation_id(&ev.from, &format!("link:{}", now_ms()));
    let presented = Presented {
        id: id.clone(),
        title: if is_web { format!("Link from {device_name}") } else { format!("Text from {device_name}") },
        text: ev.text.chars().take(300).collect(),
        app_name: "AxiHub".into(),
        device_name: device_name.clone(),
        actions: if is_web { vec![PresentedAction { id: "open".into(), label: "Open".into(), input: false }] } else { vec![] },
        icon_path: None,
        dismiss: true,
    };
    let shown = sink(app).and_then(|s| s.show(&presented).map_err(|e| e.to_string()));
    match shown {
        Ok(()) => {
            state.presented.lock().unwrap().insert(id, Target::Link { from: ev.from.clone(), text: ev.text.clone() });
            report(app, "link", format!("showed a notification for a link from {device_name}"));
        }
        Err(e) => report(app, "link", format!("could not show a notification: {e}")),
    }
}

// ---------------------------------------------------------------- ring

/// The platform half of `ring_requested`: play the sound until stopped, and bring the window up so
/// its Stop prompt is in reach.
pub fn on_ring_requested(app: &AppHandle, ev: &DeviceRef) -> Result<(), String> {
    app.state::<Phase2>().ring.start().map_err(|e| e.to_string())?;
    crate::window::show_main(app);
    report(app, "ring", format!("ringing, asked by {}", ev.from));
    Ok(())
}

/// The platform half of `ring_stopped`, and the local Stop.
pub fn on_ring_stopped(app: &AppHandle, ev: Option<&DeviceRef>) {
    app.state::<Phase2>().ring.stop();
    report(app, "ring", match ev {
        Some(d) => format!("stopped by {}", d.from),
        None => "stopped here".to_string(),
    });
}

/// Records a drop of files on the window (Tauri's `DragDrop` window event).
pub fn on_files_dropped(app: &AppHandle, paths: Vec<String>) {
    report(app, "files", format!("{} dropped on the window: {}", paths.len(), paths.join(", ")));
    *app.state::<Phase2>().last_drop.lock().unwrap() = paths;
}
