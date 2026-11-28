//! The `screen` capability: viewing (and controlling) another device's screen without adb. The
//! source's shell captures and encodes (H.264 Annex B, Opus for sound) after the user agreed; the
//! core carries the packets and the input.
//!
//! - **Starting.** The viewer sends `screen.start {session_id, request}`. The source answers
//!   `screen.state` (`awaiting_consent`, then `live` with the size, rotation, sound and control
//!   once its shell called `screen_accept`, or `ended` with the reason). One viewer per source at
//!   a time: a second request is declined as busy. A request nobody answers ends after
//!   `CONSENT_TIMEOUT`. On the viewer the session is `starting` from the source's `live` until
//!   the first video packet arrives, then `live`.
//! - **Packets** travel on one data stream per session, opened by the viewer (`screen.stream
//!   {session_id}`), in order: a 14-byte header (kind, flags, `pts_us`, length) and the data. The
//!   source's shell pushes packets (`screen_push_video`, `screen_push_audio`) into a queue that
//!   never blocks it. When the oldest queued packet is more than `MAX_BEHIND` old (the viewer or
//!   the network does not keep up), the queued video is dropped up to the next key frame (`config`
//!   packets are always kept), the shell is asked for a key frame and the bitrate is lowered
//!   (`set_bitrate`); after `RAISE_AFTER` without a drop it is raised again in steps.
//! - **Input and key-frame requests** go on the control stream (`screen.input`,
//!   `screen.keyframe`), in order, and are handed to the source's `ScreenSourceHandler` on one
//!   thread per session, in order.
//! - **Callbacks** (`ScreenPacketSink`, `ScreenSourceHandler`) run on one dedicated thread per
//!   session, never while the core holds a lock; a slow sink slows the stream (and so causes
//!   drops at the source), never the core. `ended` is the sink's last call.
//! - **Stopping.** Either side sends `screen.stop {session_id, reason}`. When the connection is
//!   lost the session waits `LOST_GRACE` for it to come back (the viewer then opens a new stream
//!   and asks for a key frame), and otherwise ends.
//! - Activity: the viewer records `screen_viewed`, the source `screen_shared`, with
//!   `detail.seconds` of the live part, when a session that was live ends.

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::bail;
use iroh::EndpointId;
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc};

use crate::{
    caps::SCREEN,
    conn::session::Session,
    error::{CoreError, Result},
    hub::Inner,
    net::short,
    protocol::{Envelope, msg},
    streams::{self, Answer},
    time::now_ms,
    types::*,
};

/// A request nobody answers on the source ends after this long.
pub const CONSENT_TIMEOUT: Duration = Duration::from_secs(60);
/// The viewer gives up a little later (the source's own answer normally comes first).
const VIEWER_TIMEOUT: Duration = Duration::from_secs(75);
/// A session whose connection is lost ends unless it is back within this long.
pub const LOST_GRACE: Duration = Duration::from_secs(10);
/// When the oldest queued packet is older than this, video is dropped up to the next key frame.
pub const MAX_BEHIND: Duration = Duration::from_millis(300);
/// The queue also counts as behind above this many bytes.
const MAX_QUEUED: usize = 32 * 1024 * 1024;
/// After a drop the bitrate goes down to this fraction (in percent), not below `MIN_BITRATE`.
const DOWN_PERCENT: i64 = 70;
/// Without a drop for this long, the bitrate goes up by `UP_PERCENT`, once per `RAISE_EVERY`,
/// up to what the viewer asked for.
pub const RAISE_AFTER: Duration = Duration::from_secs(4);
const RAISE_EVERY: Duration = Duration::from_secs(2);
const UP_PERCENT: i64 = 120;
pub const MIN_BITRATE: i32 = 250_000;
const MAX_BITRATE: i32 = 40_000_000;
/// The largest packet carried.
const MAX_PACKET: usize = 8 * 1024 * 1024;
const MAX_EVENTS: usize = 256;
const MAX_TEXT: usize = 4096;
/// Packets waiting for a viewer's sink thread.
const SINK_QUEUE: usize = 32;
const HEADER: usize = 14;
const KIND_VIDEO: u8 = 0;
const KIND_AUDIO: u8 = 1;
const FLAG_CONFIG: u8 = 1;
const FLAG_KEY: u8 = 2;

/// Receives a viewed screen's packets: a callback object, because events are too slow for video.
/// Called on one thread per session, in order, never while the core holds a lock; it should not
/// block for long (a slow sink slows the stream, and the source then drops frames).
#[uniffi::export(foreign)]
pub trait ScreenPacketSink: Send + Sync {
    /// H.264 in Annex B. A `config` packet carries SPS and PPS; a `key` packet is an IDR frame.
    /// `pts_us`: the capture time on the source's monotonic clock (only differences mean anything).
    fn video(&self, session_id: String, config: bool, key: bool, pts_us: i64, data: Vec<u8>);
    /// One Opus packet, 48 kHz stereo, on the same clock as the video.
    fn audio(&self, session_id: String, pts_us: i64, data: Vec<u8>);
    /// The session ended; the last call.
    fn ended(&self, session_id: String);
}

/// What a viewer sends back to the source's shell, given with `screen_accept`. Called on one
/// thread per session, in order.
#[uniffi::export(foreign)]
pub trait ScreenSourceHandler: Send + Sync {
    fn input(&self, session_id: String, events: Vec<ScreenInput>);
    fn keyframe_requested(&self, session_id: String);
    fn set_bitrate(&self, session_id: String, bitrate: i32);
}

/// One packet as pushed by the source's shell.
#[derive(Debug, Clone)]
pub(crate) struct Packet {
    pub audio: bool,
    pub config: bool,
    pub key: bool,
    pub pts_us: i64,
    pub data: Vec<u8>,
}

impl Packet {
    fn header(&self) -> [u8; HEADER] {
        let mut h = [0u8; HEADER];
        h[0] = if self.audio { KIND_AUDIO } else { KIND_VIDEO };
        h[1] = (if self.config { FLAG_CONFIG } else { 0 }) | (if self.key { FLAG_KEY } else { 0 });
        h[2..10].copy_from_slice(&self.pts_us.to_be_bytes());
        h[10..14].copy_from_slice(&(self.data.len() as u32).to_be_bytes());
        h
    }
}

/// The source side's queue between the shell's pushes and the data stream (see the module
/// documentation for the drop rule), on plain data so it can be tested.
#[derive(Default)]
pub(crate) struct PacketQueue {
    packets: VecDeque<(Instant, Packet)>,
    bytes: usize,
    /// Dropping video until the next key frame.
    dropping: bool,
    pub dropped: u64,
}

impl PacketQueue {
    /// Adds a packet at `now`. Returns true when this push started a drop (the caller asks for a
    /// key frame and lowers the bitrate).
    pub fn push(&mut self, p: Packet, now: Instant) -> bool {
        let behind = self.packets.front().is_some_and(|(at, _)| now.saturating_duration_since(*at) > MAX_BEHIND) || self.bytes > MAX_QUEUED;
        let mut started = false;
        if behind {
            // Everything queued that a key frame makes useless goes; `config` packets stay.
            let before = self.packets.len();
            self.packets.retain(|(_, q)| q.config);
            self.dropped += (before - self.packets.len()) as u64;
            self.bytes = self.packets.iter().map(|(_, q)| q.data.len()).sum();
            if !self.dropping {
                started = true;
            }
            self.dropping = true;
        }
        if p.audio {
            if behind {
                self.dropped += 1;
                return started;
            }
        } else if self.dropping && !p.config {
            if p.key {
                self.dropping = false;
            } else {
                self.dropped += 1;
                return started;
            }
        }
        self.bytes += p.data.len();
        self.packets.push_back((now, p));
        started
    }

    pub fn pop(&mut self) -> Option<Packet> {
        let (_, p) = self.packets.pop_front()?;
        self.bytes -= p.data.len();
        Some(p)
    }

    /// How long the oldest packet has waited.
    pub fn delay(&self, now: Instant) -> Duration {
        self.packets.front().map(|(at, _)| now.saturating_duration_since(*at)).unwrap_or_default()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.packets.len()
    }
}

/// The next bitrate after a drop (`down`) or a quiet spell (up), within the limits.
pub(crate) fn next_bitrate(current: i32, target: i32, down: bool) -> i32 {
    let c = current as i64;
    let n = if down { c * DOWN_PERCENT / 100 } else { (c * UP_PERCENT / 100).min(target as i64) };
    (n.max(MIN_BITRATE as i64).min(MAX_BITRATE as i64)) as i32
}

/// Runs calls on one thread, in order, outside every core lock.
struct CallThread {
    tx: std::sync::mpsc::Sender<Box<dyn FnOnce() + Send>>,
}

impl CallThread {
    fn spawn(name: &str) -> CallThread {
        let (tx, rx) = std::sync::mpsc::channel::<Box<dyn FnOnce() + Send>>();
        let _ = std::thread::Builder::new().name(name.into()).spawn(move || {
            while let Ok(f) = rx.recv() {
                // A failing callback must not end the thread.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
            }
        });
        CallThread { tx }
    }

    fn call(&self, f: impl FnOnce() + Send + 'static) {
        let _ = self.tx.send(Box::new(f));
    }
}

/// What the viewer's sink thread is handed.
enum SinkCall {
    Video(Packet),
    Audio(Packet),
}

struct Viewer {
    info: ScreenSession,
    peer: EndpointId,
    /// Packets for the sink thread; dropping it (with the reader's copy) ends the thread, which
    /// then calls `ended`.
    tx: Option<mpsc::Sender<SinkCall>>,
    reader: Option<tokio::task::AbortHandle>,
    since: Instant,
    live_since: Option<u64>,
    lost_at: Option<Instant>,
}

struct Shared {
    info: ScreenSession,
    peer: EndpointId,
    request: ScreenRequest,
    handler: Option<Arc<dyn ScreenSourceHandler>>,
    calls: Arc<CallThread>,
    since: Instant,
    live_since: Option<u64>,
    lost_at: Option<Instant>,
    bitrate: i32,
    target: i32,
    last_drop: Option<Instant>,
    last_raise: Instant,
    /// Bumped when the viewer opens a new stream; an older writer stops.
    generation: u64,
}

/// A source session: the queue (pushed to without the session map lock held for long) and the rest.
struct SourceSess {
    queue: Arc<Mutex<PacketQueue>>,
    wake: Arc<Notify>,
    s: Shared,
}

#[derive(Default)]
pub(crate) struct ScreenHub {
    viewers: Mutex<HashMap<String, Viewer>>,
    sources: Mutex<HashMap<String, SourceSess>>,
}


fn new_session_id() -> String {
    data_encoding::HEXLOWER.encode(&rand::random::<[u8; 12]>())
}

fn valid_session_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A request with every value inside what the core carries (0 or less: the default).
pub(crate) fn sanitized(r: &ScreenRequest) -> ScreenRequest {
    let d = ScreenRequest::default();
    ScreenRequest {
        max_size: if r.max_size <= 0 { d.max_size } else { r.max_size.clamp(320, 4096) },
        max_fps: if r.max_fps <= 0 { d.max_fps } else { r.max_fps.clamp(1, 60) },
        bitrate: if r.bitrate <= 0 { d.bitrate } else { r.bitrate.clamp(MIN_BITRATE, MAX_BITRATE) },
        audio: r.audio,
        control: r.control,
    }
}

/// Input from a viewer made safe: at most `MAX_EVENTS`, finite coordinates in 0..1, short texts.
pub(crate) fn clean_input(events: Vec<ScreenInput>) -> Vec<ScreenInput> {
    let unit = |v: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
    let notch = |v: f32| if v.is_finite() { v.clamp(-100.0, 100.0) } else { 0.0 };
    events
        .into_iter()
        .take(MAX_EVENTS)
        .filter_map(|e| match e {
            ScreenInput::Touch { action, pointer, x, y, t_ms } => {
                Some(ScreenInput::Touch { action, pointer: pointer.clamp(0, 31), x: unit(x), y: unit(y), t_ms })
            }
            ScreenInput::Scroll { x, y, dx, dy } => Some(ScreenInput::Scroll { x: unit(x), y: unit(y), dx: notch(dx), dy: notch(dy) }),
            ScreenInput::Key { key } => Some(ScreenInput::Key { key }),
            ScreenInput::Text { text } => (!text.is_empty() && text.len() <= MAX_TEXT).then_some(ScreenInput::Text { text }),
        })
        .collect()
}

fn session(id: &str, peer: &EndpointId, role: ScreenRole, state: ScreenState) -> ScreenSession {
    ScreenSession {
        id: id.to_string(),
        peer: peer.to_string(),
        role,
        state,
        width: 0,
        height: 0,
        rotation: 0,
        codec: "h264".into(),
        audio: false,
        control: ScreenControl::None,
        error: None,
        started_at: now_ms(),
    }
}

fn state_body(i: &ScreenSession) -> Value {
    json!({
        "session_id": i.id, "state": i.state, "width": i.width, "height": i.height, "rotation": i.rotation,
        "audio": i.audio, "control": i.control, "error": i.error,
    })
}

impl Inner {
    // ---------- viewer commands ----------

    /// Asks a device to share its screen. Returns at once in `requesting`.
    pub async fn screen_start(self: &Arc<Self>, device_id: &str, request: ScreenRequest, sink: Arc<dyn ScreenPacketSink>) -> Result<ScreenSession> {
        let s = self.session_for(device_id, SCREEN, CapabilityRole::Sink)?;
        if self.screen.viewers.lock().unwrap().values().any(|v| v.peer == s.peer && v.info.state != ScreenState::Ended) {
            return Err(CoreError::Failed("a screen session with that device already runs".into()));
        }
        let id = new_session_id();
        let request = sanitized(&request);
        let info = session(&id, &s.peer, ScreenRole::Viewer, ScreenState::Requesting);
        // The sink's own thread: packets in order, then `ended` when the channel closes.
        let (tx, mut rx) = mpsc::channel::<SinkCall>(SINK_QUEUE);
        let (sid, sk) = (id.clone(), sink.clone());
        std::thread::Builder::new()
            .name("axihub-screen-sink".into())
            .spawn(move || {
                while let Some(c) = rx.blocking_recv() {
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match c {
                        SinkCall::Video(p) => sk.video(sid.clone(), p.config, p.key, p.pts_us, p.data),
                        SinkCall::Audio(p) => sk.audio(sid.clone(), p.pts_us, p.data),
                    }));
                }
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sk.ended(sid.clone())));
            })
            .map_err(|e| CoreError::Failed(format!("screen thread: {e}")))?;
        self.screen.viewers.lock().unwrap().insert(
            id.clone(),
            Viewer { info: info.clone(), peer: s.peer, tx: Some(tx), reader: None, since: Instant::now(), live_since: None, lost_at: None },
        );
        if let Err(e) = s.send(msg::SCREEN_START, json!({ "session_id": id, "request": request })).await {
            self.viewer_end(&id, Some(format!("{e:#}")), false);
            return Err(CoreError::Unreachable(format!("{e:#}")));
        }
        self.ev.info(format!("[screen] asked {} to share its screen ({id})", short(&s.peer)));
        self.ev.emit(HubEvent::ScreenChanged(info.clone()));
        Ok(info)
    }

    /// Stops a session (either role): the viewer stops viewing, or the source stops sharing.
    pub async fn screen_stop(self: &Arc<Self>, session_id: &str) -> Result<()> {
        let peer = self.screen.viewers.lock().unwrap().get(session_id).map(|v| v.peer);
        match peer {
            Some(peer) => {
                self.viewer_end(session_id, None, false);
                if let Some(s) = self.live_session(&peer) {
                    let _ = s.send(msg::SCREEN_STOP, json!({ "session_id": session_id, "reason": "stopped by the viewer" })).await;
                }
                Ok(())
            }
            None if self.screen.sources.lock().unwrap().contains_key(session_id) => self.screen_end(session_id, "stopped on this device").await,
            None => Err(CoreError::not_found("no such screen session")),
        }
    }

    /// Input for a live session with control `touch`; dropped otherwise.
    pub async fn screen_input(&self, session_id: &str, events: Vec<ScreenInput>) -> Result<()> {
        let peer = {
            let v = self.screen.viewers.lock().unwrap();
            let x = v.get(session_id).ok_or_else(|| CoreError::not_found("no such screen session"))?;
            if x.info.state != ScreenState::Live || x.info.control != ScreenControl::Touch {
                return Ok(());
            }
            x.peer
        };
        let events = clean_input(events);
        if events.is_empty() {
            return Ok(());
        }
        let s = self.live_session(&peer).ok_or_else(|| CoreError::Unreachable("that device is not connected".into()))?;
        s.send(msg::SCREEN_INPUT, json!({ "session_id": session_id, "events": events }))
            .await
            .map_err(|e| CoreError::Unreachable(format!("{e:#}")))?;
        Ok(())
    }

    /// Asks the source for a key frame (after a decoder error).
    pub async fn screen_request_keyframe(&self, session_id: &str) -> Result<()> {
        let peer = self.screen.viewers.lock().unwrap().get(session_id).map(|v| v.peer).ok_or_else(|| CoreError::not_found("no such screen session"))?;
        if let Some(s) = self.live_session(&peer) {
            let _ = s.send(msg::SCREEN_KEYFRAME, json!({ "session_id": session_id })).await;
        }
        Ok(())
    }

    /// Sessions that have not ended, both roles.
    pub fn list_screen_sessions(&self) -> Vec<ScreenSession> {
        let mut out: Vec<ScreenSession> = self.screen.viewers.lock().unwrap().values().map(|v| v.info.clone()).collect();
        out.extend(self.screen.sources.lock().unwrap().values().map(|x| x.s.info.clone()));
        out.retain(|s| s.state != ScreenState::Ended);
        out.sort_by(|a, b| a.started_at.cmp(&b.started_at).then_with(|| a.id.cmp(&b.id)));
        out
    }

    /// Ends a viewer session here: the sink's thread finishes (`ended`), views are told.
    fn viewer_end(&self, id: &str, error: Option<String>, by_peer: bool) {
        let Some(mut v) = self.screen.viewers.lock().unwrap().remove(id) else { return };
        if let Some(r) = v.reader.take() {
            r.abort();
        }
        drop(v.tx.take());
        v.info.state = ScreenState::Ended;
        v.info.error = error;
        if let Some(t) = v.live_since {
            self.record_activity("screen_viewed", Some(&v.peer), &[("seconds", (now_ms().saturating_sub(t) / 1000).to_string())]);
        }
        self.ev.info(format!(
            "[screen] session {id} with {} ended{}{}",
            short(&v.peer),
            if by_peer { " by the other device" } else { "" },
            v.info.error.as_ref().map(|e| format!(": {e}")).unwrap_or_default()
        ));
        self.ev.emit(HubEvent::ScreenChanged(v.info));
    }

    // ---------- source commands ----------

    fn ensure_screen_source(&self) -> Result<()> {
        if self.offers(SCREEN, CapabilityRole::Source) {
            Ok(())
        } else {
            Err(CoreError::invalid("this device is not a screen source (start the hub with HubConfig.screen_source = true)"))
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn screen_accept(
        &self,
        session_id: &str,
        width: i32,
        height: i32,
        rotation: i32,
        audio: bool,
        control: ScreenControl,
        handler: Arc<dyn ScreenSourceHandler>,
    ) -> Result<()> {
        self.ensure_screen_source()?;
        check_geometry(width, height, rotation)?;
        let (peer, info) = {
            let mut all = self.screen.sources.lock().unwrap();
            let x = all.get_mut(session_id).ok_or_else(|| CoreError::not_found("no such screen session (it may have timed out)"))?;
            if x.s.info.state != ScreenState::AwaitingConsent {
                return Err(CoreError::invalid("the session is not waiting for an answer"));
            }
            x.s.info.state = ScreenState::Live;
            x.s.info.width = width;
            x.s.info.height = height;
            x.s.info.rotation = rotation;
            x.s.info.audio = audio && x.s.request.audio;
            x.s.info.control = if x.s.request.control { control } else { ScreenControl::None };
            x.s.handler = Some(handler);
            x.s.live_since = Some(now_ms());
            (x.s.peer, x.s.info.clone())
        };
        self.ev.info(format!("[screen] sharing this screen with {} ({width}x{height})", short(&peer)));
        self.send_screen_state(&peer, &info).await;
        self.ev.emit(HubEvent::ScreenChanged(info));
        Ok(())
    }

    pub async fn screen_decline(&self, session_id: &str, reason: &str) -> Result<()> {
        self.ensure_screen_source()?;
        let reason = if reason.trim().is_empty() { "declined" } else { reason };
        let ok = self.screen.sources.lock().unwrap().get(session_id).is_some_and(|x| x.s.info.state == ScreenState::AwaitingConsent);
        if !ok {
            return Err(CoreError::not_found("no such screen session waiting for an answer"));
        }
        self.source_end(session_id, Some(crate::notifications::cut(reason, 200)), true, None).await;
        Ok(())
    }

    /// A video packet from the shell's encoder. Never blocks for long.
    pub fn screen_push_video(self: &Arc<Self>, session_id: &str, config: bool, key: bool, pts_us: i64, data: Vec<u8>) -> Result<()> {
        self.screen_push(session_id, Packet { audio: false, config, key, pts_us, data })
    }

    pub fn screen_push_audio(self: &Arc<Self>, session_id: &str, pts_us: i64, data: Vec<u8>) -> Result<()> {
        self.screen_push(session_id, Packet { audio: true, config: false, key: false, pts_us, data })
    }

    fn screen_push(self: &Arc<Self>, session_id: &str, p: Packet) -> Result<()> {
        if p.data.is_empty() || p.data.len() > MAX_PACKET {
            return Err(CoreError::invalid(format!("a packet must be 1 byte to {MAX_PACKET} bytes")));
        }
        let (queue, wake, live) = {
            let all = self.screen.sources.lock().unwrap();
            let Some(x) = all.get(session_id) else {
                // Late packets after the end are expected from an encoder: ignored.
                return Ok(());
            };
            (x.queue.clone(), x.wake.clone(), x.s.info.state == ScreenState::Live)
        };
        if !live {
            return Ok(());
        }
        let started = queue.lock().unwrap().push(p, Instant::now());
        wake.notify_one();
        if started {
            self.screen_backoff(session_id);
        }
        Ok(())
    }

    /// The stream fell behind: ask for a key frame and lower the bitrate.
    fn screen_backoff(&self, session_id: &str) {
        let mut all = self.screen.sources.lock().unwrap();
        let Some(x) = all.get_mut(session_id) else { return };
        let Some(h) = x.s.handler.clone() else { return };
        x.s.last_drop = Some(Instant::now());
        let new = next_bitrate(x.s.bitrate, x.s.target, true);
        let lowered = new != x.s.bitrate;
        x.s.bitrate = new;
        let id = session_id.to_string();
        let h2 = h.clone();
        let id2 = id.clone();
        x.s.calls.call(move || h.keyframe_requested(id));
        if lowered {
            x.s.calls.call(move || h2.set_bitrate(id2, new));
        }
        drop(all);
        self.ev.debug(format!("[screen] {session_id}: the stream fell behind; dropping to a key frame, bitrate {new}"));
    }

    /// The device turned or resized, or what it accepts as input changed.
    pub async fn screen_source_changed(&self, session_id: &str, width: i32, height: i32, rotation: i32, control: ScreenControl) -> Result<()> {
        self.ensure_screen_source()?;
        check_geometry(width, height, rotation)?;
        let (peer, info) = {
            let mut all = self.screen.sources.lock().unwrap();
            let x = all.get_mut(session_id).ok_or_else(|| CoreError::not_found("no such screen session"))?;
            if x.s.info.state != ScreenState::Live {
                return Err(CoreError::invalid("the session is not live"));
            }
            x.s.info.width = width;
            x.s.info.height = height;
            x.s.info.rotation = rotation;
            x.s.info.control = if x.s.request.control { control } else { ScreenControl::None };
            (x.s.peer, x.s.info.clone())
        };
        self.send_screen_state(&peer, &info).await;
        self.ev.emit(HubEvent::ScreenChanged(info));
        Ok(())
    }

    /// The user stopped sharing on this device.
    pub async fn screen_end(&self, session_id: &str, reason: &str) -> Result<()> {
        if !self.screen.sources.lock().unwrap().contains_key(session_id) {
            return Err(CoreError::not_found("no such screen session"));
        }
        let reason = if reason.trim().is_empty() { "stopped on the other device" } else { reason };
        self.source_end(session_id, None, true, Some(crate::notifications::cut(reason, 200))).await;
        Ok(())
    }

    /// Ends a source session. `error`: why, for this device's view (and the viewer's when
    /// `tell_viewer` without `reason`); `reason`: what the viewer is told.
    async fn source_end(&self, id: &str, error: Option<String>, tell_viewer: bool, reason: Option<String>) {
        let Some(mut x) = self.screen.sources.lock().unwrap().remove(id) else { return };
        x.wake.notify_waiters();
        x.s.info.state = ScreenState::Ended;
        x.s.info.error = error.clone();
        if tell_viewer && let Some(s) = self.live_session(&x.s.peer) {
            let why = reason.clone().or(error.clone()).unwrap_or_else(|| "ended".into());
            let mut i = x.s.info.clone();
            i.error = Some(why.clone());
            let _ = s.send(msg::SCREEN_STATE, state_body(&i)).await;
        }
        if let Some(t) = x.s.live_since {
            self.record_activity("screen_shared", Some(&x.s.peer), &[("seconds", (now_ms().saturating_sub(t) / 1000).to_string())]);
        }
        self.ev.info(format!("[screen] sharing session {id} with {} ended{}", short(&x.s.peer), x.s.info.error.as_ref().map(|e| format!(": {e}")).unwrap_or_default()));
        self.ev.emit(HubEvent::ScreenChanged(x.s.info));
    }

    /// Ends a source session the shell did not end itself, and tells the shell (`screen_stopped`).
    async fn source_stopped(&self, id: &str, reason: &str, tell_viewer: bool) {
        if !self.screen.sources.lock().unwrap().contains_key(id) {
            return;
        }
        self.source_end(id, Some(reason.to_string()), tell_viewer, None).await;
        self.ev.emit(HubEvent::ScreenStopped(ScreenStop { session_id: id.to_string(), reason: reason.to_string() }));
    }

    async fn send_screen_state(&self, peer: &EndpointId, info: &ScreenSession) {
        if let Some(s) = self.live_session(peer) {
            let _ = s.send(msg::SCREEN_STATE, state_body(info)).await;
        }
    }

    // ---------- timers and connections ----------

    /// Ends sessions nobody answered and sessions whose connection stayed lost (the manager's tick).
    pub async fn screen_sweep(&self) {
        let now = Instant::now();
        let (unanswered, lost_src): (Vec<String>, Vec<String>) = {
            let all = self.screen.sources.lock().unwrap();
            (
                all.iter().filter(|(_, x)| x.s.info.state == ScreenState::AwaitingConsent && now.duration_since(x.s.since) >= self.timing.consent_timeout).map(|(k, _)| k.clone()).collect(),
                all.iter().filter(|(_, x)| x.s.lost_at.is_some_and(|t| now.duration_since(t) >= self.timing.lost_grace)).map(|(k, _)| k.clone()).collect(),
            )
        };
        for id in unanswered {
            self.source_stopped(&id, "no answer", true).await;
        }
        for id in lost_src {
            self.source_stopped(&id, "the connection was lost", false).await;
        }
        let (late, lost): (Vec<String>, Vec<String>) = {
            let all = self.screen.viewers.lock().unwrap();
            (
                all.iter()
                    .filter(|(_, v)| matches!(v.info.state, ScreenState::Requesting | ScreenState::AwaitingConsent) && now.duration_since(v.since) >= self.timing.consent_timeout + (VIEWER_TIMEOUT - CONSENT_TIMEOUT))
                    .map(|(k, _)| k.clone())
                    .collect(),
                all.iter().filter(|(_, v)| v.lost_at.is_some_and(|t| now.duration_since(t) >= self.timing.lost_grace)).map(|(k, _)| k.clone()).collect(),
            )
        };
        for id in late {
            self.viewer_end(&id, Some("no answer".into()), false);
        }
        for id in lost {
            self.viewer_end(&id, Some("the connection was lost".into()), false);
        }
    }

    /// The connection to a device ended: its sessions wait `LOST_GRACE` for it to come back.
    pub fn screen_peer_lost(&self, peer: &EndpointId) {
        let now = Instant::now();
        for v in self.screen.viewers.lock().unwrap().values_mut().filter(|v| v.peer == *peer) {
            v.lost_at.get_or_insert(now);
        }
        for x in self.screen.sources.lock().unwrap().values_mut().filter(|x| x.s.peer == *peer) {
            x.s.lost_at.get_or_insert(now);
        }
    }

    /// A session to a device became ready: sessions with it go on (a viewer opens a new stream and
    /// asks for a key frame).
    pub async fn screen_on_ready(self: &Arc<Self>, s: &Arc<Session>) {
        for x in self.screen.sources.lock().unwrap().values_mut().filter(|x| x.s.peer == s.peer) {
            x.s.lost_at = None;
        }
        let resume: Vec<String> = {
            let mut all = self.screen.viewers.lock().unwrap();
            all.iter_mut()
                .filter(|(_, v)| v.peer == s.peer && v.lost_at.is_some())
                .map(|(k, v)| {
                    v.lost_at = None;
                    (k.clone(), matches!(v.info.state, ScreenState::Live | ScreenState::Starting))
                })
                .filter(|(_, live)| *live)
                .map(|(k, _)| k)
                .collect()
        };
        for id in resume {
            self.ev.info(format!("[screen] {} is back; resuming session {id}", short(&s.peer)));
            self.start_reader(s, &id);
            let _ = s.send(msg::SCREEN_KEYFRAME, json!({ "session_id": id })).await;
        }
    }

    // ---------- receiving ----------

    pub async fn screen_message(self: &Arc<Self>, s: &Arc<Session>, m: Envelope) {
        let tag = short(&s.peer);
        let id = m.str("session_id").to_string();
        if !valid_session_id(&id) {
            return;
        }
        match m.ty.as_str() {
            msg::SCREEN_START => self.on_screen_start(s, &id, &m).await,
            msg::SCREEN_STATE => self.on_screen_state(s, &id, &m),
            msg::SCREEN_STOP => {
                let reason = m.body.get("reason").and_then(Value::as_str).map(|r| crate::notifications::cut(r, 200));
                let viewer = self.screen.viewers.lock().unwrap().get(&id).is_some_and(|v| v.peer == s.peer);
                let source = self.screen.sources.lock().unwrap().get(&id).is_some_and(|x| x.s.peer == s.peer);
                if viewer {
                    self.viewer_end(&id, Some(reason.unwrap_or_else(|| "stopped on the other device".into())), true);
                } else if source {
                    self.source_stopped(&id, "the viewer stopped", false).await;
                }
            }
            msg::SCREEN_INPUT | msg::SCREEN_KEYFRAME => {
                let target = {
                    let all = self.screen.sources.lock().unwrap();
                    all.get(&id).filter(|x| x.s.peer == s.peer && x.s.info.state == ScreenState::Live).and_then(|x| {
                        let control = x.s.info.control == ScreenControl::Touch;
                        x.s.handler.clone().map(|h| (h, x.s.calls.clone(), control))
                    })
                };
                let Some((h, calls, control)) = target else { return };
                if m.ty == msg::SCREEN_KEYFRAME {
                    calls.call(move || h.keyframe_requested(id));
                } else if control {
                    let events: Vec<ScreenInput> = m
                        .body
                        .get("events")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect())
                        .unwrap_or_default();
                    let events = clean_input(events);
                    if !events.is_empty() {
                        calls.call(move || h.input(id, events));
                    }
                }
            }
            other => self.ev.debug(format!("[{tag}] ignoring {other}")),
        }
    }

    /// As the source: another device asks to view this screen.
    async fn on_screen_start(self: &Arc<Self>, s: &Arc<Session>, id: &str, m: &Envelope) {
        let refuse = |why: &str| {
            let mut i = session(id, &s.peer, ScreenRole::Source, ScreenState::Ended);
            i.error = Some(why.to_string());
            state_body(&i)
        };
        if !self.cap_allowed(&s.peer, SCREEN, CapabilityRole::Source) {
            let _ = s.send(msg::SCREEN_STATE, refuse("this device does not share its screen with that device")).await;
            return;
        }
        let request: ScreenRequest = serde_json::from_value(m.body.get("request").cloned().unwrap_or_default()).unwrap_or_default();
        let request = sanitized(&request);
        let busy = {
            let all = self.screen.sources.lock().unwrap();
            if all.contains_key(id) {
                return;
            }
            !all.is_empty()
        };
        if busy {
            let _ = s.send(msg::SCREEN_STATE, refuse("busy: another device is viewing this screen")).await;
            return;
        }
        let info = {
            let mut all = self.screen.sources.lock().unwrap();
            let info = session(id, &s.peer, ScreenRole::Source, ScreenState::AwaitingConsent);
            all.insert(
                id.to_string(),
                SourceSess {
                    queue: Arc::new(Mutex::new(PacketQueue::default())),
                    wake: Arc::new(Notify::new()),
                    s: Shared {
                        info: info.clone(),
                        peer: s.peer,
                        request: request.clone(),
                        handler: None,
                        calls: Arc::new(CallThread::spawn("axihub-screen-source")),
                        since: Instant::now(),
                        live_since: None,
                        lost_at: None,
                        bitrate: request.bitrate,
                        target: request.bitrate,
                        last_drop: None,
                        last_raise: Instant::now(),
                        generation: 0,
                    },
                },
            );
            info
        };
        self.ev.info(format!("[screen] {} asks to view this screen ({id})", short(&s.peer)));
        let _ = s.send(msg::SCREEN_STATE, state_body(&info)).await;
        self.ev.emit(HubEvent::ScreenChanged(info));
        self.ev.emit(HubEvent::ScreenStartRequested(ScreenStartRequest { session_id: id.to_string(), from: s.peer.to_string(), request }));
    }

    /// As the viewer: the source's answer or a change.
    fn on_screen_state(self: &Arc<Self>, s: &Arc<Session>, id: &str, m: &Envelope) {
        let state: ScreenState = match serde_json::from_value(m.body.get("state").cloned().unwrap_or_default()) {
            Ok(st) => st,
            Err(_) => return,
        };
        let error = m.body.get("error").and_then(Value::as_str).map(|e| crate::notifications::cut(e, 200));
        if state == ScreenState::Ended {
            if self.screen.viewers.lock().unwrap().get(id).is_some_and(|v| v.peer == s.peer) {
                self.viewer_end(id, Some(error.unwrap_or_else(|| "ended".into())), true);
            }
            return;
        }
        let int = |k: &str| m.body.get(k).and_then(Value::as_i64).unwrap_or(0).clamp(0, 16_384) as i32;
        let control: ScreenControl = serde_json::from_value(m.body.get("control").cloned().unwrap_or_default()).unwrap_or(ScreenControl::None);
        let (info, open) = {
            let mut all = self.screen.viewers.lock().unwrap();
            let Some(v) = all.get_mut(id).filter(|v| v.peer == s.peer) else { return };
            let was = v.info.state;
            v.info.state = match (was, state) {
                // Live once the first packet arrives; until then the source is starting.
                (ScreenState::Live, ScreenState::Live) => ScreenState::Live,
                (_, ScreenState::Live) => ScreenState::Starting,
                (_, other) => other,
            };
            if matches!(state, ScreenState::Live) {
                v.info.width = int("width");
                v.info.height = int("height");
                let r = int("rotation");
                v.info.rotation = if [0, 90, 180, 270].contains(&r) { r } else { 0 };
                v.info.audio = m.bool("audio");
                v.info.control = control;
            }
            (v.info.clone(), state == ScreenState::Live && !matches!(was, ScreenState::Live | ScreenState::Starting))
        };
        if open {
            self.start_reader(s, id);
        }
        self.ev.emit(HubEvent::ScreenChanged(info));
    }

    /// As the viewer: opens the session's data stream and feeds its packets to the sink thread.
    fn start_reader(self: &Arc<Self>, s: &Arc<Session>, id: &str) {
        let Some(tx) = self.screen.viewers.lock().unwrap().get(id).and_then(|v| v.tx.clone()) else { return };
        let (inner, s2, id2) = (self.clone(), s.clone(), id.to_string());
        let task = self.rt.spawn(async move {
            if let Err(e) = inner.read_screen(&s2, &id2, tx).await {
                inner.ev.debug(format!("[screen] stream of {id2} ended: {e:#}"));
            }
        });
        if let Some(v) = self.screen.viewers.lock().unwrap().get_mut(id) {
            if let Some(old) = v.reader.replace(task.abort_handle()) {
                old.abort();
            }
        } else {
            task.abort();
        }
    }

    async fn read_screen(&self, s: &Session, id: &str, tx: mpsc::Sender<SinkCall>) -> anyhow::Result<()> {
        let mut f = streams::fetch(s, msg::SCREEN_STREAM, json!({ "session_id": id })).await?;
        let mut first = true;
        loop {
            let mut h = [0u8; HEADER];
            match f.recv().read_exact(&mut h).await {
                Ok(()) => {}
                Err(iroh::endpoint::ReadExactError::FinishedEarly(0)) => return Ok(()),
                Err(e) => return Err(e.into()),
            }
            let len = u32::from_be_bytes([h[10], h[11], h[12], h[13]]) as usize;
            if len == 0 || len > MAX_PACKET {
                bail!("bad packet length {len}");
            }
            let mut data = vec![0u8; len];
            f.recv().read_exact(&mut data).await?;
            let p = Packet {
                audio: h[0] == KIND_AUDIO,
                config: h[1] & FLAG_CONFIG != 0,
                key: h[1] & FLAG_KEY != 0,
                pts_us: i64::from_be_bytes(h[2..10].try_into().unwrap_or_default()),
                data,
            };
            if first && !p.audio {
                first = false;
                self.viewer_first_packet(id);
            }
            let call = if p.audio { SinkCall::Audio(p) } else { SinkCall::Video(p) };
            if tx.send(call).await.is_err() {
                return Ok(());
            }
        }
    }

    /// The first video packet arrived: the session is live.
    fn viewer_first_packet(&self, id: &str) {
        let info = {
            let mut all = self.screen.viewers.lock().unwrap();
            let Some(v) = all.get_mut(id) else { return };
            if v.info.state != ScreenState::Starting {
                return;
            }
            v.info.state = ScreenState::Live;
            v.live_since = Some(now_ms());
            v.info.clone()
        };
        self.ev.info(format!("[screen] session {id} is live"));
        self.ev.emit(HubEvent::ScreenChanged(info));
    }

    /// As the source: writes the session's packets on the stream the viewer opened.
    pub async fn serve_screen_stream(&self, s: &Arc<Session>, req: &Envelope, a: &mut Answer) -> anyhow::Result<()> {
        let id = req.str("session_id").to_string();
        let (queue, wake, my_gen) = {
            let mut all = self.screen.sources.lock().unwrap();
            let x = match all.get_mut(&id) {
                Some(x) if x.s.peer == s.peer && x.s.info.state == ScreenState::Live => x,
                _ => bail!("no such live screen session"),
            };
            x.s.generation += 1;
            (x.queue.clone(), x.wake.clone(), x.s.generation)
        };
        a.ok(json!({})).await?;
        let mut tick = tokio::time::interval(Duration::from_millis(500));
        loop {
            // Write whatever is queued.
            loop {
                // The queue's lock is released before writing.
                let next = queue.lock().unwrap().pop();
                let Some(p) = next else { break };
                a.write(&p.header()).await?;
                a.write(&p.data).await?;
            }
            let current = self.screen.sources.lock().unwrap().get(&id).is_some_and(|x| x.s.generation == my_gen && x.s.info.state == ScreenState::Live);
            if !current {
                return Ok(());
            }
            self.screen_raise(&id, &queue);
            tokio::select! {
                _ = wake.notified() => {}
                _ = tick.tick() => {}
            }
        }
    }

    /// Raises the bitrate in steps while the stream keeps up.
    fn screen_raise(&self, id: &str, queue: &Mutex<PacketQueue>) {
        let keeping_up = queue.lock().unwrap().delay(Instant::now()) < MAX_BEHIND / 3;
        let mut all = self.screen.sources.lock().unwrap();
        let Some(x) = all.get_mut(id) else { return };
        let quiet = x.s.last_drop.is_none_or(|t| t.elapsed() >= RAISE_AFTER);
        if !keeping_up || !quiet || x.s.bitrate >= x.s.target || x.s.last_raise.elapsed() < RAISE_EVERY {
            return;
        }
        let Some(h) = x.s.handler.clone() else { return };
        let new = next_bitrate(x.s.bitrate, x.s.target, false);
        x.s.bitrate = new;
        x.s.last_raise = Instant::now();
        let id = id.to_string();
        x.s.calls.call(move || h.set_bitrate(id, new));
    }
}

fn check_geometry(width: i32, height: i32, rotation: i32) -> Result<()> {
    if !(1..=16_384).contains(&width) || !(1..=16_384).contains(&height) {
        return Err(CoreError::invalid("width and height must be 1 to 16384"));
    }
    if ![0, 90, 180, 270].contains(&rotation) {
        return Err(CoreError::invalid("rotation must be 0, 90, 180 or 270"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(config: bool, key: bool, n: usize) -> Packet {
        Packet { audio: false, config, key, pts_us: 0, data: vec![0; n] }
    }

    #[test]
    fn a_queue_that_falls_behind_drops_to_the_next_key_frame_and_keeps_config() {
        let mut q = PacketQueue::default();
        let t0 = Instant::now();
        assert!(!q.push(v(true, false, 10), t0));
        assert!(!q.push(v(false, true, 100), t0));
        for _ in 0..5 {
            assert!(!q.push(v(false, false, 50), t0 + Duration::from_millis(100)));
        }
        assert_eq!(q.len(), 7);
        // 400 ms later nothing went out: the queued frames go, the config packet stays, and the
        // next delta frame is dropped too.
        assert!(q.push(v(false, false, 50), t0 + Duration::from_millis(400)), "a drop started");
        assert_eq!(q.len(), 1);
        assert!(q.pop().unwrap().config);
        assert!(!q.push(v(false, false, 50), t0 + Duration::from_millis(410)));
        assert_eq!(q.len(), 0, "still dropping");
        // A config packet is never dropped; the key frame ends the drop.
        assert!(!q.push(v(true, false, 10), t0 + Duration::from_millis(420)));
        assert!(!q.push(v(false, true, 100), t0 + Duration::from_millis(420)));
        assert!(!q.push(v(false, false, 50), t0 + Duration::from_millis(430)));
        let kinds: Vec<(bool, bool)> = std::iter::from_fn(|| q.pop()).map(|p| (p.config, p.key)).collect();
        assert_eq!(kinds, vec![(true, false), (false, true), (false, false)]);
        assert_eq!(q.dropped, 8, "six queued, the one that found the queue behind, and one more while dropping");
        // Audio is dropped while behind, kept otherwise.
        let a = Packet { audio: true, config: false, key: false, pts_us: 0, data: vec![1] };
        assert!(!q.push(a.clone(), t0 + Duration::from_secs(1)));
        assert_eq!(q.len(), 1);
    }

    #[test]
    fn the_bitrate_goes_down_on_a_drop_and_up_in_steps_to_the_target() {
        assert_eq!(next_bitrate(6_000_000, 6_000_000, true), 4_200_000);
        assert_eq!(next_bitrate(300_000, 6_000_000, true), MIN_BITRATE, "never below the minimum");
        assert_eq!(next_bitrate(4_200_000, 6_000_000, false), 5_040_000);
        assert_eq!(next_bitrate(5_500_000, 6_000_000, false), 6_000_000, "not above what the viewer asked");
    }

    #[test]
    fn requests_and_input_are_made_safe() {
        let r = sanitized(&ScreenRequest { max_size: 0, max_fps: 500, bitrate: 1, audio: true, control: false });
        assert_eq!((r.max_size, r.max_fps, r.bitrate, r.audio, r.control), (1600, 60, MIN_BITRATE, true, false));
        let many: Vec<ScreenInput> = (0..300).map(|_| ScreenInput::Key { key: ScreenKey::Back }).collect();
        assert_eq!(clean_input(many).len(), MAX_EVENTS);
        let odd = clean_input(vec![
            ScreenInput::Touch { action: TouchAction::Down, pointer: 99, x: f32::NAN, y: 7.0, t_ms: Some(5) },
            ScreenInput::Text { text: String::new() },
            ScreenInput::Text { text: "x".repeat(MAX_TEXT + 1) },
            ScreenInput::Scroll { x: 0.5, y: 0.5, dx: f32::INFINITY, dy: -1.5 },
        ]);
        assert_eq!(
            odd,
            vec![
                ScreenInput::Touch { action: TouchAction::Down, pointer: 31, x: 0.0, y: 1.0, t_ms: Some(5) },
                ScreenInput::Scroll { x: 0.5, y: 0.5, dx: 0.0, dy: -1.5 }
            ]
        );
        // The wire form of input.
        let j = serde_json::to_value(ScreenInput::Touch { action: TouchAction::Move, pointer: 0, x: 0.25, y: 0.5, t_ms: None }).unwrap();
        assert_eq!(j, serde_json::json!({"type": "touch", "action": "move", "pointer": 0, "x": 0.25, "y": 0.5}));
        let k: ScreenInput = serde_json::from_value(serde_json::json!({"type": "key", "key": "volume_up"})).unwrap();
        assert_eq!(k, ScreenInput::Key { key: ScreenKey::VolumeUp });
    }

    #[test]
    fn packet_headers() {
        let p = Packet { audio: false, config: true, key: true, pts_us: -2, data: vec![9; 300] };
        let h = p.header();
        assert_eq!((h[0], h[1]), (KIND_VIDEO, FLAG_CONFIG | FLAG_KEY));
        assert_eq!(i64::from_be_bytes(h[2..10].try_into().unwrap()), -2);
        assert_eq!(u32::from_be_bytes(h[10..14].try_into().unwrap()), 300);
    }
}
