//! The data types of the app contract (`docs/08-app-contract.md`).
//!
//! These are the only definitions: the async Rust API (`Hub`), the UniFFI surface (`ffi::AxiHub`)
//! and the JSON a desktop shell passes to its UI all use these same types, so they cannot drift.
//! Every type derives serde (field names `snake_case`, enums as `snake_case` strings) and the
//! matching UniFFI derive. Times are Unix milliseconds.

use serde::{Deserialize, Serialize};

/// 64 lowercase hex characters: the device's public key.
pub type DeviceId = String;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum DeviceType {
    Phone,
    Tablet,
    Desktop,
    Laptop,
}

impl DeviceType {
    pub fn as_str(&self) -> &'static str {
        match self {
            DeviceType::Phone => "phone",
            DeviceType::Tablet => "tablet",
            DeviceType::Desktop => "desktop",
            DeviceType::Laptop => "laptop",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "phone" => Some(DeviceType::Phone),
            "tablet" => Some(DeviceType::Tablet),
            "desktop" => Some(DeviceType::Desktop),
            "laptop" => Some(DeviceType::Laptop),
            _ => None,
        }
    }

    /// Parses a type received from another device. Unknown values (older or foreign peers)
    /// become `Desktop`, the type the spikes defaulted to.
    pub fn parse_lenient(s: &str) -> Self {
        Self::parse(s).unwrap_or(DeviceType::Desktop)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Android,
    Windows,
    Linux,
}

impl Platform {
    pub fn as_str(&self) -> &'static str {
        match self {
            Platform::Android => "android",
            Platform::Windows => "windows",
            Platform::Linux => "linux",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "android" => Some(Platform::Android),
            "windows" => Some(Platform::Windows),
            "linux" => Some(Platform::Linux),
            _ => None,
        }
    }

    /// The platform this core was compiled for. Other Unix systems report `Linux`.
    pub fn current() -> Self {
        if cfg!(target_os = "android") {
            Platform::Android
        } else if cfg!(windows) {
            Platform::Windows
        } else {
            Platform::Linux
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    Offline,
    Connecting,
    Online,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum PathKind {
    Direct,
    Relay,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct SelfInfo {
    pub id: DeviceId,
    pub name: String,
    pub device_type: DeviceType,
    pub platform: Platform,
    pub app_version: String,
    /// This device's own status, as its `StatusProvider` last reported it.
    pub status: Option<DeviceStatus>,
    /// What this device offers to others.
    pub capabilities: Vec<Capability>,
}

/// Network type in `DeviceStatus`. `NoNetwork` is `"none"` in JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum NetworkKind {
    Wifi,
    Ethernet,
    Cellular,
    #[serde(rename = "none")]
    NoNetwork,
}

impl NetworkKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            NetworkKind::Wifi => "wifi",
            NetworkKind::Ethernet => "ethernet",
            NetworkKind::Cellular => "cellular",
            NetworkKind::NoNetwork => "none",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "wifi" => Some(NetworkKind::Wifi),
            "ethernet" => Some(NetworkKind::Ethernet),
            "cellular" => Some(NetworkKind::Cellular),
            "none" => Some(NetworkKind::NoNetwork),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct DeviceStatus {
    /// `None` when the device has no battery.
    pub battery_percent: Option<u8>,
    /// On external power. `None` when unknown.
    pub charging: Option<bool>,
    pub network: Option<NetworkKind>,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityRole {
    Source,
    Sink,
}

impl CapabilityRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            CapabilityRole::Source => "source",
            CapabilityRole::Sink => "sink",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "source" => Some(CapabilityRole::Source),
            "sink" => Some(CapabilityRole::Sink),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct Capability {
    /// For example `"status"`.
    pub id: String,
    pub roles: Vec<CapabilityRole>,
    pub version: u32,
}

impl Capability {
    pub fn has_role(&self, role: CapabilityRole) -> bool {
        self.roles.contains(&role)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct PairedDevice {
    pub id: DeviceId,
    pub name: String,
    pub device_type: DeviceType,
    /// Known after the first hello.
    pub platform: Option<Platform>,
    pub paired_at: u64,
    pub state: ConnectionState,
    /// `None` unless online.
    pub path: Option<PathKind>,
    /// QUIC's round-trip estimate on the selected path. `None` unless online.
    pub rtt_ms: Option<f64>,
    pub last_seen: Option<u64>,
    pub status: Option<DeviceStatus>,
    /// What the other device offers (from its last hello).
    pub capabilities: Vec<Capability>,
    /// Switched off by this device for that device.
    pub disabled_capabilities: Vec<String>,
    /// The IP addresses the core currently knows for the device (no ports): those of the live
    /// connection's paths and those local discovery (mDNS, the platform's service discovery)
    /// lists for it. IPv4 before IPv6, each ascending, no duplicates. Empty when unknown.
    /// Changes of this field alone are reported in `paired_changed` at most once every 3 s.
    #[serde(default)]
    #[uniffi(default = [])]
    pub addresses: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct NearbyDevice {
    pub id: DeviceId,
    pub name: String,
    pub device_type: DeviceType,
    /// Known only for paired devices (from their last hello); the LAN advertisement does not
    /// carry it.
    pub platform: Option<Platform>,
    pub paired: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum PairingStage {
    Connecting,
    /// Show the code (or, for an incoming token request, the question); the user must accept
    /// or decline with `confirm_pairing`.
    AwaitingConfirmation,
    /// This user accepted; the other side has not yet.
    WaitingForPeer,
    Paired,
    Declined,
    Failed,
    Expired,
    /// Stopped on this device with `cancel_pairing`.
    Cancelled,
}

impl PairingStage {
    pub fn is_final(&self) -> bool {
        matches!(
            self,
            PairingStage::Paired | PairingStage::Declined | PairingStage::Failed | PairingStage::Expired | PairingStage::Cancelled
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum PairingDirection {
    Outgoing,
    Incoming,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum PairingMethod {
    Code,
    Token,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct PeerInfo {
    pub id: DeviceId,
    pub name: String,
    pub device_type: DeviceType,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct PairingSession {
    pub session_id: String,
    pub peer: PeerInfo,
    pub direction: PairingDirection,
    pub method: PairingMethod,
    pub stage: PairingStage,
    /// Six digits, formatted `"123 456"`. Only for the code method, once both sides know it.
    pub code: Option<String>,
    pub error: Option<String>,
    /// When the session ends as `expired` if it has not finished (Unix ms, 90 s after it began).
    pub expires_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct PairingOffer {
    /// What a QR code carries: `axihub0:<id hex>:<secret>:<expiry>:<name>`.
    pub token: String,
    pub expires_at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct PingResult {
    /// Application round trip, `hub.ping` to `hub.pong`.
    pub rtt_ms: f64,
    pub path: PathKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct Settings {
    pub device_name: String,
    /// Stored only; the desktop shell acts on it.
    pub start_at_login: bool,
    /// No relays and no internet address lookup.
    pub local_network_only: bool,
}

/// `Partial<Settings>` for `update_settings`: absent fields are left unchanged.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct SettingsPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub device_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub start_at_login: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub local_network_only: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            LogLevel::Debug => "debug",
            LogLevel::Info => "info",
            LogLevel::Warn => "warn",
            LogLevel::Error => "error",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct LogEntry {
    pub time: u64,
    pub level: LogLevel,
    pub message: String,
}

/// Events the core pushes to the shell. Each carries the full current value, so a shell can
/// replace what it holds. In JSON: `{"event": "paired_changed", "payload": [...]}`.
///
/// Phase 2 (`docs/09-phase2-contract.md`) added the variants from `ClipboardReceived` on. A
/// `match` in a shell needs an arm for them (or a wildcard).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Enum)]
#[serde(tag = "event", content = "payload", rename_all = "snake_case")]
pub enum HubEvent {
    PairedChanged(Vec<PairedDevice>),
    NearbyChanged(Vec<NearbyDevice>),
    PairingChanged(PairingSession),
    SelfChanged(SelfInfo),
    Log(LogEntry),
    /// Clipboard content arrived from another device. When `apply` is true the shell writes it to
    /// the local clipboard.
    ClipboardReceived(ClipboardReceived),
    /// A notification from another device arrived, changed or was dismissed.
    NotificationChanged(NotificationChanged),
    /// The stored history of a device changed in bulk (backfill, clear, expiry, policy). Views reload.
    NotificationHistoryChanged(SourceRef),
    /// Another device asked for an action or a reply on one of this device's notifications.
    NotificationActionRequested(NotificationActionRequest),
    /// Another device dismissed one of this device's notifications: cancel the real one.
    NotificationDismissRequested(NotificationDismissRequest),
    /// Any state change of a transfer, and its progress at most four times a second.
    TransferChanged(Transfer),
    /// A link or a short text arrived.
    LinkReceived(LinkReceived),
    /// Another device asks this one to ring.
    RingRequested(DeviceRef),
    /// The device that asked this one to ring stopped it.
    RingStopped(DeviceRef),
    /// On the device that asked another to ring: whether it is ringing now (it started, it was
    /// stopped there or from here, or the connection was lost).
    RingStateChanged(RingState),
    /// Finished transfers were removed from the list: by `clear_finished_transfers`, or because
    /// more than 100 finished ones were kept (the oldest go first). Drop them from the view.
    TransfersCleared(TransfersCleared),
}

/// See `HubEvent::TransfersCleared`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct TransfersCleared {
    /// The IDs of the transfers that were removed (never empty).
    pub ids: Vec<String>,
}

/// See `HubEvent::RingStateChanged`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct RingState {
    pub device_id: DeviceId,
    pub ringing: bool,
}

/// An app present in a device's stored notification history (`list_notification_history_apps`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct HistoryApp {
    pub app_id: String,
    pub app_name: String,
    /// Stored notifications of this app (active and dismissed).
    pub count: u32,
}

// ---------------------------------------------------------------- phase 2: clipboard

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardKind {
    Text,
    Image,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ClipboardContent {
    pub kind: ClipboardKind,
    /// `"text/plain"`, `"image/png"`, ...
    pub mime: String,
    /// For kind `text`.
    pub text: Option<String>,
    /// For kind `image`: a file the receiver can read. When the shell hands content in, a file
    /// the core can read (it keeps its own copy).
    pub data_path: Option<String>,
    /// Bytes (UTF-8 bytes for text). The core fills it in; what the shell passes is ignored.
    pub size: u64,
    /// The device where it was copied. The core fills it in for local content.
    pub origin: DeviceId,
    pub time: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ClipboardSettings {
    /// Send local copies automatically (default true).
    pub auto_send: bool,
    /// Put received content on the local clipboard (default true).
    pub auto_apply: bool,
    /// Largest image sent or accepted (default 10 MiB).
    pub max_image_bytes: u64,
}

impl Default for ClipboardSettings {
    fn default() -> Self {
        ClipboardSettings { auto_send: true, auto_apply: true, max_image_bytes: 10 * 1024 * 1024 }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ClipboardSettingsPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub auto_send: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub auto_apply: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub max_image_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ClipboardReceived {
    pub from: DeviceId,
    pub content: ClipboardContent,
    pub apply: bool,
}

// ---------------------------------------------------------------- phase 2: notifications

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct NotificationAction {
    pub id: String,
    pub label: String,
    /// True when the action takes typed text (a reply).
    pub input: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum NotificationState {
    Active,
    Dismissed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct NotificationItem {
    /// The device the notification belongs to.
    pub source: DeviceId,
    /// Stable for the life of the notification on its source.
    pub key: String,
    /// Per-source counter; increases with every change.
    pub seq: u64,
    pub app_id: String,
    pub app_name: String,
    pub title: String,
    pub text: String,
    /// When it was posted on the source.
    pub time: u64,
    /// Content hash (64 hex characters); fetch with `get_notification_icon`.
    pub icon: Option<String>,
    pub actions: Vec<NotificationAction>,
    pub state: NotificationState,
    pub dismissed_at: Option<u64>,
}

/// What the shell of a notification source hands to `notification_posted`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct PostedNotification {
    pub key: String,
    pub app_id: String,
    pub app_name: String,
    pub title: String,
    pub text: String,
    /// When it was posted (Unix ms). 0: now.
    pub time: u64,
    pub actions: Vec<NotificationAction>,
    /// The icon as PNG, at most 512 KiB; stored once by content hash.
    pub icon_png: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum NotificationAppMode {
    /// Shown on other devices and kept in history.
    Sync,
    /// Shown on other devices, not stored anywhere after dismissal.
    NoHistory,
    /// Never leaves the source device.
    Off,
}

impl NotificationAppMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            NotificationAppMode::Sync => "sync",
            NotificationAppMode::NoHistory => "no_history",
            NotificationAppMode::Off => "off",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "sync" => Some(NotificationAppMode::Sync),
            "no_history" => Some(NotificationAppMode::NoHistory),
            "off" => Some(NotificationAppMode::Off),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct NotificationApp {
    pub app_id: String,
    pub app_name: String,
    pub mode: NotificationAppMode,
    pub last_seen: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum NotificationListState {
    /// Only notifications that are still showing on their source.
    Active,
    /// Everything stored: the history view.
    All,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct NotificationSettings {
    /// Present other devices' notifications here as system notifications (default true).
    pub show_from_others: bool,
    /// How long history is kept, in days (default 30, 1 to 3650).
    pub history_days: u32,
    /// Devices whose notifications are still received, stored and listed here but not presented
    /// as system notifications (per device; unlike switching the capability off, which also stops
    /// the history). Default empty.
    #[serde(default)]
    pub silent_devices: Vec<DeviceId>,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        NotificationSettings { show_from_others: true, history_days: 30, silent_devices: vec![] }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct NotificationSettingsPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub show_from_others: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub history_days: Option<u32>,
    /// Replaces the whole list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub silent_devices: Option<Vec<DeviceId>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct NotificationChanged {
    pub item: NotificationItem,
    /// The notification is new here, or its source posted it again with a new title or text.
    pub is_new: bool,
    /// It arrived through backfill (catching up after a reconnect): never present it.
    pub backfill: bool,
    /// The item is in this device's storage after the change. False when it was removed: a
    /// dismissed `no_history` item, an item of an app switched `off`, or a dismissal while the
    /// item is not kept. History views drop it.
    pub stored: bool,
    /// The core's answer to "present this as a system notification now": `is_new`, not
    /// `backfill`, `show_from_others` on, and the source not in `silent_devices`.
    pub present: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct NotificationActionRequest {
    pub key: String,
    pub action_id: String,
    pub text: Option<String>,
    pub from: DeviceId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct NotificationDismissRequest {
    pub key: String,
    pub from: DeviceId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct SourceRef {
    pub source: DeviceId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct DeviceRef {
    pub from: DeviceId,
}

// ---------------------------------------------------------------- phase 2: files and links

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct TransferItem {
    /// Relative path with `/` separators (folders keep their structure). On the receiving side,
    /// the sanitised name.
    pub name: String,
    pub size: u64,
    pub mime: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum TransferState {
    Offered,
    Transferring,
    Done,
    Failed,
    Cancelled,
    Declined,
}

impl TransferState {
    pub fn is_final(&self) -> bool {
        matches!(self, TransferState::Done | TransferState::Failed | TransferState::Cancelled | TransferState::Declined)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum TransferDirection {
    Outgoing,
    Incoming,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct Transfer {
    pub id: String,
    pub peer: DeviceId,
    pub direction: TransferDirection,
    pub items: Vec<TransferItem>,
    pub bytes_total: u64,
    pub bytes_done: u64,
    pub state: TransferState,
    /// Why it failed; while `transferring`, set when the transfer is interrupted and waits to
    /// resume.
    pub error: Option<String>,
    /// Filled as incoming items complete (a path, or what the shell's `TransferWriter` returned).
    pub saved_paths: Vec<String>,
    pub started_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct FileSettings {
    /// Default: `Downloads/AxiHub` on desktops, `<data_dir>/received` on Android (where the
    /// shell's `TransferWriter` decides instead).
    pub receive_dir: String,
    /// Accept offers from paired devices without asking (default true).
    pub auto_accept: bool,
    /// Open received links at once (true) or show them as a notification (false, the default).
    /// Stored by the core so a shell can act on it while its window is hidden.
    #[serde(default)]
    pub open_links: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct FileSettingsPatch {
    /// Empty string: back to the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub receive_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub auto_accept: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[uniffi(default = None)]
    pub open_links: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct LinkReceived {
    pub from: DeviceId,
    pub text: String,
}

/// Battery, charging and network as the platform reports them (input to the `status`
/// capability; see `StatusProvider`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct LocalStatus {
    pub battery_percent: Option<u8>,
    pub charging: Option<bool>,
    pub network: Option<NetworkKind>,
}

/// Start-up configuration, supplied by the shell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct HubConfig {
    /// Folder for the key, the paired list, settings and exported logs. Created if missing.
    pub data_dir: String,
    /// What kind of device this is. The shell knows; the core does not guess.
    pub device_type: DeviceType,
    /// Name used on first run only (afterwards the stored setting wins). Empty: the host name.
    pub default_device_name: String,
    /// The shell's version, shown to other devices. Empty: the core's version.
    pub app_version: String,
    /// Fixed UDP port. 0: reuse the port from the last run if free, otherwise a random one.
    pub port: u16,
    /// Lowest level kept in the log ring and sent as `log` events.
    pub log_level: LogLevel,
    /// `tracing` filter for iroh's own messages, for example `"warn"` or `"info,iroh=debug"`.
    /// Empty means `"warn"`. Installed once per process, and only if no subscriber exists yet.
    pub iroh_log_filter: String,
    /// This device forwards its own notifications (the shell calls `notification_posted`): it
    /// announces the `notifications` capability with the `source` role. Android: true. Desktop:
    /// false for now (sink only). Default false.
    #[serde(default)]
    #[uniffi(default = false)]
    pub notification_source: bool,
    /// The platform's default folder for received files, from the shell (for example the
    /// user's Downloads folder joined with `AxiHub`). Empty: the core's own guess
    /// (`USERPROFILE`/`HOME` + `Downloads/AxiHub`; `<data_dir>/received` on Android). The user's
    /// `receive_dir` setting, when set, wins.
    #[serde(default)]
    #[uniffi(default = "")]
    pub default_receive_dir: String,
}

impl HubConfig {
    /// A configuration with defaults for everything except the data directory and type.
    pub fn new(data_dir: impl Into<String>, device_type: DeviceType) -> Self {
        HubConfig {
            data_dir: data_dir.into(),
            device_type,
            default_device_name: String::new(),
            app_version: String::new(),
            port: 0,
            log_level: LogLevel::Info,
            iroh_log_filter: String::new(),
            notification_source: false,
            default_receive_dir: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_matches_the_contract() {
        let ev = HubEvent::NearbyChanged(vec![NearbyDevice {
            id: "ab".into(),
            name: "Pixel phone".into(),
            device_type: DeviceType::Phone,
            platform: None,
            paired: false,
        }]);
        let v = serde_json::to_value(&ev).unwrap();
        assert_eq!(v["event"], "nearby_changed");
        assert_eq!(v["payload"][0]["device_type"], "phone");

        let st = DeviceStatus { battery_percent: None, charging: Some(true), network: Some(NetworkKind::NoNetwork), updated_at: 5 };
        let v = serde_json::to_value(&st).unwrap();
        assert_eq!(v["network"], "none");
        assert!(v["battery_percent"].is_null());

        let s = PairingSession {
            session_id: "x".into(),
            peer: PeerInfo { id: "ab".into(), name: "n".into(), device_type: DeviceType::Desktop },
            direction: PairingDirection::Incoming,
            method: PairingMethod::Code,
            stage: PairingStage::AwaitingConfirmation,
            code: Some("123 456".into()),
            error: None,
            expires_at: 90_000,
        };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["stage"], "awaiting_confirmation");
        assert_eq!(v["direction"], "incoming");
        assert_eq!(v["expires_at"], 90_000);
        assert_eq!(serde_json::to_value(PairingStage::Cancelled).unwrap(), "cancelled");

        let patch: SettingsPatch = serde_json::from_str(r#"{"device_name":"New"}"#).unwrap();
        assert_eq!(patch.device_name.as_deref(), Some("New"));
        assert_eq!(patch.local_network_only, None);
        assert_eq!(serde_json::to_string(&SettingsPatch::default()).unwrap(), "{}");

        let log = HubEvent::Log(LogEntry { time: 1, level: LogLevel::Warn, message: "m".into() });
        assert_eq!(serde_json::to_value(&log).unwrap()["payload"]["level"], "warn");
    }
}
