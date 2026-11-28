//! Live screens inside the app: embedded sessions (`axihub_devicetools::embed`) delivered to the
//! web view over a local WebSocket, with input carried back on the same socket.
//!
//! **Why a WebSocket.** Measured on this PC (see the desktop README, "Live screens: delivery
//! path"): Tauri's IPC channel turns every message over 1 KB into a script evaluation plus a
//! fetch through the IPC protocol, which on WebView2 costs milliseconds per message and copies
//! the data twice; a custom URI scheme cannot stream (Tauri 2 answers each request with one whole
//! body). A WebSocket on 127.0.0.1 hands binary frames straight to the web view's network stack
//! (WebView2 and WebKitGTK both support it) and carries input back without an IPC call per
//! pointer move.
//!
//! **Security.** The server listens on 127.0.0.1 only, on a port the OS picks, and accepts a
//! connection only with the random 128-bit token of this run in the URL and an Origin that is
//! the app's own (or no Origin, which browsers always send, so a web page cannot connect
//! without it). The token reaches the UI only through `screen_live_start`.
//!
//! **Streams.** One embedded session per (device, profile): `full` for a large view, `preview`
//! for thumbnails (480 px, 15 fps, does not wake the device). Any number of sockets can watch
//! one stream; each gets the current size and configuration on joining and a fresh key frame.
//! A stream nobody has watched for 20 s is stopped.
//!
//! Wire format (server to web view), binary frames, little-endian, 32-byte header:
//!
//! ```text
//! 0      u8   kind: 1 session (size), 2 configuration, 3 key frame, 4 frame
//! 1..4        reserved
//! 4..8   u32  packet sequence number (session: width)
//! 8..16  f64  presentation time, µs (session: u32 height, u32 flags)
//! 16..24 f64  when the shell read it from the device socket, Unix ms
//! 24..32 f64  when the shell queued it for this socket, Unix ms
//! 32..        payload (Annex B for H.264)
//! ```
//!
//! Text frames carry JSON both ways: status from the server (`hello`, `status`, `ended`,
//! `clipboard`, `pong`, `error`), input from the web view (see [`Input`]).

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axihub_devicetools::embed::protocol::{CopyKey, KeyAction, Position};
use axihub_devicetools::embed::{EmbedEvent, EmbedOptions, EmbedPhase, EmbeddedSession, TouchAction, VideoItem, VideoPacket};
use axihub_devicetools::InputMode;
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::Message;

use super::{Reply, ScreenError, ScreenState};

pub const LIVE_CHANGED: &str = "screen_live_changed";

/// A stream with no viewer for this long is stopped.
const IDLE_STOP: Duration = Duration::from_secs(20);
/// Per viewer: how many frames may wait to be written before the viewer skips to a key frame.
const VIEWER_QUEUE: usize = 90;

fn unix_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveProfile {
    Full,
    Preview,
}

/// What the UI is told about a stream (`screen_live_start`, `screen_live_list`, and the
/// `screen_live_changed` event, which carries the whole list).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiveView {
    pub stream_id: String,
    pub device_id: String,
    pub profile: LiveProfile,
    /// `starting`, `ready`, `stopping` or `ended`.
    pub phase: EmbedPhase,
    pub width: u32,
    pub height: u32,
    pub input_mode: InputMode,
    pub screen_on: bool,
    /// The device's own screen: on, off (asleep: no frames come), or not known yet.
    pub device_awake: Option<bool>,
    pub device_name: Option<String>,
    pub viewers: usize,
    /// How the stream ended (`stopped_by_caller`, `start_failed`, `device_disconnected`, ...).
    pub end_reason: Option<axihub_devicetools::EmbedEndReason>,
    pub end_message: Option<String>,
    pub millis_to_first_frame: Option<u64>,
    /// `opus`, `aac`, `flac`, `raw`, or null when the stream has no sound.
    pub audio_codec: Option<axihub_devicetools::embed::protocol::AudioCodec>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveStart {
    /// `ws://127.0.0.1:<port>/live/<stream_id>?token=...`: give it to the player.
    pub url: String,
    pub stream: LiveView,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LiveOptions {
    pub input_mode: Option<InputMode>,
    pub turn_screen_off: Option<bool>,
    /// Override the profile's numbers (the test page uses these).
    pub max_size: Option<u16>,
    pub max_fps: Option<f32>,
    pub video_bit_rate: Option<u32>,
    /// Wake the device's screen at start. Default: yes for `full`, no for `preview`.
    pub power_on: Option<bool>,
    /// Turn the device's screen off when the stream stops (for a device that was asleep).
    pub power_off_on_close: Option<bool>,
    /// Forward the device's sound (Opus, Android 11 or newer). Off by default. Only one capture of
    /// a device's sound works at a time, so a pop-out viewer window with sound competes for it.
    pub audio: Option<bool>,
    /// Debug builds only, with an `adb:<serial>` device id: use the adb server on this port
    /// instead of the app's (the fake device used to test live screens without a phone).
    pub debug_adb_port: Option<u16>,
}

struct Viewer {
    id: u64,
    tx: mpsc::Sender<Out>,
    /// Lost frames: nothing but configuration and size until the next key frame.
    waiting_key: bool,
}

enum Out {
    Binary(Bytes),
    Text(String),
}

struct Stream {
    id: String,
    device_id: String,
    profile: LiveProfile,
    session: EmbeddedSession,
    viewers: Vec<Viewer>,
    last_viewer_left: Option<Instant>,
    end: Option<axihub_devicetools::EmbedEnd>,
    /// The audio configuration packet (OpusHead), for viewers that join later.
    audio_config: Option<Bytes>,
}

pub struct LiveHub {
    app: AppHandle,
    token: String,
    server: tokio::sync::OnceCell<SocketAddr>,
    streams: Mutex<HashMap<String, Stream>>,
    /// Held while a stream is looked up and started, so two simultaneous starts for the same
    /// device and profile give one stream.
    start_lock: tokio::sync::Mutex<()>,
    next_viewer: std::sync::atomic::AtomicU64,
    last_emitted: Mutex<Option<Vec<LiveView>>>,
}

/// Tauri managed state.
pub struct LiveState(pub Arc<LiveHub>);

pub fn init(app: &AppHandle) {
    let mut t = [0u8; 16];
    // A failure leaves zeros, which would make the token guessable: refuse to serve then.
    let ok = getrandom::fill(&mut t).is_ok();
    let token = if ok { t.iter().map(|b| format!("{b:02x}")).collect() } else { String::new() };
    app.manage(LiveState(Arc::new(LiveHub {
        app: app.clone(),
        token,
        server: tokio::sync::OnceCell::new(),
        streams: Mutex::new(HashMap::new()),
        start_lock: tokio::sync::Mutex::new(()),
        next_viewer: std::sync::atomic::AtomicU64::new(1),
        last_emitted: Mutex::new(None),
    })));
}

fn stream_key(device_id: &str, profile: LiveProfile) -> String {
    let p = match profile {
        LiveProfile::Full => "full",
        LiveProfile::Preview => "preview",
    };
    // Device ids are hex (or `adb:<serial>` in debug builds); keep the id URL-safe.
    let safe: String = device_id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    format!("{safe}.{p}")
}

impl LiveHub {
    fn view_of(s: &Stream) -> LiveView {
        let st = s.session.status();
        LiveView {
            stream_id: s.id.clone(),
            device_id: s.device_id.clone(),
            profile: s.profile,
            phase: st.phase,
            width: st.width,
            height: st.height,
            input_mode: st.input_mode,
            screen_on: st.screen_on,
            device_awake: st.device_awake,
            device_name: st.info.map(|i| i.device_name),
            viewers: s.viewers.len(),
            end_reason: s.end.as_ref().map(|e| e.reason),
            end_message: s.end.as_ref().map(|e| e.message.clone()),
            millis_to_first_frame: s.session.stats().millis_to_first_frame,
            audio_codec: s.session.status().info.and_then(|i| i.audio_codec),
        }
    }

    pub fn list(&self) -> Vec<LiveView> {
        let mut v: Vec<LiveView> = self.streams.lock().unwrap().values().map(Self::view_of).collect();
        v.sort_by(|a, b| a.stream_id.cmp(&b.stream_id));
        v
    }

    fn emit(&self) {
        let list = self.list();
        {
            let mut last = self.last_emitted.lock().unwrap();
            if last.as_ref() == Some(&list) {
                return;
            }
            *last = Some(list.clone());
        }
        let _ = self.app.emit(LIVE_CHANGED, &list);
    }

    pub(crate) async fn server_addr(self: &Arc<Self>) -> Reply<SocketAddr> {
        if self.token.is_empty() {
            return Err(ScreenError::new("failed", "No secure random token is available, so live screens are off."));
        }
        let hub = self.clone();
        self.server
            .get_or_try_init(|| async move {
                let l = TcpListener::bind(("127.0.0.1", 0)).await.map_err(|e| ScreenError::new("failed", format!("could not open the live-screen socket: {e}")))?;
                let addr = l.local_addr().map_err(|e| ScreenError::new("failed", e.to_string()))?;
                tauri::async_runtime::spawn(async move {
                    loop {
                        let Ok((s, _)) = l.accept().await else { break };
                        let _ = s.set_nodelay(true);
                        let hub = hub.clone();
                        tauri::async_runtime::spawn(async move { hub.serve(s).await });
                    }
                });
                Ok(addr)
            })
            .await
            .copied()
    }

    pub(crate) fn url(&self, addr: SocketAddr, stream_id: &str) -> String {
        format!("ws://{addr}/live/{stream_id}?token={}", self.token)
    }

    /// Starts (or reuses) the stream of a device in a profile.
    pub async fn start(self: &Arc<Self>, device_id: &str, profile: LiveProfile, o: LiveOptions) -> Reply<LiveStart> {
        let addr = self.server_addr().await?;
        // A device shown without debugging (`basic.rs`): a pop-out window joins that stream.
        if let Some((key, v)) = super::basic::running_stream(&self.app, device_id) {
            let stream = LiveView {
                stream_id: key.clone(),
                device_id: v.device_id,
                profile,
                phase: if v.phase == "ready" { EmbedPhase::Ready } else { EmbedPhase::Starting },
                width: v.width,
                height: v.height,
                input_mode: InputMode::Touch,
                screen_on: true,
                device_awake: Some(true),
                device_name: None,
                viewers: v.viewers,
                end_reason: None,
                end_message: None,
                millis_to_first_frame: None,
                audio_codec: v.audio_codec.map(|_| axihub_devicetools::embed::protocol::AudioCodec::Opus),
            };
            return Ok(LiveStart { url: self.url(addr, &key), stream });
        }
        let key = stream_key(device_id, profile);
        let _starting = self.start_lock.lock().await;
        {
            let mut streams = self.streams.lock().unwrap();
            if let Some(s) = streams.get(&key) {
                if s.end.is_none() && s.session.status().phase != EmbedPhase::Ended {
                    if let Some(mode) = o.input_mode {
                        let _ = s.session.control().set_input_mode(mode);
                    }
                    return Ok(LiveStart { url: self.url(addr, &key), stream: Self::view_of(s) });
                }
                streams.remove(&key);
            }
        }
        let screen = self.app.state::<ScreenState>().0.clone();
        let (adb, serial) = match (o.debug_adb_port, super::test_serial(device_id)) {
            (Some(port), Some(serial)) if cfg!(debug_assertions) => {
                let bundle = screen.bundle().ok_or_else(|| ScreenError::new("no_tools", "The Android tools are not downloaded yet."))?;
                (axihub_devicetools::Adb::new(bundle, axihub_devicetools::AdbOptions { port, ..Default::default() }), serial.to_string())
            }
            _ => screen.online_serial(device_id)?,
        };
        let mut opts = match profile {
            LiveProfile::Full => EmbedOptions::new(serial),
            LiveProfile::Preview => EmbedOptions::preview(serial),
        };
        if let Some(v) = o.max_size {
            opts.profile.max_size = v;
        }
        if let Some(v) = o.max_fps {
            opts.profile.max_fps = if v > 0.0 { Some(v) } else { None };
        }
        if let Some(v) = o.video_bit_rate {
            opts.profile.video_bit_rate = v;
        }
        if let Some(v) = o.power_on {
            opts.power_on = v;
        }
        if let Some(v) = o.power_off_on_close {
            opts.power_off_on_close = v;
        }
        opts.input_mode = o.input_mode.unwrap_or(InputMode::Touch);
        opts.audio = o.audio.unwrap_or(false);
        opts.turn_screen_off = o.turn_screen_off.unwrap_or(false);
        let session = adb.embed().start(opts).await.map_err(ScreenError::from)?;
        let video = session.take_video();
        let audio = session.take_audio();
        let stream = Stream {
            id: key.clone(),
            device_id: device_id.to_string(),
            profile,
            session: session.clone(),
            viewers: Vec::new(),
            last_viewer_left: Some(Instant::now()),
            end: None,
            audio_config: None,
        };
        let view = Self::view_of(&stream);
        self.streams.lock().unwrap().insert(key.clone(), stream);
        self.emit();
        if let Some(video) = video {
            let hub = self.clone();
            let k = key.clone();
            let sid = session.id();
            tauri::async_runtime::spawn(async move { hub.pump(k, sid, video).await });
        }
        if let Some(audio) = audio {
            let hub = self.clone();
            let k = key.clone();
            let sid = session.id();
            tauri::async_runtime::spawn(async move { hub.pump_audio(k, sid, audio).await });
        }
        let hub = self.clone();
        let k = key.clone();
        tauri::async_runtime::spawn(async move { hub.follow(k, session).await });
        Ok(LiveStart { url: self.url(addr, &key), stream: view })
    }

    pub async fn stop(&self, stream_id: &str) -> Reply<()> {
        if stream_id.starts_with(super::basic::PREFIX) {
            super::basic::stop(&self.app, stream_id).await;
            return Ok(());
        }
        let session = self.streams.lock().unwrap().get(stream_id).map(|s| s.session.clone());
        if let Some(s) = session {
            s.stop().await;
        }
        Ok(())
    }

    pub async fn stop_all(&self) {
        let sessions: Vec<EmbeddedSession> = self.streams.lock().unwrap().values().map(|s| s.session.clone()).collect();
        let stops = sessions.iter().map(|s| s.stop());
        let _ = tokio::time::timeout(Duration::from_secs(5), super::futures_join_all(stops)).await;
    }

    /// Follows a session's events: status changes reach the UI and the viewers; idle streams stop.
    async fn follow(self: Arc<Self>, key: String, session: EmbeddedSession) {
        let mut events = session.subscribe();
        let mut idle = tokio::time::interval(Duration::from_secs(2));
        idle.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let end = loop {
            tokio::select! {
                e = events.recv() => match e {
                    Ok(EmbedEvent::Ended(end)) => break end,
                    Ok(EmbedEvent::Ready(_)) | Ok(EmbedEvent::FirstFrame { .. }) | Ok(EmbedEvent::Resized { .. }) | Ok(EmbedEvent::InputMode { .. }) | Ok(EmbedEvent::ScreenPower { .. }) | Ok(EmbedEvent::DeviceScreen { .. }) => {
                        self.emit();
                        self.broadcast_status(&key);
                    }
                    Ok(EmbedEvent::Clipboard { text }) => {
                        self.broadcast_text(&key, serde_json::json!({ "type": "clipboard", "text": text }).to_string());
                    }
                    Ok(EmbedEvent::Issue(issue)) => {
                        crate::phase2::report(&self.app, "screen-live", format!("{key}: {}", issue.message));
                    }
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => self.emit(),
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break session.wait().await,
                },
                _ = idle.tick() => {
                    let stale = {
                        let s = self.streams.lock().unwrap();
                        s.get(&key).is_some_and(|s| s.session.id() == session.id() && s.viewers.is_empty() && s.last_viewer_left.is_some_and(|t| t.elapsed() >= IDLE_STOP))
                    };
                    if stale {
                        let s = session.clone();
                        tauri::async_runtime::spawn(async move { s.stop().await; });
                    }
                }
            }
        };
        let text = serde_json::json!({ "type": "ended", "reason": end.reason, "message": end.message }).to_string();
        self.broadcast_text(&key, text);
        {
            let mut streams = self.streams.lock().unwrap();
            if let Some(s) = streams.get_mut(&key) {
                if s.session.id() == session.id() {
                    s.end = Some(end);
                    // Viewers' queues close; their sockets finish after the "ended" message.
                    s.viewers.clear();
                }
            }
        }
        self.emit();
        // Ended streams stay listed for a while so the UI can show why, then go.
        tokio::time::sleep(Duration::from_secs(60)).await;
        let mut streams = self.streams.lock().unwrap();
        if streams.get(&key).is_some_and(|s| s.session.id() == session.id()) {
            streams.remove(&key);
        }
        drop(streams);
        self.emit();
    }

    fn status_text(s: &Stream) -> String {
        let v = Self::view_of(s);
        serde_json::json!({ "type": "status", "stream": v }).to_string()
    }

    fn broadcast_status(&self, key: &str) {
        let streams = self.streams.lock().unwrap();
        if let Some(s) = streams.get(key) {
            let t = Self::status_text(s);
            for v in &s.viewers {
                let _ = v.tx.try_send(Out::Text(t.clone()));
            }
        }
    }

    fn broadcast_text(&self, key: &str, text: String) {
        let streams = self.streams.lock().unwrap();
        if let Some(s) = streams.get(key) {
            for v in &s.viewers {
                let _ = v.tx.try_send(Out::Text(text.clone()));
            }
        }
    }

    /// Reads the session's video and hands each item to every viewer.
    async fn pump(self: Arc<Self>, key: String, session_id: u64, mut video: mpsc::Receiver<VideoItem>) {
        while let Some(item) = video.recv().await {
            let (frame, key_frame, must_deliver) = match &item {
                VideoItem::Session { width, height, client_resized } => (encode_session(*width, *height, *client_resized), false, true),
                VideoItem::Packet(p) => (encode_packet(p), p.key_frame, p.config),
            };
            let mut need_key = false;
            {
                let mut streams = self.streams.lock().unwrap();
                // Only while this session is still the stream's (a restarted stream has a new one).
                let Some(s) = streams.get_mut(&key).filter(|s| s.session.id() == session_id) else { break };
                for v in s.viewers.iter_mut() {
                    if v.waiting_key && !key_frame && !must_deliver {
                        continue;
                    }
                    match v.tx.try_send(Out::Binary(frame.clone())) {
                        Ok(()) => {
                            if key_frame {
                                v.waiting_key = false;
                            }
                        }
                        Err(mpsc::error::TrySendError::Full(_)) => {
                            v.waiting_key = true;
                            need_key = true;
                        }
                        Err(mpsc::error::TrySendError::Closed(_)) => {}
                    }
                }
                if need_key {
                    let _ = s.session.control().request_key_frame();
                }
            }
        }
    }

    /// Hands each audio packet to every viewer (dropped for a viewer that is behind: audio
    /// packets are independent, and the player's buffer copes with a gap).
    async fn pump_audio(self: Arc<Self>, key: String, session_id: u64, mut audio: mpsc::Receiver<axihub_devicetools::AudioPacket>) {
        while let Some(p) = audio.recv().await {
            let frame = encode_audio(&p);
            let mut streams = self.streams.lock().unwrap();
            let Some(s) = streams.get_mut(&key).filter(|s| s.session.id() == session_id) else { break };
            if p.config {
                s.audio_config = Some(frame.clone());
            }
            for v in &s.viewers {
                let _ = v.tx.try_send(Out::Binary(frame.clone()));
            }
        }
    }

    /// Checks the handshake: path, token, origin. Returns the stream id.
    fn check_request(&self, req: &Request) -> Result<String, &'static str> {
        let path = req.uri().path();
        let query = req.uri().query().unwrap_or("");
        let token_ok = query.split('&').any(|kv| kv.strip_prefix("token=").is_some_and(|t| constant_time_eq(t.as_bytes(), self.token.as_bytes())));
        if !token_ok {
            return Err("bad token");
        }
        let origin = req.headers().get("origin").and_then(|o| o.to_str().ok());
        if !origin.is_none_or(origin_allowed) {
            return Err("origin not allowed");
        }
        if path == "/bench" && cfg!(debug_assertions) {
            return Ok("#bench".into());
        }
        path.strip_prefix("/live/").map(|s| s.to_string()).filter(|s| !s.is_empty()).ok_or("unknown path")
    }

    // The handshake callback's error type is tungstenite's (`ErrorResponse`), large by design.
    #[allow(clippy::result_large_err)]
    async fn serve(self: Arc<Self>, s: TcpStream) {
        let mut target: Result<String, &'static str> = Err("no request");
        let mut query = String::new();
        let callback = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
            target = self.check_request(req);
            query = req.uri().query().unwrap_or("").to_string();
            match &target {
                Ok(_) => Ok(resp),
                Err(why) => {
                    let mut r = ErrorResponse::new(Some(why.to_string()));
                    *r.status_mut() = tokio_tungstenite::tungstenite::http::StatusCode::FORBIDDEN;
                    Err(r)
                }
            }
        };
        let Ok(ws) = tokio_tungstenite::accept_hdr_async(s, callback).await else { return };
        let Ok(stream_id) = target else { return };
        if stream_id == "#bench" {
            return bench_ws(ws, &query).await;
        }
        if stream_id.starts_with(super::basic::PREFIX) {
            return super::basic::viewer(self.app.clone(), ws, stream_id).await;
        }
        self.viewer(ws, stream_id).await;
    }

    async fn viewer(self: Arc<Self>, ws: tokio_tungstenite::WebSocketStream<TcpStream>, key: String) {
        let (mut sink, mut source) = ws.split();
        let (tx, mut rx) = mpsc::channel::<Out>(VIEWER_QUEUE);
        let id = self.next_viewer.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // Join: hello, the current size and configuration, then a fresh key frame.
        let joined = {
            let mut streams = self.streams.lock().unwrap();
            match streams.get_mut(&key) {
                Some(s) if s.end.is_none() => {
                    let hello = serde_json::json!({ "type": "hello", "stream": Self::view_of(s), "server_time": unix_ms() }).to_string();
                    let _ = tx.try_send(Out::Text(hello));
                    let (head, config) = s.session.current_stream_head();
                    if let Some(VideoItem::Session { width, height, client_resized }) = head {
                        let _ = tx.try_send(Out::Binary(encode_session(width, height, client_resized)));
                    }
                    if let Some(c) = config {
                        let _ = tx.try_send(Out::Binary(encode_packet(&c)));
                    }
                    if let Some(a) = &s.audio_config {
                        let _ = tx.try_send(Out::Binary(a.clone()));
                    }
                    let _ = s.session.control().request_key_frame();
                    s.viewers.push(Viewer { id, tx: tx.clone(), waiting_key: true });
                    s.last_viewer_left = None;
                    Some(s.session.clone())
                }
                _ => None,
            }
        };
        let Some(session) = joined else {
            let _ = sink.send(Message::Text(serde_json::json!({ "type": "error", "message": "That screen stream is not running." }).to_string().into())).await;
            let _ = sink.close().await;
            return;
        };
        drop(tx);
        self.emit();
        // Every viewer learns the new viewer count.
        self.broadcast_status(&key);
        let control = session.control();
        loop {
            tokio::select! {
                out = rx.recv() => match out {
                    Some(Out::Binary(b)) => {
                        // Stamp when the frame left for this socket (bytes 24..32).
                        let mut v = b.to_vec();
                        if v.len() >= 32 {
                            v[24..32].copy_from_slice(&unix_ms().to_le_bytes());
                        }
                        if sink.send(Message::Binary(v.into())).await.is_err() { break; }
                    }
                    Some(Out::Text(t)) => {
                        let ended = t.contains("\"type\":\"ended\"");
                        if sink.send(Message::Text(t.into())).await.is_err() { break; }
                        if ended { break; }
                    }
                    None => break,
                },
                msg = source.next() => match msg {
                    Some(Ok(Message::Text(t))) => {
                        if let Some(reply) = handle_input(&control, t.as_str()).await {
                            if sink.send(Message::Text(reply.into())).await.is_err() { break; }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    Some(Ok(_)) => {}
                },
            }
        }
        let _ = sink.close().await;
        {
            let mut streams = self.streams.lock().unwrap();
            if let Some(s) = streams.get_mut(&key) {
                s.viewers.retain(|v| v.id != id);
                if s.viewers.is_empty() {
                    s.last_viewer_left = Some(Instant::now());
                }
            }
        }
        self.broadcast_status(&key);
        self.emit();
    }
}

fn origin_allowed(o: &str) -> bool {
    // WebView2 (Windows), WebKitGTK (Linux), and the Vite dev server in debug builds.
    o == "http://tauri.localhost" || o == "https://tauri.localhost" || o == "tauri://localhost" || (cfg!(debug_assertions) && (o == "http://localhost:1420" || o == "http://127.0.0.1:1420"))
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub const KIND_SESSION: u8 = 1;
pub const KIND_CONFIG: u8 = 2;
pub const KIND_KEY: u8 = 3;
pub const KIND_FRAME: u8 = 4;
/// Audio configuration (OpusHead for Opus) and audio packets.
pub const KIND_AUDIO_CONFIG: u8 = 5;
pub const KIND_AUDIO: u8 = 6;
pub const HEADER: usize = 32;

pub fn encode_session(width: u32, height: u32, client_resized: bool) -> Bytes {
    let mut v = vec![0u8; HEADER];
    v[0] = KIND_SESSION;
    v[4..8].copy_from_slice(&width.to_le_bytes());
    v[8..12].copy_from_slice(&height.to_le_bytes());
    v[12..16].copy_from_slice(&(client_resized as u32).to_le_bytes());
    v[16..24].copy_from_slice(&unix_ms().to_le_bytes());
    Bytes::from(v)
}

pub fn encode_audio(p: &axihub_devicetools::AudioPacket) -> Bytes {
    let mut v = Vec::with_capacity(HEADER + p.data.len());
    v.push(if p.config { KIND_AUDIO_CONFIG } else { KIND_AUDIO });
    v.extend_from_slice(&[0, 0, 0]);
    v.extend_from_slice(&0u32.to_le_bytes());
    v.extend_from_slice(&(p.pts_us as f64).to_le_bytes());
    v.extend_from_slice(&unix_ms().to_le_bytes());
    v.extend_from_slice(&0f64.to_le_bytes());
    v.extend_from_slice(&p.data);
    Bytes::from(v)
}

pub fn encode_packet(p: &VideoPacket) -> Bytes {
    let mut v = Vec::with_capacity(HEADER + p.data.len());
    v.push(if p.config {
        KIND_CONFIG
    } else if p.key_frame {
        KIND_KEY
    } else {
        KIND_FRAME
    });
    v.extend_from_slice(&[0, 0, 0]);
    v.extend_from_slice(&(p.seq as u32).to_le_bytes());
    v.extend_from_slice(&(p.pts_us as f64).to_le_bytes());
    v.extend_from_slice(&p.received_unix_ms.to_le_bytes());
    v.extend_from_slice(&0f64.to_le_bytes());
    v.extend_from_slice(&p.data);
    Bytes::from(v)
}

/// Input from the web view (text frames, JSON, tagged by `t`). Positions are pixels of the video
/// frame with the frame size the player is showing (`w`, `h`).
#[derive(Debug, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Input {
    Touch { a: TouchAction, id: u64, x: i32, y: i32, w: u16, h: u16, p: Option<f32> },
    Scroll { x: i32, y: i32, w: u16, h: u16, hs: f32, vs: f32 },
    Key { a: KeyAction, code: u32, repeat: Option<u32>, meta: Option<u32> },
    Text { s: String },
    /// HID mouse (mouse mode): buttons held and relative motion.
    HidMouse { b: u8, dx: i32, dy: i32 },
    HidScroll { b: u8, hs: f32, vs: f32 },
    /// HID keyboard (mouse mode): modifiers and pressed key usages.
    HidKeys { m: u8, k: Vec<u8> },
    /// `back`, `home`, `app_switch`, `power`, `volume_up`, `volume_down`, `menu`, `rotate`,
    /// `notifications`, `settings`, `collapse`, `key_frame`.
    Action { name: String },
    ScreenPower { on: bool },
    Mode { mode: InputMode },
    ClipboardSet { id: u32, text: String, paste: Option<bool> },
    ClipboardGet { id: u32, copy: Option<CopyKey> },
    Ping { c: f64 },
}

/// Applies one input message. Returns a reply for the ones that have one.
pub async fn handle_input(c: &axihub_devicetools::Control, text: &str) -> Option<String> {
    let input: Input = match serde_json::from_str(text) {
        Ok(i) => i,
        Err(e) => return Some(serde_json::json!({ "type": "error", "message": format!("bad input message: {e}") }).to_string()),
    };
    let pos = |x: i32, y: i32, w: u16, h: u16| Position { x, y, frame_width: w, frame_height: h };
    let r = match input {
        Input::Touch { a, id, x, y, w, h, p } => c.touch(a, id, pos(x, y, w, h), p.unwrap_or(1.0)),
        Input::Scroll { x, y, w, h, hs, vs } => c.scroll(pos(x, y, w, h), hs, vs),
        Input::Key { a, code, repeat, meta } => c.key(a, code, repeat.unwrap_or(0), meta.unwrap_or(0)),
        Input::Text { s } => c.text(&s),
        Input::HidMouse { b, dx, dy } => c.hid_mouse_move(b, dx, dy),
        Input::HidScroll { b, hs, vs } => c.hid_mouse_scroll(b, hs, vs),
        Input::HidKeys { m, k } => c.hid_keyboard(m, &k),
        Input::Action { name } => match name.as_str() {
            "back" => c.back(),
            "home" => c.home(),
            "app_switch" => c.app_switch(),
            "power" => c.power(),
            "volume_up" => c.volume_up(),
            "volume_down" => c.volume_down(),
            "menu" => c.press(axihub_devicetools::embed::keycodes::MENU),
            "rotate" => c.rotate(),
            "notifications" => c.expand_notifications(),
            "settings" => c.expand_settings(),
            "collapse" => c.collapse_panels(),
            "key_frame" => c.request_key_frame(),
            other => return Some(serde_json::json!({ "type": "error", "message": format!("unknown action {other}") }).to_string()),
        },
        Input::ScreenPower { on } => c.set_screen_power(on),
        Input::Mode { mode } => c.set_input_mode(mode),
        Input::ClipboardSet { id, text, paste } => {
            let r = c.set_clipboard(&text, paste.unwrap_or(false)).await;
            return Some(serde_json::json!({ "type": "clipboard_set", "id": id, "ok": r.is_ok(), "error": r.err().map(|e| e.to_string()) }).to_string());
        }
        Input::ClipboardGet { id, copy } => {
            let r = c.get_clipboard(copy.unwrap_or(CopyKey::None)).await;
            return Some(match r {
                Ok(text) => serde_json::json!({ "type": "clipboard_get", "id": id, "ok": true, "text": text }),
                Err(e) => serde_json::json!({ "type": "clipboard_get", "id": id, "ok": false, "error": e.to_string() }),
            }
            .to_string());
        }
        Input::Ping { c: client } => return Some(serde_json::json!({ "type": "pong", "c": client, "s": unix_ms() }).to_string()),
    };
    r.err().map(|e| serde_json::json!({ "type": "error", "message": e.to_string() }).to_string())
}

// ------------------------------------------------------------------ delivery benchmark (debug builds)

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct BenchSpec {
    pub size: usize,
    pub count: u32,
    pub interval_ms: u64,
}

fn bench_message(seq: u32, size: usize) -> Vec<u8> {
    let mut v = vec![0xA5u8; size.max(16)];
    v[0..4].copy_from_slice(&seq.to_le_bytes());
    v[8..16].copy_from_slice(&unix_ms().to_le_bytes());
    v
}

fn parse_bench_query(q: &str) -> BenchSpec {
    let get = |k: &str| q.split('&').find_map(|kv| kv.strip_prefix(&format!("{k}="))).and_then(|v| v.parse::<u64>().ok());
    BenchSpec { size: get("size").unwrap_or(30_000) as usize, count: get("count").unwrap_or(300) as u32, interval_ms: get("interval").unwrap_or(16) }
}

async fn bench_ws(ws: tokio_tungstenite::WebSocketStream<TcpStream>, query: &str) {
    let spec = parse_bench_query(query);
    let (mut sink, mut source) = ws.split();
    let mut tick = tokio::time::interval(Duration::from_millis(spec.interval_ms.max(1)));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Burst);
    for seq in 0..spec.count {
        if spec.interval_ms > 0 {
            tick.tick().await;
        }
        if sink.send(Message::Binary(bench_message(seq, spec.size).into())).await.is_err() {
            return;
        }
    }
    let _ = sink.send(Message::Text("done".into())).await;
    // Wait for the page to close.
    while let Some(Ok(m)) = source.next().await {
        if let Message::Close(_) = m {
            break;
        }
    }
}

/// The same messages through a Tauri IPC channel, for comparison with the WebSocket.
pub async fn bench_channel(channel: tauri::ipc::Channel<tauri::ipc::InvokeResponseBody>, spec: BenchSpec) -> Result<(), String> {
    let mut tick = tokio::time::interval(Duration::from_millis(spec.interval_ms.max(1)));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Burst);
    for seq in 0..spec.count {
        if spec.interval_ms > 0 {
            tick.tick().await;
        }
        channel.send(tauri::ipc::InvokeResponseBody::Raw(bench_message(seq, spec.size))).map_err(|e| e.to_string())?;
    }
    Ok(())
}

// ------------------------------------------------------------------ commands

use tauri::State;

/// Starts the live screen of a paired Android device (or reuses the one already running for
/// that device and profile) and returns the WebSocket URL for the player. `device_id` may be
/// `adb:<serial>` in debug builds, like the other screen commands.
#[tauri::command(rename_all = "snake_case")]
pub async fn screen_live_start(live: State<'_, LiveState>, device_id: String, profile: LiveProfile, options: Option<LiveOptions>) -> Reply<LiveStart> {
    live.0.clone().start(&device_id, profile, options.unwrap_or_default()).await
}

/// Stops a live screen. Its viewers get an `ended` message.
#[tauri::command(rename_all = "snake_case")]
pub async fn screen_live_stop(live: State<'_, LiveState>, stream_id: String) -> Reply<()> {
    live.0.clone().stop(&stream_id).await
}

/// Every live screen (running, and ended ones for a minute so the UI can say why).
#[tauri::command(rename_all = "snake_case")]
pub fn screen_live_list(live: State<'_, LiveState>) -> Vec<LiveView> {
    live.0.list()
}

fn debug_only() -> Reply<()> {
    if cfg!(debug_assertions) {
        Ok(())
    } else {
        Err(ScreenError::new("not_available", "Only in debug builds."))
    }
}

/// Debug builds: the benchmark WebSocket's URL (it sends `count` binary messages of `size`
/// bytes every `interval_ms`, each stamped with its send time).
#[tauri::command(rename_all = "snake_case")]
pub async fn dev_live_bench_url(live: State<'_, LiveState>, size: usize, count: u32, interval_ms: u64) -> Reply<String> {
    debug_only()?;
    let addr = live.0.clone().server_addr().await?;
    Ok(format!("ws://{addr}/bench?token={}&size={size}&count={count}&interval={interval_ms}", live.0.token))
}

/// Debug builds: the same messages through a Tauri IPC channel.
#[tauri::command(rename_all = "snake_case")]
pub async fn dev_live_bench_channel(on_message: tauri::ipc::Channel<tauri::ipc::InvokeResponseBody>, size: usize, count: u32, interval_ms: u64) -> Reply<()> {
    debug_only()?;
    bench_channel(on_message, BenchSpec { size, count, interval_ms }).await.map_err(|e| ScreenError::new("failed", e))
}

/// Debug builds: the screen lab's results, written to `<AXIHUB_DATA_DIR or temp>/screen-lab-report.json`
/// so a test run can read them.
#[tauri::command(rename_all = "snake_case")]
pub fn dev_lab_report(report: serde_json::Value) -> Reply<String> {
    debug_only()?;
    let dir = std::env::var("AXIHUB_DATA_DIR").ok().filter(|d| !d.trim().is_empty()).map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let path = dir.join("screen-lab-report.json");
    std::fs::write(&path, serde_json::to_vec_pretty(&report).unwrap_or_default()).map_err(|e| ScreenError::new("failed", e.to_string()))?;
    eprintln!("axihub: screen-lab: report written to {}", path.display());
    Ok(path.display().to_string())
}

pub const LAB_WINDOW: &str = "screen-lab";

/// Debug builds: opens (or focuses) the screen lab window.
#[tauri::command(rename_all = "snake_case")]
pub fn dev_open_screen_lab(app: AppHandle) -> Reply<()> {
    debug_only()?;
    open_lab(&app).map_err(|e| ScreenError::new("failed", e))
}

pub fn open_lab(app: &AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(LAB_WINDOW) {
        let _ = w.show();
        let _ = w.set_focus();
        return Ok(());
    }
    tauri::WebviewWindowBuilder::new(app, LAB_WINDOW, tauri::WebviewUrl::App("screen-lab.html".into()))
        .title("AxiHub screen lab (debug)")
        .inner_size(1180.0, 980.0)
        .build()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Debug builds: the automatic plan in `AXIHUB_SCREEN_LAB_AUTO` (JSON), or null.
#[tauri::command(rename_all = "snake_case")]
pub fn dev_lab_plan() -> Reply<Option<serde_json::Value>> {
    debug_only()?;
    Ok(std::env::var("AXIHUB_SCREEN_LAB_AUTO").ok().and_then(|v| serde_json::from_str(&v).ok()))
}

/// Debug builds: CPU time used so far by this process and by its web view processes (its
/// descendants), for the lab's CPU measurement: `{ app_ms, webview_ms, processes, cores }`.
#[tauri::command(rename_all = "snake_case")]
pub fn dev_cpu_times() -> Reply<serde_json::Value> {
    debug_only()?;
    Ok(cpu::times())
}

mod cpu {
    #[cfg(windows)]
    pub fn times() -> serde_json::Value {
        use windows::Win32::Foundation::{CloseHandle, FILETIME};
        use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
        use windows::Win32::System::Threading::{GetCurrentProcessId, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
        fn ms(pid: u32) -> f64 {
            unsafe {
                let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return 0.0 };
                let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
                let ok = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u).is_ok();
                let _ = CloseHandle(h);
                if !ok {
                    return 0.0;
                }
                let t = |f: FILETIME| (((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64) as f64 / 10_000.0;
                t(k) + t(u)
            }
        }
        let me = unsafe { GetCurrentProcessId() };
        let mut parent_of: Vec<(u32, u32)> = Vec::new();
        unsafe {
            if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
                let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
                if Process32FirstW(snap, &mut e).is_ok() {
                    loop {
                        parent_of.push((e.th32ProcessID, e.th32ParentProcessID));
                        if Process32NextW(snap, &mut e).is_err() {
                            break;
                        }
                    }
                }
                let _ = CloseHandle(snap);
            }
        }
        let mut family = vec![me];
        let mut i = 0;
        while i < family.len() {
            let p = family[i];
            for (pid, ppid) in &parent_of {
                if *ppid == p && *pid != 0 && !family.contains(pid) {
                    family.push(*pid);
                }
            }
            i += 1;
        }
        let app = ms(me);
        let webview: f64 = family.iter().skip(1).map(|p| ms(*p)).sum();
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        serde_json::json!({ "app_ms": app, "webview_ms": webview, "processes": family.len(), "cores": cores })
    }

    #[cfg(not(windows))]
    pub fn times() -> serde_json::Value {
        serde_json::json!({ "app_ms": null, "webview_ms": null, "cores": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_keys_are_url_safe() {
        assert_eq!(stream_key("ab12", LiveProfile::Full), "ab12.full");
        assert_eq!(stream_key("adb:SER-1.x:5555", LiveProfile::Preview), "adb_SER-1_x_5555.preview");
    }

    #[test]
    fn packet_header_layout() {
        let p = VideoPacket { seq: 7, config: false, key_frame: true, pts_us: 33_333, data: Bytes::from_static(&[0, 0, 0, 1, 0x65]), received_unix_ms: 1.5e12 };
        let b = encode_packet(&p);
        assert_eq!(b.len(), HEADER + 5);
        assert_eq!(b[0], KIND_KEY);
        assert_eq!(u32::from_le_bytes(b[4..8].try_into().unwrap()), 7);
        assert_eq!(f64::from_le_bytes(b[8..16].try_into().unwrap()), 33_333.0);
        assert_eq!(f64::from_le_bytes(b[16..24].try_into().unwrap()), 1.5e12);
        assert_eq!(&b[32..], &[0, 0, 0, 1, 0x65]);
        let c = encode_packet(&VideoPacket { config: true, key_frame: false, ..p.clone() });
        assert_eq!(c[0], KIND_CONFIG);
        let d = encode_packet(&VideoPacket { config: false, key_frame: false, ..p });
        assert_eq!(d[0], KIND_FRAME);
        let a = encode_audio(&axihub_devicetools::AudioPacket { config: false, pts_us: 20_000, data: Bytes::from_static(&[1, 2, 3]) });
        assert_eq!((a[0], a.len()), (KIND_AUDIO, HEADER + 3));
        assert_eq!(f64::from_le_bytes(a[8..16].try_into().unwrap()), 20_000.0);
        let c = encode_audio(&axihub_devicetools::AudioPacket { config: true, pts_us: 0, data: Bytes::from_static(b"OpusHead") });
        assert_eq!(c[0], KIND_AUDIO_CONFIG);
        let s = encode_session(1080, 2400, true);
        assert_eq!(s.len(), HEADER);
        assert_eq!(s[0], KIND_SESSION);
        assert_eq!(u32::from_le_bytes(s[4..8].try_into().unwrap()), 1080);
        assert_eq!(u32::from_le_bytes(s[8..12].try_into().unwrap()), 2400);
        assert_eq!(u32::from_le_bytes(s[12..16].try_into().unwrap()), 1);
    }

    #[test]
    fn origins() {
        assert!(origin_allowed("http://tauri.localhost"));
        assert!(origin_allowed("tauri://localhost"));
        assert!(!origin_allowed("http://evil.example"));
        assert!(!origin_allowed("null"));
    }

    #[test]
    fn token_compare() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
    }

    #[test]
    fn input_messages_parse() {
        let t: Input = serde_json::from_str(r#"{"t":"touch","a":"down","id":0,"x":1,"y":2,"w":100,"h":200,"p":0.5}"#).unwrap();
        assert!(matches!(t, Input::Touch { a: TouchAction::Down, id: 0, x: 1, y: 2, w: 100, h: 200, p: Some(_) }));
        let k: Input = serde_json::from_str(r#"{"t":"key","a":"up","code":25}"#).unwrap();
        assert!(matches!(k, Input::Key { a: KeyAction::Up, code: 25, repeat: None, meta: None }));
        let m: Input = serde_json::from_str(r#"{"t":"mode","mode":"mouse"}"#).unwrap();
        assert!(matches!(m, Input::Mode { mode: InputMode::Mouse }));
        let h: Input = serde_json::from_str(r#"{"t":"hid_keys","m":2,"k":[4,5]}"#).unwrap();
        assert!(matches!(h, Input::HidKeys { m: 2, .. }));
        assert!(serde_json::from_str::<Input>(r#"{"t":"nope"}"#).is_err());
    }

    #[test]
    fn bench_query() {
        let b = parse_bench_query("token=x&size=1000&count=5&interval=0");
        assert_eq!((b.size, b.count, b.interval_ms), (1000, 5, 0));
        let m = bench_message(3, 100);
        assert_eq!(m.len(), 100);
        assert_eq!(u32::from_le_bytes(m[0..4].try_into().unwrap()), 3);
    }
}
