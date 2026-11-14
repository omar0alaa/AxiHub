//! What the UI receives: one snapshot of the whole Screen feature (`screen_changed`), and short
//! notices for things that happened (`screen_notice`). Field names are snake_case, as in the
//! contract; `src/api/screen.ts` mirrors these types.

use std::collections::BTreeMap;

use axihub_devicetools::session::ScrcpyIssue;
use axihub_devicetools::{DeviceProblem, EndReason, GrantOutcome, IdentityStatus, InputMode, Phase};
use serde::Serialize;

use super::logic::{ConnKind, MatchSource, Readiness};
use super::prefs::{AdbServerMode, DeviceFacts};

/// The scrcpy and adb bundle.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ToolsView {
    /// No pinned release for this computer's platform.
    Unsupported { message: String },
    /// Looking for an installed bundle (checks every file against what was installed).
    Checking,
    Missing,
    Fetching { stage: FetchStage, received: u64, total: Option<u64> },
    Ready { version: String, dir: String },
    Failed { message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FetchStage {
    Downloading,
    Verifying,
    Extracting,
}

/// The adb server AxiHub uses.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AdbView {
    /// Not started: no tools yet.
    Off,
    Starting { port: u16 },
    Running {
        port: u16,
        /// Port 5037, shared with the computer's other Android tools.
        shared: bool,
        /// AxiHub started this server (and stops it when it quits).
        started_by_app: bool,
        build: Option<String>,
    },
    /// Another adb with a different protocol version holds the port. Left alone.
    Conflict { port: u16, running: u32, bundled: u32, message: String },
    Failed { port: u16, message: String },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScreenSettings {
    pub adb_server: AdbServerMode,
    pub worker_autostart: bool,
}

/// Every device adb lists, matched or not.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AdbDeviceView {
    pub serial: String,
    pub label: String,
    pub connection: ConnKind,
    pub state: String,
    pub android_version: Option<String>,
    pub api_level: Option<u32>,
    pub matched: Option<String>,
    pub match_source: Option<MatchSource>,
    pub identity: IdentityStatus,
    pub problem: Option<DeviceProblem>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MirrorPrefsView {
    pub input_mode: InputMode,
    pub audio: bool,
    pub turn_screen_off: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionView {
    pub id: u64,
    pub phase: Phase,
    pub input_mode: InputMode,
    pub window_open: bool,
    pub audio: bool,
    pub turn_screen_off: bool,
    /// Set while a switch to this mode is under way.
    pub switching_to: Option<InputMode>,
    /// Restarting to apply a changed option (sound, screen off).
    pub restarting: bool,
    pub issues: Vec<ScrcpyIssue>,
    pub started_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EndView {
    pub reason: EndReason,
    pub message: String,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum WorkerState {
    /// Not checked (the device is not reachable over adb).
    Unknown,
    Checking,
    Running,
    NotRunning,
    Starting,
    Stopping,
    /// It cannot run: the app is missing, or the installed app has no worker.
    Unavailable { message: String, app_version: Option<String> },
    /// adb could not ask.
    Error { message: String },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WorkerView {
    #[serde(flatten)]
    pub state: WorkerState,
    pub checked_at: Option<i64>,
}

impl Default for WorkerView {
    fn default() -> Self {
        WorkerView { state: WorkerState::Unknown, checked_at: None }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WirelessView {
    /// "enabled", "disabled", "unsupported" (the device has no wireless debugging: HarmonyOS, or
    /// Android before 11) or "unknown".
    pub debugging: String,
    /// Why, when `debugging` is "unsupported" (the library's own sentence).
    pub reason: Option<String>,
    /// Whether the AxiHub app may switch wireless debugging back on by itself. `None`: unknown.
    pub granted: Option<bool>,
    pub last_grant: Option<GrantOutcome>,
}

/// One paired Android device.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeviceScreen {
    pub readiness: Readiness,
    pub serial: Option<String>,
    pub connection: Option<ConnKind>,
    pub match_source: Option<MatchSource>,
    /// What adb calls it ("HUAWEI SLG-W09").
    pub label: Option<String>,
    pub facts: Option<DeviceFacts>,
    pub prefs: MirrorPrefsView,
    pub session: Option<SessionView>,
    pub last_end: Option<EndView>,
    pub worker: WorkerView,
    pub wireless: Option<WirelessView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScreenSnapshot {
    pub tools: ToolsView,
    pub adb: AdbView,
    pub settings: ScreenSettings,
    pub adb_devices: Vec<AdbDeviceView>,
    /// By paired device ID; Android devices only.
    pub devices: BTreeMap<String, DeviceScreen>,
    /// Debug builds: sessions opened from the Platform checks page by adb serial (`adb:<serial>`).
    pub test_sessions: BTreeMap<String, SessionView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeKind {
    /// A device is reachable and its clipboard worker is not running: offer to start it.
    WorkerOffer,
    WorkerStarted,
    WorkerFailed,
    /// A mirror session ended other than by Stop or by closing its window.
    SessionEnded,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Notice {
    pub kind: NoticeKind,
    pub device_id: String,
    pub message: String,
}

