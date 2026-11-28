//! Phase 3: viewing and controlling Android devices (scrcpy and adb, through `axihub-devicetools`).
//!
//! - **Tools.** The pinned scrcpy release (which carries adb) lives in the shell's local data
//!   folder (`%LOCALAPPDATA%\dev.axihub.desktop\devicetools`; `<AXIHUB_DATA_DIR>\devicetools` for a
//!   test copy). It is looked for at start (every file checked against what was installed) and
//!   downloaded only when the user asks, with progress.
//! - **adb.** One [`Adb`] for the app. By default it uses the computer's shared server on port
//!   5037, because a USB device can be held by only one adb server: a private server would lose
//!   the tablet (USB only) to any other adb the user runs. A setting moves AxiHub to its own
//!   server on 5038. A server of a different protocol version is never replaced unless the user
//!   says so. A server AxiHub started is stopped when it quits; one it found running is left alone.
//! - **Devices.** A watcher polls adb every 1.5 s, fetches details when the list changes, reads
//!   each device's AxiHub identity file, and matches devices to paired devices (see `logic`).
//! - **Sessions** (`session.rs`), one per paired device, in scrcpy's own window titled with the
//!   device's name. Input mode, sound, screen-off and window placement are remembered per device.
//! - **Clipboard worker.** Checked when a device becomes reachable and every 30 s; started on
//!   request, or by itself when the setting says so; otherwise the UI is told so it can offer it.
//! - **Live screens** (`live.rs`): embedded sessions drawn by the web view itself, delivered over
//!   a local WebSocket, with input carried back on it.
//! - **Quit** stops every session (viewer windows and live screens) and the adb server if AxiHub
//!   started it.

pub mod basic;
mod commands;
pub mod live;
pub mod logic;
pub mod prefs;
mod session;
pub mod view;
mod win;

pub use commands::*;


use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axihub_core::{DeviceType, PairedDevice, Platform as HubPlatform};
use axihub_devicetools::{
    Adb, AdbOptions, AxihubIdentity, BundleEvent, DeviceInfo, Error as DtError, FetchOptions, IdentityStatus, MismatchPolicy, Platform,
    ReleaseSpec, ToolBundle, WorkerStart, WorkerStatus,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use logic::{AdbGate, Matches, PairedRef, ToolsGate};
use prefs::{AdbServerMode, Prefs};
use view::*;

pub mod events {
    /// Payload: `ScreenSnapshot`, the whole state, after every change.
    pub const SCREEN_CHANGED: &str = "screen_changed";
    /// Payload: `Notice`.
    pub const SCREEN_NOTICE: &str = "screen_notice";
}

const TICK: Duration = Duration::from_millis(1500);
/// Device details (model, addresses) are fetched again this often even when nothing changed.
const DETAILS_EVERY: Duration = Duration::from_secs(60);
/// An identity that did not come from the app's file is looked for again this often.
const IDENTITY_RETRY: Duration = Duration::from_secs(30);
const WORKER_EVERY: Duration = Duration::from_secs(30);
/// Download progress reaches the UI at most this often.
const PROGRESS_EVERY: Duration = Duration::from_millis(150);

/// What a command rejects with: `{ kind, message }`, the shape every AxiHub command uses.
#[derive(Debug, Clone, Serialize)]
pub struct ScreenError {
    pub kind: String,
    pub message: String,
}

impl ScreenError {
    pub fn new(kind: &str, message: impl Into<String>) -> Self {
        ScreenError { kind: kind.into(), message: message.into() }
    }
}

impl From<DtError> for ScreenError {
    fn from(e: DtError) -> Self {
        ScreenError { kind: e.kind().into(), message: e.to_string() }
    }
}

pub type Reply<T> = Result<T, ScreenError>;

pub(crate) struct Slot {
    pub handle: axihub_devicetools::SessionHandle,
    pub view: SessionView,
}

#[derive(Clone)]
struct CachedIdentity {
    axihub: Option<AxihubIdentity>,
    status: IdentityStatus,
    at: Instant,
}

pub(crate) struct Model {
    pub prefs: Prefs,
    tools: ToolsView,
    bundle: Option<ToolBundle>,
    pub adb: Option<Adb>,
    adb_view: AdbView,
    /// Merged adb devices with identities, as of the last tick.
    devices: Vec<DeviceInfo>,
    signature: Vec<(String, String)>,
    details_at: Option<Instant>,
    identities: HashMap<String, CachedIdentity>,
    matches: Matches,
    /// Paired devices reachable (online over adb) at the last tick.
    reachable: HashSet<String>,
    pub sessions: HashMap<String, Slot>,
    pub last_end: HashMap<String, EndView>,
    workers: HashMap<String, WorkerView>,
    worker_busy: HashSet<String>,
    wireless: HashMap<String, WirelessView>,
    last_emitted: Option<ScreenSnapshot>,
    last_progress: Option<Instant>,
}

pub struct Inner {
    pub app: AppHandle,
    tools_dir: PathBuf,
    prefs_path: PathBuf,
    pub(crate) model: Mutex<Model>,
    watcher: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    /// AxiHub started the adb server it uses now.
    server_ours: AtomicBool,
    stopping: AtomicBool,
    fetching: AtomicBool,
    /// Serialises changes of the adb server (port switch, replace).
    adb_lock: tokio::sync::Mutex<()>,
}

/// Tauri managed state.
pub struct ScreenState(pub Arc<Inner>);

// ---------------------------------------------------------------- start

/// Registers the state and looks for an installed tool bundle. Called once from `setup`.
pub fn init(app: &AppHandle) {
    let (tools_dir, prefs_path) = paths(app);
    let prefs = prefs::load(&prefs_path);
    let tools = match Platform::current() {
        Ok(_) => ToolsView::Checking,
        Err(e) => ToolsView::Unsupported { message: e.to_string() },
    };
    let inner = Arc::new(Inner {
        app: app.clone(),
        tools_dir,
        prefs_path,
        model: Mutex::new(Model {
            prefs,
            tools,
            bundle: None,
            adb: None,
            adb_view: AdbView::Off,
            devices: Vec::new(),
            signature: Vec::new(),
            details_at: None,
            identities: HashMap::new(),
            matches: Matches::new(),
            reachable: HashSet::new(),
            sessions: HashMap::new(),
            last_end: HashMap::new(),
            workers: HashMap::new(),
            worker_busy: HashSet::new(),
            wireless: HashMap::new(),
            last_emitted: None,
            last_progress: None,
        }),
        watcher: Mutex::new(None),
        server_ours: AtomicBool::new(false),
        stopping: AtomicBool::new(false),
        fetching: AtomicBool::new(false),
        adb_lock: tokio::sync::Mutex::new(()),
    });
    app.manage(ScreenState(inner.clone()));
    live::init(app);
    basic::init(app);
    if Platform::current().is_err() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let spec = match Platform::current() {
            Ok(p) => ReleaseSpec::pinned(p),
            Err(_) => return,
        };
        match ToolBundle::detect(&inner.tools_dir, &spec).await {
            Some(bundle) => inner.tools_ready(bundle),
            None => {
                inner.model.lock().unwrap().tools = ToolsView::Missing;
                inner.emit();
            }
        }
    });
}

/// `(tools dir, screen.json)`. A test copy (`AXIHUB_DATA_DIR`) keeps both in its own folder.
fn paths(app: &AppHandle) -> (PathBuf, PathBuf) {
    if let Ok(dir) = std::env::var("AXIHUB_DATA_DIR") {
        if !dir.trim().is_empty() {
            let base = PathBuf::from(dir.trim());
            return (base.join("devicetools"), base.join("shell").join("screen.json"));
        }
    }
    let local = app.path().app_local_data_dir().unwrap_or_else(|_| std::env::temp_dir().join("dev.axihub.desktop"));
    let config = app.path().app_config_dir().unwrap_or_else(|_| local.clone());
    (local.join("devicetools"), config.join("screen.json"))
}

/// The paired list changed (a name, a new pairing, capabilities): the snapshot depends on it.
pub fn on_paired_changed(app: &AppHandle) {
    if let Some(state) = app.try_state::<ScreenState>() {
        state.0.emit();
    }
}

fn paired_devices(app: &AppHandle) -> Vec<PairedDevice> {
    crate::hub::current(app).map(|h| h.list_paired()).unwrap_or_default()
}

fn is_android(p: &PairedDevice) -> bool {
    match p.platform {
        Some(HubPlatform::Android) => true,
        Some(_) => false,
        None => matches!(p.device_type, DeviceType::Phone | DeviceType::Tablet),
    }
}

fn paired_refs(paired: &[PairedDevice]) -> Vec<PairedRef> {
    paired.iter().filter(|p| is_android(p)).map(|p| PairedRef { id: p.id.clone(), name: p.name.clone(), addresses: p.addresses.clone() }).collect()
}

fn offers_clipboard(p: &PairedDevice) -> bool {
    p.capabilities.iter().any(|c| c.id == "clipboard") && !p.disabled_capabilities.iter().any(|c| c == "clipboard")
}

impl Inner {
    fn port(&self) -> u16 {
        self.model.lock().unwrap().prefs.adb_server.port()
    }

    pub(crate) fn save_prefs(&self, prefs: &Prefs) {
        if let Err(e) = prefs::save(&self.prefs_path, prefs) {
            crate::phase2::report(&self.app, "screen", format!("could not save the screen settings: {e}"));
        }
    }

    pub(crate) fn with_prefs<T>(&self, f: impl FnOnce(&mut Prefs) -> T) -> T {
        let (out, snapshot) = {
            let mut m = self.model.lock().unwrap();
            let before = m.prefs.clone();
            let out = f(&mut m.prefs);
            (out, (m.prefs != before).then(|| m.prefs.clone()))
        };
        if let Some(p) = snapshot {
            self.save_prefs(&p);
        }
        out
    }

    pub(crate) fn bundle(&self) -> Option<ToolBundle> {
        self.model.lock().unwrap().bundle.clone()
    }

    pub(crate) fn adb(&self) -> Option<Adb> {
        self.model.lock().unwrap().adb.clone()
    }

    fn new_adb(&self, bundle: ToolBundle, policy: MismatchPolicy) -> Adb {
        let opts = AdbOptions { port: self.port(), on_version_mismatch: policy, ..AdbOptions::default() };
        Adb::new(bundle, opts)
    }

    fn tools_ready(self: &Arc<Self>, bundle: ToolBundle) {
        {
            let mut m = self.model.lock().unwrap();
            m.tools = ToolsView::Ready { version: bundle.version.clone(), dir: bundle.dir.display().to_string() };
            m.bundle = Some(bundle.clone());
            if m.adb.is_none() {
                let opts = AdbOptions { port: m.prefs.adb_server.port(), ..AdbOptions::default() };
                m.adb = Some(Adb::new(bundle, opts));
                m.adb_view = AdbView::Starting { port: m.prefs.adb_server.port() };
            }
        }
        self.emit();
        self.start_watcher();
    }

    // ------------------------------------------------------------ the snapshot

    fn snapshot(&self, m: &Model, paired: &[PairedDevice]) -> ScreenSnapshot {
        let tools_gate = match &m.tools {
            ToolsView::Unsupported { .. } => ToolsGate::Unsupported,
            ToolsView::Ready { .. } if m.adb.is_some() => ToolsGate::Ready,
            ToolsView::Fetching { .. } => ToolsGate::Fetching,
            _ => ToolsGate::Missing,
        };
        let adb_gate = match &m.adb_view {
            AdbView::Running { .. } => AdbGate::Running,
            AdbView::Off | AdbView::Starting { .. } => AdbGate::Starting,
            AdbView::Conflict { .. } | AdbView::Failed { .. } => AdbGate::Problem,
        };
        let adb_devices: Vec<AdbDeviceView> = m
            .devices
            .iter()
            .map(|d| {
                let matched = m.matches.get(&d.serial);
                AdbDeviceView {
                    serial: d.serial.clone(),
                    label: d.display_name(),
                    connection: logic::conn_kind(d.connection),
                    state: logic::state_name(&d.state).to_string(),
                    android_version: d.android_version.clone(),
                    api_level: d.api_level,
                    matched: matched.map(|x| x.0.clone()),
                    match_source: matched.map(|x| x.1),
                    identity: d.identity_status.clone(),
                    problem: d.problem.clone(),
                }
            })
            .collect();
        let unmatched: Vec<&DeviceInfo> = m.devices.iter().filter(|d| !m.matches.contains_key(&d.serial)).collect();
        let mut devices = BTreeMap::new();
        for p in paired.iter().filter(|p| is_android(p)) {
            let found = m.matches.iter().find(|(_, (id, _))| *id == p.id).and_then(|(serial, (_, src))| m.devices.iter().find(|d| &d.serial == serial).map(|d| (d, *src)));
            let mem = m.prefs.devices.get(&p.id).cloned().unwrap_or_default();
            let readiness = logic::readiness(tools_gate, adb_gate, found.map(|f| f.0), &unmatched, mem.facts.as_ref());
            devices.insert(
                p.id.clone(),
                DeviceScreen {
                    readiness,
                    serial: found.map(|f| f.0.serial.clone()),
                    connection: found.map(|f| logic::conn_kind(f.0.connection)),
                    match_source: found.map(|f| f.1),
                    label: found.map(|f| f.0.display_name()),
                    facts: mem.facts.clone(),
                    prefs: MirrorPrefsView { input_mode: mem.input_mode(), audio: mem.audio(), turn_screen_off: mem.turn_screen_off() },
                    session: m.sessions.get(&p.id).map(|s| s.view.clone()),
                    last_end: m.last_end.get(&p.id).cloned(),
                    worker: m.workers.get(&p.id).cloned().unwrap_or_default(),
                    wireless: m.wireless.get(&p.id).cloned(),
                },
            );
        }
        let test_sessions = m.sessions.iter().filter(|(k, _)| test_serial(k).is_some()).map(|(k, s)| (k.clone(), s.view.clone())).collect();
        ScreenSnapshot {
            test_sessions,
            tools: m.tools.clone(),
            adb: m.adb_view.clone(),
            settings: ScreenSettings { adb_server: m.prefs.adb_server, worker_autostart: m.prefs.worker_autostart },
            adb_devices,
            devices,
        }
    }

    pub fn current_snapshot(&self) -> ScreenSnapshot {
        let paired = paired_devices(&self.app);
        let m = self.model.lock().unwrap();
        self.snapshot(&m, &paired)
    }

    /// Sends the snapshot to the UI when it changed.
    pub(crate) fn emit(&self) {
        let paired = paired_devices(&self.app);
        let snap = {
            let mut m = self.model.lock().unwrap();
            let snap = self.snapshot(&m, &paired);
            if m.last_emitted.as_ref() == Some(&snap) {
                return;
            }
            m.last_emitted = Some(snap.clone());
            snap
        };
        let _ = self.app.emit(events::SCREEN_CHANGED, &snap);
    }

    pub(crate) fn notice(&self, kind: NoticeKind, device_id: &str, message: impl Into<String>) {
        let n = Notice { kind, device_id: device_id.to_string(), message: message.into() };
        let _ = self.app.emit(events::SCREEN_NOTICE, &n);
    }

    /// The adb serial matched to a paired device, if it is online. In debug builds a key of the
    /// form `adb:<serial>` names an adb device directly (the Platform checks page uses it, so the
    /// feature can be tried on a device that is not paired with this copy of the app).
    pub(crate) fn online_serial(&self, device_id: &str) -> Reply<(Adb, String)> {
        let m = self.model.lock().unwrap();
        let adb = m.adb.clone().ok_or_else(|| ScreenError::new("no_tools", "The Android tools are not downloaded yet."))?;
        if let Some(serial) = test_serial(device_id) {
            return match m.devices.iter().find(|d| d.serial == serial) {
                Some(d) if d.is_online() => Ok((adb, d.serial.clone())),
                _ => Err(ScreenError::new("not_connected", format!("{serial} is not online over adb."))),
            };
        }
        let found = m.matches.iter().find(|(_, (id, _))| id == device_id).and_then(|(serial, _)| m.devices.iter().find(|d| &d.serial == serial));
        match found {
            Some(d) if d.is_online() => Ok((adb, d.serial.clone())),
            Some(d) => Err(ScreenError::new(
                "device_not_ready",
                d.problem.as_ref().map(|p| format!("{} {}", p.summary, p.action)).unwrap_or_else(|| "The device is not ready.".into()),
            )),
            None => Err(ScreenError::new("not_connected", "The device is not connected to this computer over a cable or wireless debugging.")),
        }
    }

    // ------------------------------------------------------------ tools

    /// Installs the screen tools from an archive the user chose (instead of downloading it). The
    /// archive must be the pinned release: its SHA-256 is checked as for a download.
    pub(crate) fn install_tools_from(self: &Arc<Self>, archive: PathBuf) {
        if self.fetching.swap(true, Ordering::SeqCst) {
            return;
        }
        let spec = match Platform::current() {
            Ok(p) => ReleaseSpec::pinned(p),
            Err(e) => {
                self.fetching.store(false, Ordering::SeqCst);
                self.model.lock().unwrap().tools = ToolsView::Unsupported { message: e.to_string() };
                self.emit();
                return;
            }
        };
        self.model.lock().unwrap().tools = ToolsView::Fetching { stage: FetchStage::Verifying, received: 0, total: None };
        self.emit();
        let inner = self.clone();
        tauri::async_runtime::spawn(async move {
            let result = axihub_devicetools::bundle::install_local_archive(&inner.tools_dir, &archive, &spec).await;
            inner.fetching.store(false, Ordering::SeqCst);
            match result {
                Ok(bundle) => inner.tools_ready(bundle),
                Err(e) => {
                    inner.model.lock().unwrap().tools = ToolsView::Failed { message: e.to_string() };
                    inner.emit();
                }
            }
        });
    }

    pub(crate) fn fetch_tools(self: &Arc<Self>) {
        if self.fetching.swap(true, Ordering::SeqCst) {
            return;
        }
        {
            let mut m = self.model.lock().unwrap();
            if matches!(m.tools, ToolsView::Ready { .. } | ToolsView::Unsupported { .. }) {
                self.fetching.store(false, Ordering::SeqCst);
                return;
            }
            m.tools = ToolsView::Fetching { stage: FetchStage::Downloading, received: 0, total: None };
        }
        self.emit();
        let inner = self.clone();
        tauri::async_runtime::spawn(async move {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<BundleEvent>();
            let progress = inner.clone();
            let forward = tauri::async_runtime::spawn(async move {
                while let Some(ev) = rx.recv().await {
                    let (stage, received, total) = match ev {
                        BundleEvent::Downloading { received, total } => (FetchStage::Downloading, received, total),
                        BundleEvent::Verifying | BundleEvent::Verified => (FetchStage::Verifying, 0, None),
                        BundleEvent::Extracting { done, total } => (FetchStage::Extracting, done, total),
                        _ => continue,
                    };
                    let due = {
                        let mut m = progress.model.lock().unwrap();
                        m.tools = ToolsView::Fetching { stage, received, total };
                        let due = m.last_progress.is_none_or(|t| t.elapsed() >= PROGRESS_EVERY);
                        if due {
                            m.last_progress = Some(Instant::now());
                        }
                        due
                    };
                    if due {
                        progress.emit();
                    }
                }
            });
            let result = axihub_devicetools::ensure_bundle(&inner.tools_dir, FetchOptions::default(), Some(tx)).await;
            let _ = forward.await;
            inner.fetching.store(false, Ordering::SeqCst);
            match result {
                Ok(bundle) => inner.tools_ready(bundle),
                Err(e) => {
                    inner.model.lock().unwrap().tools = ToolsView::Failed { message: e.to_string() };
                    inner.emit();
                }
            }
        });
    }

    // ------------------------------------------------------------ the watcher

    fn start_watcher(self: &Arc<Self>) {
        let mut slot = self.watcher.lock().unwrap();
        if slot.is_some() || self.stopping.load(Ordering::SeqCst) {
            return;
        }
        let inner = self.clone();
        *slot = Some(tauri::async_runtime::spawn(async move {
            loop {
                if inner.stopping.load(Ordering::SeqCst) {
                    break;
                }
                inner.tick().await;
                tokio::time::sleep(TICK).await;
            }
        }));
    }

    fn stop_watcher(&self) {
        if let Some(h) = self.watcher.lock().unwrap().take() {
            h.abort();
        }
    }

    /// One look at adb: the server, the devices, identities, matches, and what follows from them.
    async fn tick(self: &Arc<Self>) {
        let Some(adb) = self.adb() else { return };
        let port = adb.port();
        let shared = port == prefs::SHARED_ADB_PORT;

        // The server. `ensure_server` says whether this call launched it (or replaced a mismatched
        // one), which is what makes it this app's own: no probing first.
        match adb.ensure_server().await {
            Ok(status) => {
                if status.started {
                    self.server_ours.store(true, Ordering::SeqCst);
                }
                let started_by_app = self.server_ours.load(Ordering::SeqCst);
                self.model.lock().unwrap().adb_view = AdbView::Running { port, shared, started_by_app, build: status.bundled_build };
            }
            Err(e) => {
                let view = match &e {
                    DtError::ServerVersionMismatch { port, running, bundled } => {
                        AdbView::Conflict { port: *port, running: *running, bundled: *bundled, message: e.to_string() }
                    }
                    _ => AdbView::Failed { port, message: e.to_string() },
                };
                self.lose_devices(view);
                return;
            }
        }

        let basics = match adb.list_devices_basic().await {
            Ok(b) => b,
            Err(e) => {
                self.lose_devices(AdbView::Failed { port, message: e.to_string() });
                return;
            }
        };
        let mut signature: Vec<(String, String)> = basics.iter().map(|d| (d.serial.clone(), logic::state_name(&d.state).to_string())).collect();
        signature.sort();
        let (stale, previous) = {
            let m = self.model.lock().unwrap();
            let stale = m.signature != signature || m.details_at.is_none_or(|t| t.elapsed() >= DETAILS_EVERY);
            (stale, m.devices.clone())
        };
        let mut list = if stale {
            match adb.list_devices().await {
                Ok(l) => l,
                Err(_) => return,
            }
        } else {
            previous
        };

        // Identities: the file on each new online device; again later when it was not the file.
        let paired = paired_devices(&self.app);
        let refs = paired_refs(&paired);
        let known = logic::known_devices(&refs);
        let cached = self.model.lock().unwrap().identities.clone();
        let mut need: Vec<DeviceInfo> = list
            .iter()
            .filter(|d| d.is_online())
            .filter(|d| match cached.get(&d.serial) {
                None => true,
                Some(c) => c.status != IdentityStatus::Found && c.at.elapsed() >= IDENTITY_RETRY,
            })
            .cloned()
            .collect();
        let mut fresh: HashMap<String, CachedIdentity> = HashMap::new();
        if !need.is_empty() {
            adb.resolve_identities(&mut need, &known).await;
            for d in need {
                fresh.insert(d.serial.clone(), CachedIdentity { axihub: d.axihub, status: d.identity_status, at: Instant::now() });
            }
        }
        let (newly_reachable, gone) = {
            let mut m = self.model.lock().unwrap();
            for (k, v) in fresh {
                m.identities.insert(k, v);
            }
            let present: HashSet<String> = list.iter().filter(|d| d.is_online()).map(|d| d.serial.clone()).collect();
            m.identities.retain(|k, _| present.contains(k));
            for d in list.iter_mut() {
                if let Some(c) = m.identities.get(&d.serial) {
                    d.axihub = c.axihub.clone();
                    d.identity_status = c.status.clone();
                }
            }
            let matches = logic::match_devices(&list, &refs, &m.prefs.devices);
            let before_prefs = m.prefs.clone();
            logic::learn(&mut m.prefs.devices, &list, &matches);
            for d in list.iter().filter(|d| d.is_online()) {
                if let Some((id, _)) = matches.get(&d.serial) {
                    let entry = m.prefs.devices.entry(id.clone()).or_default();
                    let facts = logic::facts_of(d, entry.facts.as_ref());
                    if entry.facts.as_ref() != Some(&facts) {
                        entry.facts = Some(facts);
                    }
                }
            }
            let reachable: HashSet<String> =
                matches.iter().filter(|(serial, _)| list.iter().any(|d| &d.serial == *serial && d.is_online())).map(|(_, (id, _))| id.clone()).collect();
            let newly: Vec<String> = reachable.difference(&m.reachable).cloned().collect();
            let gone: Vec<String> = m.reachable.difference(&reachable).cloned().collect();
            for id in &gone {
                m.workers.remove(id);
                m.wireless.remove(id);
            }
            m.reachable = reachable;
            m.matches = matches;
            m.devices = list;
            m.signature = signature;
            if stale {
                m.details_at = Some(Instant::now());
            }
            if m.prefs != before_prefs {
                let p = m.prefs.clone();
                drop(m);
                self.save_prefs(&p);
            }
            (newly, gone)
        };
        let _ = gone;
        self.emit();

        for id in newly_reachable {
            self.on_reachable(&id, &paired);
        }
        // Workers: checked again every so often while reachable.
        let due: Vec<String> = {
            let m = self.model.lock().unwrap();
            m.reachable
                .iter()
                .filter(|id| !m.worker_busy.contains(*id))
                .filter(|id| m.workers.get(*id).and_then(|w| w.checked_at).is_none_or(|t| crate::phase2::now_ms() - t >= WORKER_EVERY.as_millis() as i64))
                .cloned()
                .collect()
        };
        for id in due {
            let inner = self.clone();
            tauri::async_runtime::spawn(async move {
                let _ = inner.check_worker(&id).await;
            });
        }
    }

    /// adb is not usable: no devices, and sessions end by themselves.
    fn lose_devices(&self, view: AdbView) {
        {
            let mut m = self.model.lock().unwrap();
            m.adb_view = view;
            m.devices.clear();
            m.matches.clear();
            m.signature.clear();
            m.reachable.clear();
            m.workers.clear();
            m.wireless.clear();
        }
        self.emit();
    }

    /// A paired device just became reachable over adb: check its clipboard worker and offer (or
    /// start) it, and read whether wireless debugging can be kept on.
    fn on_reachable(self: &Arc<Self>, id: &str, paired: &[PairedDevice]) {
        let clipboard = paired.iter().find(|p| p.id == id).is_some_and(offers_clipboard);
        let inner = self.clone();
        let id = id.to_string();
        tauri::async_runtime::spawn(async move {
            let status = inner.check_worker(&id).await;
            if clipboard && status == Some(false) {
                let autostart = inner.model.lock().unwrap().prefs.worker_autostart;
                if autostart {
                    match inner.start_worker(&id).await {
                        Ok(WorkerStart::Started { .. }) => inner.notice(NoticeKind::WorkerStarted, &id, "Automatic clipboard started."),
                        Ok(WorkerStart::AlreadyRunning { .. }) => {}
                        Ok(WorkerStart::AppNotInstalled { message } | WorkerStart::DidNotStart { message, .. }) => inner.notice(NoticeKind::WorkerFailed, &id, message),
                        Err(e) => inner.notice(NoticeKind::WorkerFailed, &id, e.message),
                    }
                } else {
                    inner.notice(NoticeKind::WorkerOffer, &id, "Its clipboard worker is not running.");
                }
            }
            // For a device without wireless debugging (HarmonyOS, Android before 11) the library
            // answers "unsupported" from the properties it already read; nothing is asked of the device.
            let _ = inner.check_wireless(&id).await;
        });
    }

    // ------------------------------------------------------------ the clipboard worker

    /// Reads the worker's status. `Some(true)` running, `Some(false)` not running, `None` unknown.
    pub(crate) async fn check_worker(self: &Arc<Self>, id: &str) -> Option<bool> {
        let Ok((adb, serial)) = self.online_serial(id) else { return None };
        if !self.model.lock().unwrap().worker_busy.insert(id.to_string()) {
            return None;
        }
        // "Checking" only the first time; later checks keep showing the last answer.
        if matches!(self.model.lock().unwrap().workers.get(id).map(|w| &w.state), None | Some(WorkerState::Unknown)) {
            self.set_worker(id, WorkerState::Checking, false);
        }
        let result = adb.worker_status(&serial).await;
        self.model.lock().unwrap().worker_busy.remove(id);
        match result {
            Ok(WorkerStatus::Running { .. }) => {
                self.set_worker(id, WorkerState::Running, true);
                Some(true)
            }
            Ok(WorkerStatus::NotRunning) => {
                // Keep "unavailable" (the app has no worker) once known, rather than inviting a retry.
                let keep = matches!(self.model.lock().unwrap().workers.get(id).map(|w| &w.state), Some(WorkerState::Unavailable { .. }));
                if !keep {
                    self.set_worker(id, WorkerState::NotRunning, true);
                } else {
                    self.touch_worker(id);
                }
                Some(false)
            }
            Err(e) => {
                self.set_worker(id, WorkerState::Error { message: e.to_string() }, true);
                None
            }
        }
    }

    pub(crate) async fn start_worker(self: &Arc<Self>, id: &str) -> Reply<WorkerStart> {
        let (adb, serial) = self.online_serial(id)?;
        self.model.lock().unwrap().worker_busy.insert(id.to_string());
        self.set_worker(id, WorkerState::Starting, false);
        let result = adb.worker_start(&serial).await;
        self.model.lock().unwrap().worker_busy.remove(id);
        match &result {
            Ok(WorkerStart::Started { .. } | WorkerStart::AlreadyRunning { .. }) => self.set_worker(id, WorkerState::Running, true),
            Ok(WorkerStart::AppNotInstalled { message }) => self.set_worker(id, WorkerState::Unavailable { message: message.clone(), app_version: None }, true),
            Ok(WorkerStart::DidNotStart { message, app_version }) => {
                self.set_worker(id, WorkerState::Unavailable { message: message.clone(), app_version: app_version.clone() }, true)
            }
            Err(e) => self.set_worker(id, WorkerState::Error { message: e.to_string() }, true),
        }
        result.map_err(Into::into)
    }

    pub(crate) async fn stop_worker(self: &Arc<Self>, id: &str) -> Reply<()> {
        let (adb, serial) = self.online_serial(id)?;
        self.model.lock().unwrap().worker_busy.insert(id.to_string());
        self.set_worker(id, WorkerState::Stopping, false);
        let result = adb.worker_stop(&serial).await;
        self.model.lock().unwrap().worker_busy.remove(id);
        match result {
            Ok(axihub_devicetools::WorkerStop::StillRunning { .. }) => {
                self.set_worker(id, WorkerState::Running, true);
                Err(ScreenError::new("failed", "The worker is still running on the device."))
            }
            Ok(_) => {
                self.set_worker(id, WorkerState::NotRunning, true);
                Ok(())
            }
            Err(e) => {
                self.set_worker(id, WorkerState::Error { message: e.to_string() }, true);
                Err(e.into())
            }
        }
    }

    fn set_worker(&self, id: &str, state: WorkerState, checked: bool) {
        {
            let mut m = self.model.lock().unwrap();
            let w = m.workers.entry(id.to_string()).or_default();
            w.state = state;
            if checked {
                w.checked_at = Some(crate::phase2::now_ms());
            }
        }
        self.emit();
    }

    fn touch_worker(&self, id: &str) {
        let mut m = self.model.lock().unwrap();
        if let Some(w) = m.workers.get_mut(id) {
            w.checked_at = Some(crate::phase2::now_ms());
        }
    }

    // ------------------------------------------------------------ wireless debugging

    pub(crate) async fn check_wireless(self: &Arc<Self>, id: &str) -> Reply<WirelessView> {
        let (adb, serial) = self.online_serial(id)?;
        let (debugging, reason) = match adb.wireless_debugging_state(&serial).await? {
            axihub_devicetools::WirelessDebugging::Enabled => ("enabled", None),
            axihub_devicetools::WirelessDebugging::Disabled => ("disabled", None),
            axihub_devicetools::WirelessDebugging::Unsupported(why) => ("unsupported", Some(why)),
            axihub_devicetools::WirelessDebugging::Unknown(_) => ("unknown", None),
        };
        let granted = adb.secure_settings_granted(&serial).await.unwrap_or(None);
        let view = {
            let mut m = self.model.lock().unwrap();
            let last_grant = m.wireless.get(id).and_then(|w| w.last_grant.clone());
            let v = WirelessView { debugging: debugging.to_string(), reason, granted, last_grant };
            m.wireless.insert(id.to_string(), v.clone());
            v
        };
        self.emit();
        Ok(view)
    }

    pub(crate) async fn grant_wireless(self: &Arc<Self>, id: &str) -> Reply<axihub_devicetools::GrantOutcome> {
        let (adb, serial) = self.online_serial(id)?;
        let outcome = adb.grant_write_secure_settings(&serial).await?;
        {
            let mut m = self.model.lock().unwrap();
            let entry = m.wireless.entry(id.to_string()).or_insert(WirelessView { debugging: "unknown".into(), reason: None, granted: None, last_grant: None });
            entry.last_grant = Some(outcome.clone());
        }
        let _ = self.check_wireless(id).await;
        self.emit();
        Ok(outcome)
    }

    // ------------------------------------------------------------ adb server choices

    /// Moves to another adb server port: every session stops, a server AxiHub started on the
    /// old port is stopped, and the watcher starts again on the new one.
    pub(crate) async fn set_adb_server(self: &Arc<Self>, mode: AdbServerMode) {
        let _g = self.adb_lock.lock().await;
        if self.model.lock().unwrap().prefs.adb_server == mode {
            return;
        }
        self.stop_watcher();
        self.stop_all_sessions().await;
        self.release_server().await;
        self.with_prefs(|p| p.adb_server = mode);
        self.reset_adb(MismatchPolicy::Fail);
        self.emit();
        self.start_watcher();
    }

    /// With the user's consent: stop the other adb server on the port and start the bundled one.
    pub(crate) async fn replace_adb_server(self: &Arc<Self>) -> Reply<()> {
        let _g = self.adb_lock.lock().await;
        let bundle = self.model.lock().unwrap().bundle.clone().ok_or_else(|| ScreenError::new("no_tools", "The Android tools are not downloaded yet."))?;
        self.stop_watcher();
        let replacing = self.new_adb(bundle, MismatchPolicy::Replace);
        let result = replacing.ensure_server().await;
        if result.is_ok() {
            self.server_ours.store(true, Ordering::SeqCst);
        }
        self.reset_adb(MismatchPolicy::Fail);
        self.start_watcher();
        result.map(|_| ()).map_err(Into::into)
    }

    fn reset_adb(&self, policy: MismatchPolicy) {
        let bundle = self.model.lock().unwrap().bundle.clone();
        let adb = bundle.map(|b| self.new_adb(b, policy));
        let mut m = self.model.lock().unwrap();
        m.adb_view = if adb.is_some() { AdbView::Starting { port: m.prefs.adb_server.port() } } else { AdbView::Off };
        m.adb = adb;
        m.devices.clear();
        m.matches.clear();
        m.signature.clear();
        m.reachable.clear();
        m.identities.clear();
        m.workers.clear();
        m.wireless.clear();
    }

    /// Stops the adb server if AxiHub started it. One it found running is never touched.
    async fn release_server(&self) {
        if !self.server_ours.swap(false, Ordering::SeqCst) {
            return;
        }
        if let Some(adb) = self.adb() {
            let _ = tokio::time::timeout(Duration::from_secs(4), adb.kill_server()).await;
        }
    }

    pub(crate) async fn stop_all_sessions(&self) {
        let handles: Vec<axihub_devicetools::SessionHandle> = self.model.lock().unwrap().sessions.values().map(|s| s.handle.clone()).collect();
        let stops = handles.iter().map(|h| h.stop());
        let _ = tokio::time::timeout(Duration::from_secs(5), futures_join_all(stops)).await;
    }
}

/// `adb:<serial>` in debug builds (see `online_serial`).
pub(crate) fn test_serial(key: &str) -> Option<&str> {
    if cfg!(debug_assertions) {
        key.strip_prefix("adb:")
    } else {
        None
    }
}

/// Waits for every future (a tiny join_all, to avoid another dependency).
async fn futures_join_all<F: std::future::Future>(futs: impl IntoIterator<Item = F>) -> Vec<F::Output> {
    let mut out = Vec::new();
    let handles: Vec<_> = futs.into_iter().collect();
    // Started together: each `stop` sends its request when first polled, so poll them all at once.
    let mut pinned: Vec<std::pin::Pin<Box<F>>> = handles.into_iter().map(Box::pin).collect();
    let mut done: Vec<Option<F::Output>> = (0..pinned.len()).map(|_| None).collect();
    std::future::poll_fn(|cx| {
        let mut pending = false;
        for (i, f) in pinned.iter_mut().enumerate() {
            if done[i].is_none() {
                match f.as_mut().poll(cx) {
                    std::task::Poll::Ready(v) => done[i] = Some(v),
                    std::task::Poll::Pending => pending = true,
                }
            }
        }
        if pending {
            std::task::Poll::Pending
        } else {
            std::task::Poll::Ready(())
        }
    })
    .await;
    for v in done.into_iter().flatten() {
        out.push(v);
    }
    out
}

// ---------------------------------------------------------------- quit

/// Stops every mirror session and, if AxiHub started it, the adb server. Called once on quit,
/// next to the core's own shutdown.
pub async fn shutdown(app: &AppHandle) {
    let Some(state) = app.try_state::<ScreenState>() else { return };
    let inner = state.0.clone();
    inner.stopping.store(true, Ordering::SeqCst);
    inner.stop_watcher();
    let live = app.try_state::<live::LiveState>().map(|l| l.0.clone());
    let live_stop = async {
        if let Some(l) = live {
            l.stop_all().await;
        }
        basic::stop_all(app).await;
    };
    tokio::join!(inner.stop_all_sessions(), live_stop);
    // Sessions keep their window placement as they end.
    let prefs = inner.model.lock().unwrap().prefs.clone();
    inner.save_prefs(&prefs);
    inner.release_server().await;
}
