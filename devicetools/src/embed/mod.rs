//! Embedded sessions: the device's screen as an encoded video stream, and control of the device,
//! for an app that draws the screen itself (AxiHub's own window) instead of opening scrcpy's
//! viewer.
//!
//! An [`EmbeddedSession`] pushes the bundled `scrcpy-server` to the device, starts it over adb,
//! sets up the tunnel, and then hands out:
//!
//! * the video as [`VideoItem`]s: size changes ([`VideoItem::Session`]) and encoded packets with
//!   what a decoder needs (configuration packets, key frames, timestamps). See
//!   [`EmbeddedSession::take_video`].
//! * a [`Control`] handle with typed methods for touch, mouse, keys, text, the system buttons,
//!   rotation, the clipboard and the device's screen power, in two input modes: touch (injected
//!   pointer events) and mouse (a real HID mouse and keyboard created on the device through
//!   scrcpy's UHID support). Switching modes is instant: nothing restarts.
//! * lifecycle events ([`EmbedEvent`]) and an end reason ([`EmbedEnd`]).
//!
//! It runs beside scrcpy viewer sessions ([`crate::session`]) on the same device: each server has
//! its own id, socket name and file on the device.
//!
//! Stopping closes the sockets (the server exits by itself when they close), removes the tunnel
//! (it is removed as soon as the sockets are connected anyway), and, if the server is still there
//! after a grace period, kills exactly that server by its id. Dropping the last handle stops the
//! session too.

pub(crate) mod adbwire;
pub mod keycodes;
pub mod protocol;

use crate::adb::Adb;
use crate::error::{Error, Result};
use crate::session::{InputMode, ScrcpyIssue, classify_log_line};
use adbwire::{Wire, sh_quote};
use bytes::Bytes;
use protocol::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;

// ------------------------------------------------------------------ options

/// Encoding limits for one stream. Two profiles are provided; any values the device's encoder
/// accepts work.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StreamProfile {
    /// Longest side of the video in pixels, keeping the aspect ratio. 0: the device's own size.
    pub max_size: u16,
    /// Frame rate cap. `None`: as fast as the screen changes (the device's refresh rate).
    pub max_fps: Option<f32>,
    /// Target bit rate of the encoder, bits per second.
    pub video_bit_rate: u32,
}

impl StreamProfile {
    /// For a large view of the screen (the device page): up to 1920 pixels, 60 fps, 8 Mbit/s.
    pub fn full() -> StreamProfile {
        StreamProfile { max_size: 1920, max_fps: Some(60.0), video_bit_rate: 8_000_000 }
    }

    /// For small live thumbnails (one per device on a home screen): 480 pixels on the long
    /// side, 15 fps, 0.8 Mbit/s.
    pub fn preview() -> StreamProfile {
        StreamProfile { max_size: 480, max_fps: Some(15.0), video_bit_rate: 800_000 }
    }
}

/// How the computer and the device server reach each other through adb.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TunnelMode {
    /// Reverse, falling back to forward if the device refuses reverse (scrcpy's own default).
    Auto,
    /// The computer listens, the device connects (`adb reverse`).
    Reverse,
    /// The device listens, the computer connects (`adb forward`).
    Forward,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmbedOptions {
    pub serial: String,
    pub profile: StreamProfile,
    pub video_codec: VideoCodec,
    /// A specific encoder on the device (`OMX.qcom.video.encoder.avc`, ...). `None`: the default.
    pub video_encoder: Option<String>,
    /// Forward the device's audio (Android 11 or newer). Off by default in embedded sessions.
    pub audio: bool,
    pub audio_codec: AudioCodec,
    /// Accept input. Without it the session is view-only.
    pub control: bool,
    pub input_mode: InputMode,
    /// Turn the device's display off once the session is up (it keeps mirroring). The server
    /// turns it back on when the session ends.
    pub turn_screen_off: bool,
    /// Keep the device awake while plugged in, restored at the end (changes a global setting for
    /// the length of the session, like scrcpy's `--stay-awake`).
    pub stay_awake: bool,
    /// Wake the device's screen when the session starts if it is off (scrcpy's default). Off for
    /// background previews, so showing a thumbnail never lights up a phone.
    pub power_on: bool,
    /// Turn the device's screen off when the session ends.
    pub power_off_on_close: bool,
    /// Send the device clipboard to the computer whenever it changes ([`EmbedEvent::Clipboard`]).
    /// Off by default: AxiHub syncs clipboards through its own feature, and with this on,
    /// [`Control::get_clipboard`] only answers when it presses COPY or CUT.
    pub clipboard_autosync: bool,
    /// The display to mirror. `None`: the main display.
    pub display_id: Option<u32>,
    pub tunnel: TunnelMode,
    /// Extra `key=value` server options, passed unchanged after the others.
    pub server_args: Vec<String>,
    /// How many video items may wait for the consumer. When full, frames are dropped until the
    /// next key frame and a key frame is requested.
    pub video_queue: usize,
    /// The scrcpy version the server file is (it refuses another). `None`: the bundle's version.
    pub server_version: Option<String>,
}

impl EmbedOptions {
    pub fn new(serial: impl Into<String>) -> EmbedOptions {
        EmbedOptions {
            serial: serial.into(),
            profile: StreamProfile::full(),
            video_codec: VideoCodec::H264,
            video_encoder: None,
            audio: false,
            audio_codec: AudioCodec::Opus,
            control: true,
            input_mode: InputMode::Touch,
            turn_screen_off: false,
            stay_awake: false,
            power_on: true,
            power_off_on_close: false,
            clipboard_autosync: false,
            display_id: None,
            tunnel: TunnelMode::Auto,
            server_args: Vec::new(),
            video_queue: 120,
            server_version: None,
        }
    }

    /// The low-resolution profile for thumbnails, view and control as usual, without waking the
    /// device.
    pub fn preview(serial: impl Into<String>) -> EmbedOptions {
        let mut o = EmbedOptions::new(serial);
        o.profile = StreamProfile::preview();
        o.power_on = false;
        o
    }
}

/// Timing limits of an embedded session.
#[derive(Debug, Clone)]
pub struct EmbedConfig {
    /// From the server's start until all its sockets are connected.
    pub connect_timeout: Duration,
    /// How long a stopping server gets to exit by itself before it is killed.
    pub stop_grace: Duration,
    /// Each adb round trip.
    pub adb_timeout: Duration,
}

impl Default for EmbedConfig {
    fn default() -> Self {
        EmbedConfig { connect_timeout: Duration::from_secs(15), stop_grace: Duration::from_millis(1500), adb_timeout: Duration::from_secs(10) }
    }
}

/// The server's command line: `CLASSPATH=<jar> app_process / com.genymobile.scrcpy.Server <version> key=value...`.
pub fn build_server_command(o: &EmbedOptions, jar: &str, version: &str, scid: u32, forward: bool) -> String {
    let mut a: Vec<String> = vec![
        format!("CLASSPATH={jar}"),
        "app_process".into(),
        "/".into(),
        "com.genymobile.scrcpy.Server".into(),
        version.to_string(),
        format!("scid={scid:08x}"),
        "log_level=info".into(),
        format!("video_codec={}", o.video_codec.name()),
    ];
    if o.profile.max_size > 0 {
        a.push(format!("max_size={}", o.profile.max_size));
    }
    if let Some(f) = o.profile.max_fps.filter(|f| *f > 0.0) {
        a.push(format!("max_fps={}", trim_float(f)));
    }
    a.push(format!("video_bit_rate={}", o.profile.video_bit_rate));
    if o.audio {
        a.push(format!("audio_codec={}", o.audio_codec.name()));
    } else {
        a.push("audio=false".into());
    }
    if !o.control {
        a.push("control=false".into());
    }
    if forward {
        a.push("tunnel_forward=true".into());
    }
    if o.stay_awake {
        a.push("stay_awake=true".into());
    }
    if !o.power_on {
        a.push("power_on=false".into());
    }
    if o.power_off_on_close {
        a.push("power_off_on_close=true".into());
    }
    if !o.clipboard_autosync {
        a.push("clipboard_autosync=false".into());
    }
    if let Some(d) = o.display_id {
        a.push(format!("display_id={d}"));
    }
    if let Some(e) = &o.video_encoder {
        a.push(format!("video_encoder={e}"));
    }
    a.extend(o.server_args.iter().cloned());
    a.iter().map(|s| sh_quote(s)).collect::<Vec<_>>().join(" ")
}

fn trim_float(f: f32) -> String {
    if f.fract() == 0.0 { format!("{}", f as i64) } else { format!("{f}") }
}

/// A server id in the range scrcpy uses (31 bits, never -1).
fn new_scid() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
    h.write_u128(SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    h.write_u32(std::process::id());
    (h.finish() as u32) & 0x7fff_ffff
}

/// The server's id as a pattern that matches its command line but not the shell command that
/// searches for it (`scid=[1]234abcd` does not match itself).
fn scid_pattern(scid: u32) -> String {
    let hex = format!("{scid:08x}");
    format!("scid=[{}]{}", &hex[..1], &hex[1..])
}

fn unix_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

// ------------------------------------------------------------------ public data

/// One item of the video stream, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum VideoItem {
    /// The video size from here on (sent first, then after every rotation or resize).
    Session { width: u32, height: u32, client_resized: bool },
    Packet(VideoPacket),
}

/// One encoded packet as the device's encoder produced it.
///
/// For H.264 and H.265 the data is Annex B (start codes). A `config` packet holds the parameter
/// sets (SPS/PPS) and has to reach the decoder before the next frame; a decoder that takes
/// out-of-band configuration (WebCodecs' `description`) can use it for that instead. `key_frame`
/// packets can be decoded on their own given the last configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoPacket {
    /// Counts every packet the device sent, including dropped ones, so a gap shows drops.
    pub seq: u64,
    pub config: bool,
    pub key_frame: bool,
    /// Presentation time in microseconds on the device's clock, from the start of the capture
    /// (0 for configuration packets).
    pub pts_us: u64,
    pub data: Bytes,
    /// When the packet was read from the socket, in milliseconds since the Unix epoch (this
    /// computer's clock), for latency measurements downstream.
    pub received_unix_ms: f64,
}

/// One audio packet (only with [`EmbedOptions::audio`]).
#[derive(Debug, Clone, PartialEq)]
pub struct AudioPacket {
    pub config: bool,
    pub pts_us: u64,
    pub data: Bytes,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StreamInfo {
    pub device_name: String,
    pub video_codec: VideoCodec,
    /// `None` when audio was not asked for or the device could not capture it.
    pub audio_codec: Option<AudioCodec>,
    pub tunnel: TunnelMode,
    pub millis_to_ready: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartStep {
    Pushing,
    Tunnel,
    Launching,
    Connecting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbedEndReason {
    /// [`EmbeddedSession::stop`] was called, or the last handle was dropped.
    StoppedByCaller,
    /// Something failed before the stream was up (the message says what).
    StartFailed,
    /// The device went away (cable, Wi-Fi, wireless debugging switched off).
    DeviceDisconnected,
    /// The server on the device stopped by itself (an encoder failure, for example).
    ServerExited,
    /// The stream broke while the device and the server still seemed to be there.
    ConnectionLost,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EmbedStats {
    pub video_bytes: u64,
    pub video_packets: u64,
    pub key_frames: u64,
    pub config_packets: u64,
    /// Packets thrown away because the consumer fell behind (the stream then resumes at a key frame).
    pub dropped_packets: u64,
    pub key_frame_requests: u64,
    pub audio_bytes: u64,
    pub control_messages: u64,
    /// Input dropped because the control socket was congested (never UHID create or destroy).
    pub control_dropped: u64,
    pub millis_to_ready: Option<u64>,
    pub millis_to_first_frame: Option<u64>,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmbedEnd {
    pub reason: EmbedEndReason,
    pub message: String,
    pub issues: Vec<ScrcpyIssue>,
    pub stats: EmbedStats,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum EmbedEvent {
    Starting { step: StartStep },
    Ready(StreamInfo),
    FirstFrame { millis_since_start: u64, width: u32, height: u32 },
    Resized { width: u32, height: u32 },
    InputMode { mode: InputMode },
    ScreenPower { on: bool },
    /// Whether the device's own screen is on (awake), checked when no frame has arrived for 2 s
    /// and set again when frames resume. An asleep device sends no frames, so a viewer can say
    /// "screen off" instead of waiting.
    DeviceScreen { awake: bool },
    /// The device clipboard (with autosync on), or a clipboard answer nobody was waiting for.
    Clipboard { text: String },
    /// A line the server printed.
    Log { text: String },
    Issue(ScrcpyIssue),
    Ended(EmbedEnd),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbedPhase {
    Starting,
    Ready,
    Stopping,
    Ended,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmbedStatus {
    pub phase: EmbedPhase,
    pub info: Option<StreamInfo>,
    pub width: u32,
    pub height: u32,
    pub input_mode: InputMode,
    pub screen_on: bool,
    /// The device's own screen state as last seen (`None` until known). See [`EmbedEvent::DeviceScreen`].
    #[serde(default)]
    pub device_awake: Option<bool>,
}

/// What is left on the device and in adb after a session (see [`EmbeddedSession::leftovers`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leftovers {
    /// Server processes of this session still running (their command lines).
    pub processes: Vec<String>,
    pub forwards: Vec<String>,
    pub reverses: Vec<String>,
    /// The session's server file still on the device.
    pub server_file: bool,
}

impl Leftovers {
    pub fn is_clean(&self) -> bool {
        self.processes.is_empty() && self.forwards.is_empty() && self.reverses.is_empty() && !self.server_file
    }
}

// ------------------------------------------------------------------ the shared state

struct Shared {
    id: u64,
    scid: u32,
    serial: String,
    jar: String,
    options: EmbedOptions,
    adb_port: u16,
    started: Instant,
    events: broadcast::Sender<EmbedEvent>,
    status: watch::Sender<EmbedStatus>,
    ended: watch::Sender<Option<EmbedEnd>>,
    stop_tx: mpsc::Sender<()>,
    control_tx: Mutex<Option<mpsc::Sender<ControlMessage>>>,
    video_rx: Mutex<Option<mpsc::Receiver<VideoItem>>>,
    audio_rx: Mutex<Option<mpsc::Receiver<AudioPacket>>>,
    video_taken: AtomicBool,
    /// Last session header and configuration packet, replayed to a consumer that takes the
    /// stream late.
    last_session: Mutex<Option<VideoItem>>,
    last_config: Mutex<Option<VideoPacket>>,
    stats: Mutex<EmbedStats>,
    pending_get: Mutex<VecDeque<oneshot::Sender<String>>>,
    pending_ack: Mutex<HashMap<u64, oneshot::Sender<()>>>,
    clip_seq: AtomicU64,
    hid_scroll: Mutex<(f32, f32)>,
    last_key_request: Mutex<Option<Instant>>,
    /// When the last video packet arrived (or the stream became ready).
    last_packet: Mutex<Instant>,
}

impl Shared {
    fn emit(&self, e: EmbedEvent) {
        let _ = self.events.send(e);
    }

    fn update_status(&self, f: impl FnOnce(&mut EmbedStatus)) {
        self.status.send_modify(f);
    }

    fn stats_mut<T>(&self, f: impl FnOnce(&mut EmbedStats) -> T) -> T {
        f(&mut self.stats.lock().unwrap())
    }

    /// Queues a control message. Droppable input is dropped when the socket is congested.
    fn queue_control(&self, m: ControlMessage) -> Result<()> {
        let tx = self.control_tx.lock().unwrap().clone().ok_or_else(|| Error::Session("the session is not accepting input (not ready, ended, or view-only)".into()))?;
        match tx.try_send(m) {
            Ok(()) => {
                self.stats_mut(|s| s.control_messages += 1);
                Ok(())
            }
            Err(mpsc::error::TrySendError::Full(m)) => {
                if m.droppable() {
                    self.stats_mut(|s| s.control_dropped += 1);
                    Ok(())
                } else {
                    // Rare: wait for room off the caller's thread.
                    tokio::spawn(async move {
                        let _ = tx.send(m).await;
                    });
                    Ok(())
                }
            }
            Err(mpsc::error::TrySendError::Closed(_)) => Err(Error::Session("the session has ended".into())),
        }
    }

    /// Records the device's screen state; emits an event when it changes.
    fn set_device_awake(&self, awake: bool) {
        let changed = self.status.borrow().device_awake != Some(awake);
        if changed {
            self.update_status(|s| s.device_awake = Some(awake));
            self.emit(EmbedEvent::DeviceScreen { awake });
        }
    }

    /// Asks for a key frame, at most once a second.
    fn request_key_frame(&self) {
        let mut last = self.last_key_request.lock().unwrap();
        if last.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return;
        }
        *last = Some(Instant::now());
        drop(last);
        if self.queue_control(ControlMessage::ResetVideo).is_ok() {
            self.stats_mut(|s| s.key_frame_requests += 1);
        }
    }
}

// ------------------------------------------------------------------ control

/// Sends input and commands to the device. Cheap to clone. Coordinates are pixels of the video
/// frame (as in [`VideoItem::Session`]); pass the frame size the user sees with each position.
#[derive(Clone)]
pub struct Control {
    shared: Arc<Shared>,
}

/// Pointer phases for [`Control::touch`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TouchAction {
    Down,
    Move,
    Up,
    Cancel,
}

impl Control {
    /// Sends any control message as it is.
    pub fn send(&self, m: ControlMessage) -> Result<()> {
        self.shared.queue_control(m)
    }

    /// A finger: `pointer_id` tells fingers apart (use small numbers, not the reserved
    /// [`POINTER_ID_MOUSE`] values), `pressure` is 0..1 (1 for a mouse acting as a finger).
    pub fn touch(&self, action: TouchAction, pointer_id: u64, position: Position, pressure: f32) -> Result<()> {
        let (action, pressure) = match action {
            TouchAction::Down => (MotionAction::Down, pressure),
            TouchAction::Move => (MotionAction::Move, pressure),
            TouchAction::Up => (MotionAction::Up, 0.0),
            TouchAction::Cancel => (MotionAction::Cancel, 0.0),
        };
        self.send(ControlMessage::InjectTouch { action, pointer_id, position, pressure, action_button: 0, buttons: 0 })
    }

    /// A mouse injected as a mouse (absolute position, hover, buttons) without a HID device:
    /// `buttons` are the [`buttons`] bits held after the event, `action_button` the one that
    /// changed. The server injects primary-button-only presses as a finger, like scrcpy.
    pub fn mouse(&self, action: MotionAction, position: Position, action_button: u32, buttons: u32) -> Result<()> {
        let pressure = if buttons != 0 { 1.0 } else { 0.0 };
        self.send(ControlMessage::InjectTouch { action, pointer_id: POINTER_ID_MOUSE, position, pressure, action_button, buttons })
    }

    /// A scroll at a position, in wheel notches (positive `vscroll` scrolls up, as Android's
    /// AXIS_VSCROLL).
    pub fn scroll(&self, position: Position, hscroll: f32, vscroll: f32) -> Result<()> {
        self.send(ControlMessage::InjectScroll { position, hscroll, vscroll, buttons: 0 })
    }

    /// An Android key event ([`keycodes`]; `metastate` from [`keycodes::meta`]).
    pub fn key(&self, action: KeyAction, keycode: u32, repeat: u32, metastate: u32) -> Result<()> {
        self.send(ControlMessage::InjectKeycode { action, keycode, repeat, metastate })
    }

    /// Down then up.
    pub fn press(&self, keycode: u32) -> Result<()> {
        self.key(KeyAction::Down, keycode, 0, 0)?;
        self.key(KeyAction::Up, keycode, 0, 0)
    }

    /// Types text (at most 300 bytes per call; characters the device cannot type are skipped).
    pub fn text(&self, text: &str) -> Result<()> {
        self.send(ControlMessage::InjectText { text: text.to_string() })
    }

    /// BACK, or turns the screen on if it is off (scrcpy's right click).
    pub fn back(&self) -> Result<()> {
        self.send(ControlMessage::BackOrScreenOn { action: KeyAction::Down })?;
        self.send(ControlMessage::BackOrScreenOn { action: KeyAction::Up })
    }

    pub fn home(&self) -> Result<()> {
        self.press(keycodes::HOME)
    }

    pub fn app_switch(&self) -> Result<()> {
        self.press(keycodes::APP_SWITCH)
    }

    /// The power button (turns the screen off or on, as on the device).
    pub fn power(&self) -> Result<()> {
        self.press(keycodes::POWER)
    }

    pub fn volume_up(&self) -> Result<()> {
        self.press(keycodes::VOLUME_UP)
    }

    pub fn volume_down(&self) -> Result<()> {
        self.press(keycodes::VOLUME_DOWN)
    }

    pub fn rotate(&self) -> Result<()> {
        self.send(ControlMessage::RotateDevice)
    }

    pub fn expand_notifications(&self) -> Result<()> {
        self.send(ControlMessage::ExpandNotificationPanel)
    }

    pub fn expand_settings(&self) -> Result<()> {
        self.send(ControlMessage::ExpandSettingsPanel)
    }

    pub fn collapse_panels(&self) -> Result<()> {
        self.send(ControlMessage::CollapsePanels)
    }

    /// Turns the device's own display off or on while the session keeps mirroring it. The
    /// server turns it back on when the session ends.
    pub fn set_screen_power(&self, on: bool) -> Result<()> {
        self.send(ControlMessage::SetDisplayPower { on })?;
        self.shared.update_status(|s| s.screen_on = on);
        self.shared.emit(EmbedEvent::ScreenPower { on });
        Ok(())
    }

    /// Asks the encoder for a fresh key frame (and configuration).
    pub fn request_key_frame(&self) -> Result<()> {
        self.shared.stats_mut(|s| s.key_frame_requests += 1);
        self.send(ControlMessage::ResetVideo)
    }

    /// Starts an app by package name (`+pkg` force-stops it first, as scrcpy's `--start-app`).
    pub fn start_app(&self, package: &str) -> Result<()> {
        self.send(ControlMessage::StartApp { name: package.to_string() })
    }

    /// Sets the device clipboard and waits until the device confirms it (2 s at most). With
    /// `paste` the device also pastes it into the focused field.
    pub async fn set_clipboard(&self, text: &str, paste: bool) -> Result<()> {
        let sequence = self.shared.clip_seq.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.shared.pending_ack.lock().unwrap().insert(sequence, tx);
        if let Err(e) = self.send(ControlMessage::SetClipboard { sequence, text: text.to_string(), paste }) {
            self.shared.pending_ack.lock().unwrap().remove(&sequence);
            return Err(e);
        }
        match tokio::time::timeout(Duration::from_secs(2), rx).await {
            Ok(Ok(())) => Ok(()),
            _ => {
                self.shared.pending_ack.lock().unwrap().remove(&sequence);
                Err(Error::Session("the device did not confirm the clipboard change".into()))
            }
        }
    }

    /// Reads the device clipboard (2 s at most). `copy_key` presses COPY or CUT first, which
    /// copies the selection in the focused app. With clipboard autosync on, only a COPY or CUT
    /// request is answered (the device then sends the clipboard because it changed).
    pub async fn get_clipboard(&self, copy_key: CopyKey) -> Result<String> {
        let (tx, rx) = oneshot::channel();
        self.shared.pending_get.lock().unwrap().push_back(tx);
        self.send(ControlMessage::GetClipboard { copy_key })?;
        match tokio::time::timeout(Duration::from_secs(2), rx).await {
            Ok(Ok(text)) => Ok(text),
            _ => Err(Error::Session("the device did not send its clipboard".into())),
        }
    }

    // -------------------------------------------------------------- mouse mode (HID)

    /// Relative motion of the HID mouse with the buttons held ([`hid_buttons`]). Mouse mode only.
    pub fn hid_mouse_move(&self, buttons: u8, dx: i32, dy: i32) -> Result<()> {
        for r in hid_mouse_reports(buttons, dx, dy) {
            self.send(ControlMessage::UhidInput { id: HID_ID_MOUSE, data: r.to_vec() })?;
        }
        Ok(())
    }

    /// A change of the HID mouse buttons without motion.
    pub fn hid_mouse_buttons(&self, buttons: u8) -> Result<()> {
        self.send(ControlMessage::UhidInput { id: HID_ID_MOUSE, data: hid_mouse_report(buttons, 0, 0, 0, 0).to_vec() })
    }

    /// HID wheel, in notches (positive `v` scrolls up); fractions accumulate.
    pub fn hid_mouse_scroll(&self, buttons: u8, h: f32, v: f32) -> Result<()> {
        let (hs, vs) = {
            let mut acc = self.shared.hid_scroll.lock().unwrap();
            acc.0 = (acc.0 + h).clamp(-127.0, 127.0);
            acc.1 = (acc.1 + v).clamp(-127.0, 127.0);
            let hs = acc.0.trunc();
            let vs = acc.1.trunc();
            acc.0 -= hs;
            acc.1 -= vs;
            (hs as i8, vs as i8)
        };
        if hs == 0 && vs == 0 {
            return Ok(());
        }
        self.send(ControlMessage::UhidInput { id: HID_ID_MOUSE, data: hid_mouse_report(buttons, 0, 0, vs, hs).to_vec() })
    }

    /// The HID keyboard's full state: modifiers ([`hid_mods`]) and up to six pressed key usages
    /// (HID usage page 7). Send it after every change. Mouse mode only.
    pub fn hid_keyboard(&self, modifiers: u8, keys: &[u8]) -> Result<()> {
        self.send(ControlMessage::UhidInput { id: HID_ID_KEYBOARD, data: hid_keyboard_report(modifiers, keys).to_vec() })
    }

    fn create_hid(&self) -> Result<()> {
        self.send(ControlMessage::UhidCreate {
            id: HID_ID_KEYBOARD,
            vendor_id: 0,
            product_id: 0,
            name: String::new(),
            report_desc: HID_KEYBOARD_REPORT_DESC.to_vec(),
        })?;
        self.send(ControlMessage::UhidCreate { id: HID_ID_MOUSE, vendor_id: 0, product_id: 0, name: String::new(), report_desc: HID_MOUSE_REPORT_DESC.to_vec() })
    }

    fn destroy_hid(&self) -> Result<()> {
        // Release everything first so nothing stays pressed on the device.
        let _ = self.hid_keyboard(0, &[]);
        let _ = self.hid_mouse_buttons(0);
        self.send(ControlMessage::UhidDestroy { id: HID_ID_MOUSE })?;
        self.send(ControlMessage::UhidDestroy { id: HID_ID_KEYBOARD })
    }

    /// Touch: pointer events are injected as fingers and keys as key events. Mouse: a HID mouse
    /// and keyboard are created on the device (it shows a mouse pointer; text selection works as
    /// on a computer) and removed again when switching back. Takes effect at once.
    pub fn set_input_mode(&self, mode: InputMode) -> Result<()> {
        let current = self.shared.status.borrow().input_mode;
        if current == mode {
            return Ok(());
        }
        match mode {
            InputMode::Mouse => self.create_hid()?,
            InputMode::Touch => self.destroy_hid()?,
        }
        self.shared.update_status(|s| s.input_mode = mode);
        self.shared.emit(EmbedEvent::InputMode { mode });
        Ok(())
    }

    pub fn input_mode(&self) -> InputMode {
        self.shared.status.borrow().input_mode
    }
}

// ------------------------------------------------------------------ the handle

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Starts embedded sessions.
#[derive(Clone)]
pub struct Embed {
    adb: Adb,
    config: EmbedConfig,
}

impl Adb {
    /// An [`Embed`] using this adb and the default [`EmbedConfig`].
    pub fn embed(&self) -> Embed {
        Embed { adb: self.clone(), config: EmbedConfig::default() }
    }
}

impl Embed {
    pub fn new(adb: Adb, config: EmbedConfig) -> Embed {
        Embed { adb, config }
    }

    /// Starts a session and returns at once; the server is pushed and started in the background
    /// (watch the events, or [`EmbeddedSession::wait_ready`]). Fails early only for a missing
    /// serial, an adb server that cannot be started, or a server file that cannot be read.
    pub async fn start(&self, opts: EmbedOptions) -> Result<EmbeddedSession> {
        let started = Instant::now();
        if opts.serial.trim().is_empty() {
            return Err(Error::InvalidArgument("a device serial is required".into()));
        }
        self.adb.ensure_server().await?;
        let server = tokio::fs::read(&self.adb.bundle().scrcpy_server)
            .await
            .map_err(|e| Error::io(format!("reading {}", self.adb.bundle().scrcpy_server.display()), e))?;
        let version = opts.server_version.clone().unwrap_or_else(|| server_version_of(&self.adb.bundle().version));
        let scid = new_scid();
        let jar = format!("/data/local/tmp/axihub-scrcpy-{scid:08x}.jar");
        let (events, _) = broadcast::channel(512);
        let (stop_tx, stop_rx) = mpsc::channel(4);
        let (video_tx, video_rx) = mpsc::channel(opts.video_queue.max(8));
        let (audio_tx, audio_rx) = mpsc::channel(256);
        let (status, _) = watch::channel(EmbedStatus { phase: EmbedPhase::Starting, info: None, width: 0, height: 0, input_mode: InputMode::Touch, screen_on: true, device_awake: None });
        let (ended, _) = watch::channel(None);
        let shared = Arc::new(Shared {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            scid,
            serial: opts.serial.clone(),
            jar,
            options: opts.clone(),
            adb_port: self.adb.port(),
            started,
            events,
            status,
            ended,
            stop_tx,
            control_tx: Mutex::new(None),
            video_rx: Mutex::new(Some(video_rx)),
            audio_rx: Mutex::new(if opts.audio { Some(audio_rx) } else { None }),
            video_taken: AtomicBool::new(false),
            last_session: Mutex::new(None),
            last_config: Mutex::new(None),
            stats: Mutex::new(EmbedStats::default()),
            pending_get: Mutex::new(VecDeque::new()),
            pending_ack: Mutex::new(HashMap::new()),
            clip_seq: AtomicU64::new(1),
            hid_scroll: Mutex::new((0.0, 0.0)),
            last_key_request: Mutex::new(None),
            last_packet: Mutex::new(Instant::now()),
        });
        let actor = Actor {
            shared: shared.clone(),
            wire: Wire::new(self.adb.port(), self.config.adb_timeout),
            config: self.config.clone(),
            server,
            version,
            video_tx,
            audio_tx,
        };
        tokio::spawn(actor.run(stop_rx));
        Ok(EmbeddedSession { inner: Arc::new(HandleInner { shared }) })
    }
}

/// `v5.0.1` to `5.0.1`; anything that does not look like a version falls back to the pinned one.
fn server_version_of(bundle_version: &str) -> String {
    let v = bundle_version.trim_start_matches('v');
    if v.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        v.to_string()
    } else {
        crate::bundle::PINNED_SCRCPY_VERSION.trim_start_matches('v').to_string()
    }
}

struct HandleInner {
    shared: Arc<Shared>,
}

impl Drop for HandleInner {
    fn drop(&mut self) {
        let _ = self.shared.stop_tx.try_send(());
    }
}

/// One embedded session. Clone it freely; dropping the last clone stops the session.
#[derive(Clone)]
pub struct EmbeddedSession {
    inner: Arc<HandleInner>,
}

impl EmbeddedSession {
    pub fn id(&self) -> u64 {
        self.inner.shared.id
    }

    pub fn serial(&self) -> &str {
        &self.inner.shared.serial
    }

    /// The id the server runs under on the device (shown in its command line as `scid=`).
    pub fn scid(&self) -> u32 {
        self.inner.shared.scid
    }

    pub fn options(&self) -> &EmbedOptions {
        &self.inner.shared.options
    }

    pub fn subscribe(&self) -> broadcast::Receiver<EmbedEvent> {
        self.inner.shared.events.subscribe()
    }

    pub fn status(&self) -> EmbedStatus {
        self.inner.shared.status.borrow().clone()
    }

    pub fn status_watch(&self) -> watch::Receiver<EmbedStatus> {
        self.inner.shared.status.subscribe()
    }

    pub fn stats(&self) -> EmbedStats {
        self.inner.shared.stats.lock().unwrap().clone()
    }

    pub fn control(&self) -> Control {
        Control { shared: self.inner.shared.clone() }
    }

    /// The video stream. Can be taken once. If the stream already started, the consumer first
    /// gets the current size and configuration and a key frame is requested, so it can start
    /// decoding within a frame or two.
    pub fn take_video(&self) -> Option<mpsc::Receiver<VideoItem>> {
        let rx = self.inner.shared.video_rx.lock().unwrap().take()?;
        self.inner.shared.video_taken.store(true, Ordering::SeqCst);
        if self.inner.shared.status.borrow().phase == EmbedPhase::Ready {
            self.inner.shared.request_key_frame();
        }
        Some(rx)
    }

    /// The audio stream (only with [`EmbedOptions::audio`]). Can be taken once.
    pub fn take_audio(&self) -> Option<mpsc::Receiver<AudioPacket>> {
        self.inner.shared.audio_rx.lock().unwrap().take()
    }

    /// The last size and configuration packet seen, for a consumer that joins a stream already
    /// running (pair it with [`Control::request_key_frame`]).
    pub fn current_stream_head(&self) -> (Option<VideoItem>, Option<VideoPacket>) {
        (self.inner.shared.last_session.lock().unwrap().clone(), self.inner.shared.last_config.lock().unwrap().clone())
    }

    /// Waits until the stream is up. Fails with the end message if the session ends first.
    pub async fn wait_ready(&self, timeout: Duration) -> Result<StreamInfo> {
        let mut st = self.inner.shared.status.subscribe();
        let wait = async {
            loop {
                {
                    let s = st.borrow_and_update();
                    if let Some(info) = &s.info {
                        return Ok(info.clone());
                    }
                    if s.phase == EmbedPhase::Ended {
                        break;
                    }
                }
                if st.changed().await.is_err() {
                    break;
                }
            }
            Err(Error::Session(self.wait().await.message))
        };
        tokio::time::timeout(timeout, wait).await.unwrap_or_else(|_| Err(Error::Session(format!("the stream did not start within {} s", timeout.as_secs()))))
    }

    /// Waits for the end and says why.
    pub async fn wait(&self) -> EmbedEnd {
        let mut rx = self.inner.shared.ended.subscribe();
        loop {
            if let Some(e) = rx.borrow_and_update().clone() {
                return e;
            }
            if rx.changed().await.is_err() {
                return EmbedEnd {
                    reason: EmbedEndReason::ConnectionLost,
                    message: "The session supervisor stopped unexpectedly.".into(),
                    issues: Vec::new(),
                    stats: self.stats(),
                };
            }
        }
    }

    /// Stops the session and returns once the server is gone (or was killed). Safe to call
    /// more than once.
    pub async fn stop(&self) -> EmbedEnd {
        let _ = self.inner.shared.stop_tx.try_send(());
        self.wait().await
    }

    /// Looks for anything this session left behind: its server process, a tunnel, its file.
    /// Meant for after the end (tests and diagnostics); costs three adb round trips.
    pub async fn leftovers(&self) -> Result<Leftovers> {
        let sh = &self.inner.shared;
        let wire = Wire::new(sh.adb_port, Duration::from_secs(5));
        let name = format!("scrcpy_{:08x}", sh.scid);
        let forwards = wire.forward_list().await?.lines().filter(|l| l.contains(&name)).map(String::from).collect();
        let reverses = wire.reverse_list(&sh.serial).await?.lines().filter(|l| l.contains(&name)).map(String::from).collect();
        let ps = wire
            .shell_output(&sh.serial, &format!("ps -A -o ARGS 2>/dev/null | grep -e '{}'; ls {} 2>/dev/null", scid_pattern(sh.scid), sh.jar), Duration::from_secs(5))
            .await?;
        let processes = ps.lines().filter(|l| l.contains("scid=") && !l.contains("grep")).map(|l| l.trim().to_string()).collect();
        let server_file = ps.lines().any(|l| l.trim() == sh.jar);
        Ok(Leftovers { processes, forwards, reverses, server_file })
    }
}

// ------------------------------------------------------------------ the supervisor

struct Actor {
    shared: Arc<Shared>,
    wire: Wire,
    config: EmbedConfig,
    server: Vec<u8>,
    version: String,
    video_tx: mpsc::Sender<VideoItem>,
    audio_tx: mpsc::Sender<AudioPacket>,
}

/// What the start sequence leaves behind to clean up, whatever happens.
#[derive(Default)]
struct Cleanup {
    reverse: Option<String>,
    forward: Option<String>,
    shell: Option<JoinHandle<()>>,
    pushed: bool,
}

struct Connected {
    video: TcpStream,
    audio: Option<TcpStream>,
    control: Option<TcpStream>,
    tunnel: TunnelMode,
}

enum Exit {
    Stop,
    ServerGone,
    VideoEnded(String),
    ControlEnded,
}

impl Actor {
    fn ms(&self) -> u64 {
        self.shared.started.elapsed().as_millis() as u64
    }

    fn step(&self, step: StartStep) {
        self.shared.emit(EmbedEvent::Starting { step });
    }

    async fn run(self, mut stop_rx: mpsc::Receiver<()>) {
        let mut cleanup = Cleanup::default();
        let (server_gone_tx, mut server_gone_rx) = watch::channel(false);
        let issues: Arc<Mutex<Vec<ScrcpyIssue>>> = Arc::new(Mutex::new(Vec::new()));
        let tail: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(VecDeque::new()));

        let started = {
            let start = self.start_sequence(&mut cleanup, server_gone_tx, issues.clone(), tail.clone());
            tokio::pin!(start);
            tokio::select! {
                r = &mut start => Some(r),
                _ = stop_rx.recv() => None,
            }
        };
        let connected = match started {
            None => {
                let end = self.finish(&mut cleanup, EmbedEndReason::StoppedByCaller, "Stopped before the stream was up.".into(), &issues).await;
                return self.publish_end(end);
            }
            Some(Err(e)) => {
                let detail = issues.lock().unwrap().iter().rev().find(|i| i.severity == crate::session::IssueSeverity::Error).map(|i| i.message.clone());
                let tail_text = tail.lock().unwrap().iter().cloned().collect::<Vec<_>>().join(" | ");
                let mut msg = format!("The screen stream could not start: {e}");
                if let Some(d) = detail {
                    msg.push_str(&format!(" ({d})"));
                } else if !tail_text.is_empty() && !msg.contains(&tail_text) {
                    msg.push_str(&format!(" (device said: {tail_text})"));
                }
                let end = self.finish(&mut cleanup, EmbedEndReason::StartFailed, msg, &issues).await;
                return self.publish_end(end);
            }
            Some(Ok(c)) => c,
        };

        // ---- streaming
        let Connected { video, audio, control, tunnel } = connected;
        let (control_read, control_write) = match control {
            Some(c) => {
                let (r, w) = c.into_split();
                (Some(r), Some(w))
            }
            None => (None, None),
        };
        *self.shared.last_packet.lock().unwrap() = Instant::now();
        let video_task = tokio::spawn(video_reader(self.shared.clone(), video, self.video_tx.clone()));
        let screen_task = tokio::spawn(screen_watch(self.shared.clone(), self.wire.clone()));
        let audio_task = audio.map(|a| tokio::spawn(audio_reader(self.shared.clone(), a, self.audio_tx.clone())));
        let (ctl_tx, ctl_rx) = mpsc::channel::<ControlMessage>(256);
        let writer_task = control_write.map(|w| tokio::spawn(control_writer(w, ctl_rx)));
        let reader_task = control_read.map(|r| tokio::spawn(device_reader(self.shared.clone(), r)));
        if self.shared.options.control {
            *self.shared.control_tx.lock().unwrap() = Some(ctl_tx);
        }
        let _ = tunnel;
        let control = Control { shared: self.shared.clone() };
        if self.shared.options.control {
            if self.shared.options.turn_screen_off {
                let _ = control.set_screen_power(false);
            }
            if self.shared.options.input_mode == InputMode::Mouse {
                let _ = control.set_input_mode(InputMode::Mouse);
            }
        }

        let mut video_task = video_task;
        let mut reader_task = reader_task;
        let exit = tokio::select! {
            _ = stop_rx.recv() => Exit::Stop,
            _ = server_gone_rx.wait_for(|g| *g) => Exit::ServerGone,
            r = &mut video_task => Exit::VideoEnded(r.unwrap_or_else(|e| format!("video reader failed: {e}"))),
            _ = async { match reader_task.as_mut() { Some(t) => { let _ = t.await; } None => std::future::pending::<()>().await } } => Exit::ControlEnded,
        };

        // ---- shutting down
        self.shared.update_status(|s| {
            if s.phase != EmbedPhase::Ended {
                s.phase = EmbedPhase::Stopping;
            }
        });
        if matches!(exit, Exit::Stop) && self.shared.options.control && self.shared.status.borrow().input_mode == InputMode::Mouse {
            // Leave nothing pressed. (The HID devices disappear with the server anyway.)
            let _ = control.hid_keyboard(0, &[]);
            let _ = control.hid_mouse_buttons(0);
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        *self.shared.control_tx.lock().unwrap() = None;
        // Closing every socket makes the server exit by itself.
        video_task.abort();
        screen_task.abort();
        if let Some(t) = &audio_task {
            t.abort();
        }
        if let Some(t) = &writer_task {
            t.abort();
        }
        if let Some(t) = &reader_task {
            t.abort();
        }
        let (reason, message) = match exit {
            Exit::Stop => (EmbedEndReason::StoppedByCaller, "Stopped.".to_string()),
            Exit::ServerGone | Exit::ControlEnded | Exit::VideoEnded(_) => {
                // Give the server a moment to finish its last words, then ask adb about the device.
                let _ = tokio::time::timeout(Duration::from_millis(800), server_gone_rx.wait_for(|g| *g)).await;
                let device_there = self.wire.transport(&self.shared.serial).await.is_ok();
                let last_error = issues.lock().unwrap().iter().rev().find(|i| i.severity == crate::session::IssueSeverity::Error).map(|i| i.message.clone());
                if !device_there {
                    (EmbedEndReason::DeviceDisconnected, "The device disconnected.".to_string())
                } else if *server_gone_rx.borrow() {
                    (EmbedEndReason::ServerExited, format!("The screen stream stopped on the device{}", last_error.map(|e| format!(": {e}")).unwrap_or_else(|| ".".into())))
                } else {
                    let why = match &exit {
                        Exit::VideoEnded(w) => w.clone(),
                        _ => "the control connection closed".into(),
                    };
                    (EmbedEndReason::ConnectionLost, format!("The connection to the device was lost ({why})."))
                }
            }
        };
        let end = self.finish(&mut cleanup, reason, message, &issues).await;
        self.publish_end(end);
    }

    fn publish_end(&self, end: EmbedEnd) {
        // Pending requests learn that nothing is coming.
        self.shared.pending_get.lock().unwrap().clear();
        self.shared.pending_ack.lock().unwrap().clear();
        *self.shared.control_tx.lock().unwrap() = None;
        self.shared.update_status(|s| s.phase = EmbedPhase::Ended);
        self.shared.emit(EmbedEvent::Ended(end.clone()));
        self.shared.ended.send_replace(Some(end));
    }

    /// Removes the tunnel, waits for the server to go, kills it if needed, removes its file.
    async fn finish(&self, c: &mut Cleanup, reason: EmbedEndReason, message: String, issues: &Arc<Mutex<Vec<ScrcpyIssue>>>) -> EmbedEnd {
        let serial = &self.shared.serial;
        if let Some(remote) = c.reverse.take() {
            let _ = self.wire.reverse_remove(serial, &remote).await;
        }
        if let Some(local) = c.forward.take() {
            let _ = self.wire.forward_remove(serial, &local).await;
        }
        if let Some(shell) = c.shell.take() {
            let mut shell = shell;
            let exited = tokio::time::timeout(self.config.stop_grace, &mut shell).await.is_ok();
            if !exited {
                shell.abort();
                // Exactly this server, found by its id.
                let _ = self.wire.shell_output(serial, &format!("pkill -f '{}'", scid_pattern(self.shared.scid)), Duration::from_secs(3)).await;
            }
        }
        if c.pushed {
            // The server's clean-up process deletes the file when it starts; this covers a server
            // that failed before that.
            let _ = self.wire.shell_output(serial, &format!("rm -f {}", self.shared.jar), Duration::from_secs(3)).await;
        }
        let stats = self.shared.stats.lock().unwrap().clone();
        EmbedEnd { reason, message, issues: issues.lock().unwrap().clone(), stats }
    }

    async fn start_sequence(
        &self,
        c: &mut Cleanup,
        server_gone: watch::Sender<bool>,
        issues: Arc<Mutex<Vec<ScrcpyIssue>>>,
        tail: Arc<Mutex<VecDeque<String>>>,
    ) -> Result<Connected> {
        let sh = &self.shared;
        let serial = sh.serial.clone();
        let o = &sh.options;
        // Opening the transport is also the online check: a missing, unauthorised or offline
        // device fails here with the library's usual errors.
        drop(self.wire.transport(&serial).await?);

        self.step(StartStep::Pushing);
        self.wire.push(&serial, &self.server, &sh.jar, 0o100644).await?;
        c.pushed = true;

        self.step(StartStep::Tunnel);
        let socket_name = format!("localabstract:scrcpy_{:08x}", sh.scid);
        let mut listener: Option<TcpListener> = None;
        let mut forward_port: Option<u16> = None;
        let mut tunnel = o.tunnel;
        if matches!(o.tunnel, TunnelMode::Auto | TunnelMode::Reverse) {
            let l = TcpListener::bind(("127.0.0.1", 0)).await.map_err(|e| Error::io("listening for the device", e))?;
            let port = l.local_addr().map_err(|e| Error::io("listening for the device", e))?.port();
            match self.wire.reverse(&serial, &socket_name, &format!("tcp:{port}")).await {
                Ok(()) => {
                    c.reverse = Some(socket_name.clone());
                    listener = Some(l);
                    tunnel = TunnelMode::Reverse;
                }
                Err(e) if o.tunnel == TunnelMode::Reverse => return Err(e),
                Err(_) => {}
            }
        }
        if listener.is_none() {
            let port = self.wire.forward(&serial, "tcp:0", &socket_name).await?.ok_or_else(|| Error::Adb("adb did not say which port it forwarded".into()))?;
            c.forward = Some(format!("tcp:{port}"));
            forward_port = Some(port);
            tunnel = TunnelMode::Forward;
        }

        self.step(StartStep::Launching);
        let cmd = build_server_command(o, &sh.jar, &self.version, sh.scid, forward_port.is_some());
        let shell = self.wire.shell(&serial, &cmd).await?;
        c.shell = Some(tokio::spawn(server_output(sh.clone(), shell, server_gone.clone(), issues, tail)));
        let mut gone = server_gone.subscribe();

        self.step(StartStep::Connecting);
        let count = 1 + o.audio as usize + o.control as usize;
        let connect = async {
            let mut sockets = Vec::with_capacity(count);
            if let Some(l) = &listener {
                for _ in 0..count {
                    let (s, _) = l.accept().await.map_err(|e| Error::io("accepting the device's connection", e))?;
                    let _ = s.set_nodelay(true);
                    sockets.push(s);
                }
            } else if let Some(port) = forward_port {
                // The device listens only once the server runs; a connection made before that is
                // accepted by adb and closed at once, which the dummy byte reveals.
                let first = loop {
                    let mut s = TcpStream::connect(("127.0.0.1", port)).await.map_err(|e| Error::io("connecting to the device", e))?;
                    let mut b = [0u8; 1];
                    match s.read(&mut b).await {
                        Ok(1) => break s,
                        _ => tokio::time::sleep(Duration::from_millis(100)).await,
                    }
                };
                let _ = first.set_nodelay(true);
                sockets.push(first);
                for _ in 1..count {
                    let s = TcpStream::connect(("127.0.0.1", port)).await.map_err(|e| Error::io("connecting to the device", e))?;
                    let _ = s.set_nodelay(true);
                    sockets.push(s);
                }
            }
            Ok::<_, Error>(sockets)
        };
        let mut sockets = tokio::select! {
            r = tokio::time::timeout(self.config.connect_timeout, connect) => match r {
                Ok(r) => r?,
                Err(_) => return Err(Error::Session(format!("the device did not connect within {} s", self.config.connect_timeout.as_secs()))),
            },
            _ = gone.wait_for(|g| *g) => return Err(Error::Session("the server on the device stopped before connecting".into())),
        };
        // Connected: the tunnel is no longer needed (and must not outlive the session).
        if let Some(remote) = c.reverse.take() {
            let _ = self.wire.reverse_remove(&serial, &remote).await;
        }
        if let Some(local) = c.forward.take() {
            let _ = self.wire.forward_remove(&serial, &local).await;
        }

        let mut video = sockets.remove(0);
        let mut audio = if o.audio { Some(sockets.remove(0)) } else { None };
        let control = if o.control { Some(sockets.remove(0)) } else { None };

        let head = async {
            let mut name = [0u8; DEVICE_NAME_FIELD_LENGTH];
            video.read_exact(&mut name).await.map_err(|e| Error::io("reading the device name", e))?;
            let device_name = parse_device_name(&name);
            let codec = match StreamStart::from_u32(read_u32(&mut video).await.map_err(|e| Error::Session(format!("reading the video codec: {e}")))?) {
                StreamStart::Codec(id) => VideoCodec::from_id(id).ok_or_else(|| Error::Session(format!("the device sent an unknown video codec 0x{id:08x}")))?,
                StreamStart::Disabled => return Err(Error::Session("the device did not start the video".into())),
                StreamStart::ConfigError => return Err(Error::Session("the device could not configure the video encoder".into())),
            };
            let mut audio_codec = None;
            if let Some(a) = audio.as_mut() {
                match StreamStart::from_u32(read_u32(a).await.map_err(|e| Error::Session(format!("reading the audio codec: {e}")))?) {
                    StreamStart::Codec(id) => audio_codec = AudioCodec::from_id(id),
                    StreamStart::Disabled => {}
                    StreamStart::ConfigError => return Err(Error::Session("the device could not configure audio".into())),
                }
            }
            Ok::<_, Error>((device_name, codec, audio_codec))
        };
        let (device_name, video_codec, audio_codec) = tokio::time::timeout(self.config.connect_timeout, head)
            .await
            .map_err(|_| Error::Session("the device connected but sent nothing".into()))??;
        if o.audio && audio_codec.is_none() {
            let issue = ScrcpyIssue {
                severity: crate::session::IssueSeverity::Warning,
                message: "The device could not capture its audio; the session continues without sound.".into(),
                hint: Some("Audio forwarding needs Android 11 or newer.".into()),
                raw: String::new(),
            };
            self.shared.emit(EmbedEvent::Issue(issue));
            audio = None;
        }
        let info = StreamInfo { device_name, video_codec, audio_codec, tunnel, millis_to_ready: self.ms() };
        self.shared.stats_mut(|s| s.millis_to_ready = Some(info.millis_to_ready));
        self.shared.update_status(|s| {
            s.phase = EmbedPhase::Ready;
            s.info = Some(info.clone());
        });
        self.shared.emit(EmbedEvent::Ready(info));
        Ok(Connected { video, audio, control, tunnel })
    }
}

/// Reads what the server prints until it exits; turns its warnings and errors into issues.
async fn server_output(sh: Arc<Shared>, shell: TcpStream, gone: watch::Sender<bool>, issues: Arc<Mutex<Vec<ScrcpyIssue>>>, tail: Arc<Mutex<VecDeque<String>>>) {
    let mut lines = BufReader::new(shell);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match lines.read_until(b'\n', &mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let line = String::from_utf8_lossy(&buf).trim_end().to_string();
                if line.is_empty() {
                    continue;
                }
                {
                    let mut t = tail.lock().unwrap();
                    t.push_back(line.clone());
                    while t.len() > 4 {
                        t.pop_front();
                    }
                }
                if let Some(issue) = classify_log_line(&line) {
                    let mut all = issues.lock().unwrap();
                    if !all.iter().any(|i| i.message == issue.message) {
                        all.push(issue.clone());
                        sh.emit(EmbedEvent::Issue(issue));
                    }
                }
                sh.emit(EmbedEvent::Log { text: line });
            }
        }
    }
    let _ = gone.send(true);
}

async fn video_reader(sh: Arc<Shared>, stream: TcpStream, tx: mpsc::Sender<VideoItem>) -> String {
    let mut r = BufReader::with_capacity(256 * 1024, stream);
    let mut seq: u64 = 0;
    // After a drop, nothing but configuration and session items until the next key frame.
    let mut waiting_key = false;
    let mut first_frame = true;
    loop {
        let item = match read_stream_item(&mut r, true).await {
            Ok(i) => i,
            Err(ReadError::Eof) => return "the video stream ended".into(),
            Err(e) => return format!("video stream: {e}"),
        };
        match item {
            StreamItem::Session { width, height, client_resized } => {
                let changed = {
                    let st = sh.status.borrow();
                    st.width != width || st.height != height
                };
                sh.update_status(|s| {
                    s.width = width;
                    s.height = height;
                });
                sh.stats_mut(|s| {
                    s.width = width;
                    s.height = height;
                });
                let it = VideoItem::Session { width, height, client_resized };
                *sh.last_session.lock().unwrap() = Some(it.clone());
                if changed && !first_frame {
                    sh.emit(EmbedEvent::Resized { width, height });
                }
                // Size changes are rare and must not be lost.
                let _ = tokio::time::timeout(Duration::from_secs(1), tx.send(it)).await;
            }
            StreamItem::Packet { config, key_frame, pts_us, data } => {
                seq += 1;
                let len = data.len() as u64;
                let p = VideoPacket { seq, config, key_frame, pts_us, data: Bytes::from(data), received_unix_ms: unix_ms() };
                *sh.last_packet.lock().unwrap() = Instant::now();
                if !config && sh.status.borrow().device_awake == Some(false) {
                    sh.set_device_awake(true);
                }
                sh.stats_mut(|s| {
                    s.video_bytes += len;
                    s.video_packets += 1;
                    if config {
                        s.config_packets += 1;
                    }
                    if key_frame {
                        s.key_frames += 1;
                    }
                });
                if config {
                    *sh.last_config.lock().unwrap() = Some(p.clone());
                    let _ = tokio::time::timeout(Duration::from_secs(1), tx.send(VideoItem::Packet(p))).await;
                    continue;
                }
                if first_frame {
                    first_frame = false;
                    let ms = sh.started.elapsed().as_millis() as u64;
                    sh.stats_mut(|s| s.millis_to_first_frame = Some(ms));
                    let (w, h) = {
                        let st = sh.status.borrow();
                        (st.width, st.height)
                    };
                    sh.emit(EmbedEvent::FirstFrame { millis_since_start: ms, width: w, height: h });
                }
                if waiting_key && !key_frame {
                    sh.stats_mut(|s| s.dropped_packets += 1);
                    continue;
                }
                match tx.try_send(VideoItem::Packet(p)) {
                    Ok(()) => waiting_key = false,
                    Err(mpsc::error::TrySendError::Full(_)) => {
                        sh.stats_mut(|s| s.dropped_packets += 1);
                        waiting_key = true;
                        if sh.video_taken.load(Ordering::SeqCst) {
                            sh.request_key_frame();
                        }
                    }
                    Err(mpsc::error::TrySendError::Closed(_)) => {
                        // Nobody listens any more; keep reading so the device is not blocked.
                    }
                }
            }
        }
    }
}

/// While no frame arrives for 2 s, asks the device whether its screen is on (at most every 3 s).
async fn screen_watch(sh: Arc<Shared>, wire: Wire) {
    let mut last_query: Option<Instant> = None;
    loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let quiet = sh.last_packet.lock().unwrap().elapsed() >= Duration::from_secs(2);
        if !quiet || last_query.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
            continue;
        }
        last_query = Some(Instant::now());
        let Ok(out) = wire.shell_output(&sh.serial, "dumpsys power | grep -m1 mWakefulness=", Duration::from_secs(3)).await else { continue };
        if let Some(awake) = parse_wakefulness(&out) {
            // A frame may have arrived while asking: frames win.
            let still_quiet = sh.last_packet.lock().unwrap().elapsed() >= Duration::from_secs(2);
            if still_quiet || awake {
                sh.set_device_awake(awake);
            }
        }
    }
}

/// `mWakefulness=Awake` -> true; `Asleep`, `Dozing`, `Dreaming` -> false.
pub fn parse_wakefulness(dumpsys: &str) -> Option<bool> {
    let v = dumpsys.lines().find_map(|l| l.trim().strip_prefix("mWakefulness="))?.trim();
    match v {
        "Awake" => Some(true),
        "Asleep" | "Dozing" | "Dreaming" => Some(false),
        _ => None,
    }
}

async fn audio_reader(sh: Arc<Shared>, stream: TcpStream, tx: mpsc::Sender<AudioPacket>) {
    let mut r = BufReader::new(stream);
    loop {
        match read_stream_item(&mut r, false).await {
            Ok(StreamItem::Packet { config, pts_us, data, .. }) => {
                sh.stats_mut(|s| s.audio_bytes += data.len() as u64);
                let _ = tx.try_send(AudioPacket { config, pts_us, data: Bytes::from(data) });
            }
            Ok(StreamItem::Session { .. }) => {}
            Err(_) => break,
        }
    }
}

async fn control_writer(mut w: OwnedWriteHalf, mut rx: mpsc::Receiver<ControlMessage>) {
    let mut buf = Vec::with_capacity(4096);
    while let Some(m) = rx.recv().await {
        buf.clear();
        m.encode_into(&mut buf);
        // Coalesce whatever else is already queued into one write.
        while buf.len() < 64 * 1024 {
            match rx.try_recv() {
                Ok(m) => m.encode_into(&mut buf),
                Err(_) => break,
            }
        }
        if w.write_all(&buf).await.is_err() {
            break;
        }
    }
    let _ = w.shutdown().await;
}

async fn device_reader(sh: Arc<Shared>, mut r: OwnedReadHalf) {
    let mut buf: Vec<u8> = Vec::with_capacity(4096);
    let mut chunk = vec![0u8; 16 * 1024];
    loop {
        let n = match r.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        buf.extend_from_slice(&chunk[..n]);
        loop {
            match parse_device_message(&buf) {
                Ok(Some((m, used))) => {
                    buf.drain(..used);
                    match m {
                        DeviceMessage::Clipboard { text } => {
                            let waiting = sh.pending_get.lock().unwrap().pop_front();
                            match waiting {
                                Some(tx) => {
                                    let _ = tx.send(text);
                                }
                                None => sh.emit(EmbedEvent::Clipboard { text }),
                            }
                        }
                        DeviceMessage::AckClipboard { sequence } => {
                            if let Some(tx) = sh.pending_ack.lock().unwrap().remove(&sequence) {
                                let _ = tx.send(());
                            }
                        }
                        DeviceMessage::UhidOutput { .. } => {}
                    }
                }
                Ok(None) => break,
                Err(_) => return,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_command_for_the_defaults() {
        let o = EmbedOptions::new("SER");
        let c = build_server_command(&o, "/data/local/tmp/x.jar", "5.0.1", 0x0123abcd, false);
        assert_eq!(
            c,
            "CLASSPATH=/data/local/tmp/x.jar app_process / com.genymobile.scrcpy.Server 5.0.1 scid=0123abcd log_level=info video_codec=h264 max_size=1920 max_fps=60 video_bit_rate=8000000 audio=false clipboard_autosync=false"
        );
    }

    #[test]
    fn server_command_for_every_option() {
        let mut o = EmbedOptions::preview("SER");
        o.profile.max_fps = Some(12.5);
        o.audio = true;
        o.control = false;
        o.stay_awake = true;
        o.power_off_on_close = true;
        o.clipboard_autosync = true;
        o.display_id = Some(2);
        o.video_encoder = Some("c2.android.avc.encoder".into());
        o.server_args = vec!["video_codec_options=profile=1".into(), "crop=a b".into()];
        let c = build_server_command(&o, "/j", "5.0.1", 1, true);
        for want in [
            "scid=00000001",
            "max_size=480",
            "max_fps=12.5",
            "video_bit_rate=800000",
            "audio_codec=opus",
            "control=false",
            "tunnel_forward=true",
            "stay_awake=true",
            "power_on=false",
            "power_off_on_close=true",
            "display_id=2",
            "video_encoder=c2.android.avc.encoder",
            "video_codec_options=profile=1",
            "'crop=a b'",
        ] {
            assert!(c.contains(want), "missing {want} in {c}");
        }
        assert!(!c.contains("audio=false"));
        assert!(!c.contains("clipboard_autosync"));
        let mut native = EmbedOptions::new("S");
        native.profile = StreamProfile { max_size: 0, max_fps: None, video_bit_rate: 1 };
        let c = build_server_command(&native, "/j", "5.0.1", 1, false);
        assert!(!c.contains("max_size") && !c.contains("max_fps"));
    }

    #[test]
    fn scids_are_31_bit_and_differ() {
        let a = new_scid();
        let b = new_scid();
        assert!(a <= 0x7fff_ffff && b <= 0x7fff_ffff);
        assert_ne!(a, b);
        assert_eq!(scid_pattern(0x0123abcd), "scid=[0]123abcd");
    }

    #[test]
    fn wakefulness() {
        assert_eq!(parse_wakefulness("  mWakefulness=Awake\n"), Some(true));
        assert_eq!(parse_wakefulness("  mWakefulness=Dozing"), Some(false));
        assert_eq!(parse_wakefulness("mWakefulness=Asleep"), Some(false));
        assert_eq!(parse_wakefulness("nothing"), None);
    }

    #[test]
    fn server_version_from_the_bundle() {
        assert_eq!(server_version_of("v5.0.1"), "5.0.1");
        assert_eq!(server_version_of("5.0.1"), "5.0.1");
        assert_eq!(server_version_of("unknown"), crate::bundle::PINNED_SCRCPY_VERSION.trim_start_matches('v'));
    }
}
