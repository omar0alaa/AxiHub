//! The screen without debugging (contract 10, "Screen without debugging"; design spec 6): another
//! device's own AxiHub captures its screen after the system's prompt there, and the core carries the
//! video here. This module feeds it into the same player as the adb engine.
//!
//! - **Start** ([`screen_session_start`]): `screen_start` with a [`Sink`] that receives the packets,
//!   and a stream registered under `basic.<device>` on the live-screen WebSocket (`live.rs`): the
//!   player connects to `ws://127.0.0.1:<port>/live/basic.<device>?token=…` exactly as for an adb
//!   stream, and a pop-out window joins the same stream through `screen_live_start`.
//! - **Packets**: H.264 Annex B in the live-screen wire format. Every `config` packet comes before a
//!   key frame (the source sends one before every key frame), so a viewer that joins or falls behind
//!   starts at the next key frame; the size frame the player needs is read from the SPS. A viewer that
//!   falls behind, or a decoder error in the player (its `key_frame` action), asks the source for a key
//!   frame. Sound is Opus; the player gets a synthesised `OpusHead` first.
//! - **Input**: the player's messages become `ScreenInput`: a touch at `x / w`, `y / h` of the
//!   picture with its time on this computer's monotonic clock (`t_ms`), the wheel in notches
//!   (positive `dy` towards the end of the content), the phone's keys, and typing (`"\n"` for Enter,
//!   `"\b"` for Backspace). Mouse mode, the device's screen power and the clipboard are full control
//!   only. The core drops input unless the session is live with `control: "touch"`.
//! - **End**: the viewer's `ended` message carries why, as a word the UI turns into its card
//!   ([`end_kind`]): `declined`, `no_answer`, `busy`, `stopped` (sharing stopped on the device),
//!   `lost`, or `viewer` (stopped here). A stream nobody watched for 20 s is stopped.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use axihub_core::{ScreenInput, ScreenKey, ScreenRequest, ScreenSession, ScreenState, TouchAction};
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use super::live::{encode_session, Input, LiveState, HEADER, KIND_AUDIO, KIND_AUDIO_CONFIG, KIND_CONFIG, KIND_FRAME, KIND_KEY};
use crate::hub::{running, HubState};
use axihub_core::CoreError;

pub const PREFIX: &str = "basic.";
const IDLE_STOP: Duration = Duration::from_secs(20);
const VIEWER_QUEUE: usize = 90;

fn unix_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

/// This computer's monotonic clock in milliseconds, for `t_ms` (only differences mean anything).
fn mono_ms() -> i64 {
    static BASE: OnceLock<Instant> = OnceLock::new();
    BASE.get_or_init(Instant::now).elapsed().as_millis() as i64
}

pub fn key_for(device_id: &str) -> String {
    let safe: String = device_id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    format!("{PREFIX}{safe}")
}

struct Viewer {
    id: u64,
    tx: mpsc::Sender<Out>,
    waiting_key: bool,
}

enum Out {
    Binary(Bytes),
    Text(String),
}

struct Stream {
    device_id: String,
    session: Option<ScreenSession>,
    viewers: Vec<Viewer>,
    size: Option<(u32, u32)>,
    config: Option<Bytes>,
    audio: bool,
    seq: u32,
    ended: Option<(String, String)>,
    last_viewer_left: Option<Instant>,
}

#[derive(Default)]
pub struct BasicHub {
    streams: Mutex<HashMap<String, Stream>>,
    next_viewer: std::sync::atomic::AtomicU64,
}

pub fn init(app: &AppHandle) {
    app.manage(Arc::new(BasicHub::default()));
}

fn hub_of(app: &AppHandle) -> Arc<BasicHub> {
    app.state::<Arc<BasicHub>>().inner().clone()
}

/// What the player is told about the stream (the same shape as `live::LiveView`).
#[derive(Debug, Clone, Serialize)]
pub struct BasicView {
    pub stream_id: String,
    pub device_id: String,
    pub profile: &'static str,
    pub phase: &'static str,
    pub width: u32,
    pub height: u32,
    pub input_mode: &'static str,
    pub screen_on: bool,
    pub device_awake: Option<bool>,
    pub device_name: Option<String>,
    pub viewers: usize,
    pub end_reason: Option<String>,
    pub end_message: Option<String>,
    pub millis_to_first_frame: Option<u64>,
    pub audio_codec: Option<&'static str>,
}

fn view_of(key: &str, s: &Stream) -> BasicView {
    let (w, h) = s.size.unwrap_or((0, 0));
    BasicView {
        stream_id: key.to_string(),
        device_id: s.device_id.clone(),
        profile: "full",
        phase: if s.ended.is_some() {
            "ended"
        } else if s.session.as_ref().is_some_and(|x| x.state == ScreenState::Live) {
            "ready"
        } else {
            "starting"
        },
        width: w,
        height: h,
        input_mode: "touch",
        screen_on: true,
        device_awake: Some(true),
        device_name: None,
        viewers: s.viewers.len(),
        end_reason: s.ended.as_ref().map(|e| e.0.clone()),
        end_message: s.ended.as_ref().map(|e| e.1.clone()),
        millis_to_first_frame: None,
        audio_codec: s.audio.then_some("opus"),
    }
}

/// Why a session ended, as one word for the UI, from the session's `error` (the source's reason).
pub fn end_kind(error: Option<&str>) -> &'static str {
    let Some(e) = error.map(|e| e.to_lowercase()) else { return "viewer" };
    if e.starts_with("busy") || e.contains("another device is viewing") {
        "busy"
    } else if e.contains("no answer") {
        "no_answer"
    } else if e.contains("connection was lost") || e.contains("lost") {
        "lost"
    } else if e.contains("stopped") || e.contains("ended") {
        "stopped"
    } else {
        // `screen_decline` with the user's or the device's reason.
        "declined"
    }
}

// ---------------------------------------------------------------- packets

/// The core's packet sink for one session.
pub struct Sink {
    app: AppHandle,
    key: String,
}

impl axihub_core::ScreenPacketSink for Sink {
    fn video(&self, session_id: String, config: bool, key: bool, pts_us: i64, data: Vec<u8>) {
        let basic = hub_of(&self.app);
        let mut need_key = false;
        {
            let mut streams = basic.streams.lock().unwrap();
            let Some(s) = streams.get_mut(&self.key) else { return };
            let mut out = Vec::new();
            if config {
                if let Some(size) = sps_size(&data) {
                    if s.size != Some(size) {
                        s.size = Some(size);
                        out.push((encode_session(size.0, size.1, false), true, false));
                    }
                }
            }
            s.seq = s.seq.wrapping_add(1);
            let frame = encode(if config { KIND_CONFIG } else if key { KIND_KEY } else { KIND_FRAME }, s.seq, pts_us, &data);
            if config {
                s.config = Some(frame.clone());
            }
            out.push((frame, config, key));
            for (frame, must, is_key) in out {
                for v in s.viewers.iter_mut() {
                    if v.waiting_key && !is_key && !must {
                        continue;
                    }
                    match v.tx.try_send(Out::Binary(frame.clone())) {
                        Ok(()) => {
                            if is_key {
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
            }
        }
        if need_key {
            request_key_frame(&self.app, session_id);
        }
    }

    fn audio(&self, _session_id: String, pts_us: i64, data: Vec<u8>) {
        let basic = hub_of(&self.app);
        let streams = basic.streams.lock().unwrap();
        let Some(s) = streams.get(&self.key) else { return };
        let frame = encode(KIND_AUDIO, 0, pts_us, &data);
        for v in &s.viewers {
            let _ = v.tx.try_send(Out::Binary(frame.clone()));
        }
    }

    fn ended(&self, _session_id: String) {
        let basic = hub_of(&self.app);
        let mut streams = basic.streams.lock().unwrap();
        let Some(s) = streams.get_mut(&self.key) else { return };
        if s.ended.is_none() {
            let error = s.session.as_ref().and_then(|x| x.error.clone());
            s.ended = Some((end_kind(error.as_deref()).to_string(), error.unwrap_or_else(|| "The screen stopped.".into())));
        }
        finish(&self.key, s);
    }
}

/// Tells every viewer the stream ended; their queues close after the message.
fn finish(key: &str, s: &mut Stream) {
    let (reason, message) = s.ended.clone().unwrap_or_default();
    let text = serde_json::json!({ "type": "ended", "reason": reason, "message": message }).to_string();
    let status = serde_json::json!({ "type": "status", "stream": view_of(key, s) }).to_string();
    for v in &s.viewers {
        let _ = v.tx.try_send(Out::Text(status.clone()));
        let _ = v.tx.try_send(Out::Text(text.clone()));
    }
    s.viewers.clear();
}

fn request_key_frame(app: &AppHandle, session_id: String) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(hub) = crate::hub::current(&app) {
            let _ = hub.screen_request_keyframe(&session_id).await;
        }
    });
}

/// A packet in the live-screen wire format (`live.rs`, 32-byte header).
pub fn encode(kind: u8, seq: u32, pts_us: i64, data: &[u8]) -> Bytes {
    let mut v = Vec::with_capacity(HEADER + data.len());
    v.push(kind);
    v.extend_from_slice(&[0, 0, 0]);
    v.extend_from_slice(&seq.to_le_bytes());
    v.extend_from_slice(&(pts_us as f64).to_le_bytes());
    v.extend_from_slice(&unix_ms().to_le_bytes());
    v.extend_from_slice(&0f64.to_le_bytes());
    v.extend_from_slice(data);
    Bytes::from(v)
}

/// The `OpusHead` the player's sound decoder starts from: 48 kHz stereo, as the contract says.
pub fn opus_head() -> Vec<u8> {
    let mut h = b"OpusHead".to_vec();
    h.push(1); // version
    h.push(2); // channels
    h.extend_from_slice(&0u16.to_le_bytes()); // pre-skip
    h.extend_from_slice(&48_000u32.to_le_bytes());
    h.extend_from_slice(&0i16.to_le_bytes()); // gain
    h.push(0); // mapping family
    h
}

// ---------------------------------------------------------------- the SPS: the picture's size

struct Bits<'a> {
    b: &'a [u8],
    pos: usize,
}

impl Bits<'_> {
    fn u(&mut self, n: usize) -> Option<u32> {
        let mut v = 0u32;
        for _ in 0..n {
            let byte = *self.b.get(self.pos / 8)?;
            v = (v << 1) | u32::from((byte >> (7 - self.pos % 8)) & 1);
            self.pos += 1;
        }
        Some(v)
    }
    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.u(1)? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some(((1u64 << zeros) - 1 + u64::from(self.u(zeros)?)) as u32)
    }
    fn se(&mut self) -> Option<i32> {
        let k = self.ue()? as i64;
        Some(if k % 2 == 1 { ((k + 1) / 2) as i32 } else { -(k / 2) as i32 })
    }
}

/// The NAL units of an Annex B stream (start codes removed).
fn nal_units(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut out = Vec::new();
    for (k, &s) in starts.iter().enumerate() {
        let mut end = starts.get(k + 1).map(|n| n - 3).unwrap_or(data.len());
        while end > s && data[end - 1] == 0 {
            end -= 1;
        }
        out.push(&data[s..end]);
    }
    out
}

/// The picture's width and height from the first SPS of an Annex B packet (after cropping).
pub fn sps_size(data: &[u8]) -> Option<(u32, u32)> {
    let nal = nal_units(data).into_iter().find(|n| n.first().is_some_and(|h| h & 0x1f == 7))?;
    // Remove emulation-prevention bytes (00 00 03).
    let mut rbsp = Vec::with_capacity(nal.len());
    let mut zeros = 0;
    for &b in &nal[1..] {
        if zeros >= 2 && b == 3 {
            zeros = 0;
            continue;
        }
        rbsp.push(b);
        zeros = if b == 0 { zeros + 1 } else { 0 };
    }
    let mut r = Bits { b: &rbsp, pos: 0 };
    let profile = r.u(8)?;
    r.u(16)?; // constraint flags, level
    r.ue()?; // sps id
    let mut chroma = 1;
    if [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135].contains(&profile) {
        chroma = r.ue()?;
        if chroma == 3 {
            r.u(1)?;
        }
        r.ue()?;
        r.ue()?;
        r.u(1)?;
        if r.u(1)? == 1 {
            for i in 0..if chroma == 3 { 12 } else { 8 } {
                if r.u(1)? == 1 {
                    let size = if i < 6 { 16 } else { 64 };
                    let (mut last, mut next) = (8i32, 8i32);
                    for _ in 0..size {
                        if next != 0 {
                            next = (last + r.se()? + 256) % 256;
                        }
                        last = if next == 0 { last } else { next };
                    }
                }
            }
        }
    }
    r.ue()?; // log2_max_frame_num_minus4
    match r.ue()? {
        0 => {
            r.ue()?;
        }
        1 => {
            r.u(1)?;
            r.se()?;
            r.se()?;
            for _ in 0..r.ue()? {
                r.se()?;
            }
        }
        _ => {}
    }
    r.ue()?; // max_num_ref_frames
    r.u(1)?;
    let w_mbs = r.ue()? + 1;
    let h_units = r.ue()? + 1;
    let frame_mbs_only = r.u(1)?;
    if frame_mbs_only == 0 {
        r.u(1)?;
    }
    r.u(1)?;
    let (mut cl, mut cr, mut ct, mut cb) = (0, 0, 0, 0);
    if r.u(1)? == 1 {
        cl = r.ue()?;
        cr = r.ue()?;
        ct = r.ue()?;
        cb = r.ue()?;
    }
    let (sub_w, sub_h) = match chroma {
        1 => (2, 2),
        2 => (2, 1),
        _ => (1, 1),
    };
    let crop_x = if chroma == 0 { 1 } else { sub_w };
    let crop_y = if chroma == 0 { 2 - frame_mbs_only } else { sub_h * (2 - frame_mbs_only) };
    let width = (w_mbs * 16).checked_sub(crop_x * (cl + cr))?;
    let height = ((2 - frame_mbs_only) * h_units * 16).checked_sub(crop_y * (ct + cb))?;
    (width > 0 && height > 0).then_some((width, height))
}

// ---------------------------------------------------------------- input

/// One player message as the core's input, or `None` for what basic view does not carry.
pub enum Translated {
    Input(ScreenInput),
    KeyFrame,
    Pong(f64),
    Unsupported(Option<u32>),
    Nothing,
}

pub fn translate(input: Input) -> Translated {
    use super::live::Input as I;
    let key = |k| Translated::Input(ScreenInput::Key { key: k });
    match input {
        I::Touch { a, id, x, y, w, h, .. } => {
            if w == 0 || h == 0 {
                return Translated::Nothing;
            }
            let action = match a {
                axihub_devicetools::embed::TouchAction::Down => TouchAction::Down,
                axihub_devicetools::embed::TouchAction::Move => TouchAction::Move,
                axihub_devicetools::embed::TouchAction::Up => TouchAction::Up,
                axihub_devicetools::embed::TouchAction::Cancel => TouchAction::Cancel,
            };
            Translated::Input(ScreenInput::Touch {
                action,
                pointer: id.min(31) as i32,
                x: (x as f32 / w as f32).clamp(0.0, 1.0),
                y: (y as f32 / h as f32).clamp(0.0, 1.0),
                t_ms: Some(mono_ms()),
            })
        }
        I::Scroll { x, y, w, h, hs, vs } => {
            if w == 0 || h == 0 {
                return Translated::Nothing;
            }
            // The player counts a wheel turned down as negative (scrcpy's convention); the contract positive.
            Translated::Input(ScreenInput::Scroll { x: (x as f32 / w as f32).clamp(0.0, 1.0), y: (y as f32 / h as f32).clamp(0.0, 1.0), dx: hs, dy: -vs })
        }
        I::Key { a, code, .. } => {
            if a != axihub_devicetools::embed::protocol::KeyAction::Down {
                return Translated::Nothing;
            }
            match code {
                66 | 160 => Translated::Input(ScreenInput::Text { text: "\n".into() }),
                67 => Translated::Input(ScreenInput::Text { text: "\u{8}".into() }),
                4 | 111 => key(ScreenKey::Back),
                3 => key(ScreenKey::Home),
                187 => key(ScreenKey::Recents),
                24 => key(ScreenKey::VolumeUp),
                25 => key(ScreenKey::VolumeDown),
                26 => key(ScreenKey::Lock),
                _ => Translated::Nothing,
            }
        }
        I::Text { s } if !s.is_empty() => Translated::Input(ScreenInput::Text { text: s }),
        I::Action { name } => match name.as_str() {
            "back" => key(ScreenKey::Back),
            "home" => key(ScreenKey::Home),
            "app_switch" => key(ScreenKey::Recents),
            "volume_up" => key(ScreenKey::VolumeUp),
            "volume_down" => key(ScreenKey::VolumeDown),
            "notifications" => key(ScreenKey::Notifications),
            "power" => key(ScreenKey::Lock),
            "key_frame" => Translated::KeyFrame,
            _ => Translated::Nothing,
        },
        I::Ping { c } => Translated::Pong(c),
        I::ClipboardGet { id, .. } | I::ClipboardSet { id, .. } => Translated::Unsupported(Some(id)),
        _ => Translated::Unsupported(None),
    }
}

// ---------------------------------------------------------------- viewers

/// A player's socket on a `basic.` stream (called by `live.rs`).
pub async fn viewer(app: AppHandle, ws: tokio_tungstenite::WebSocketStream<TcpStream>, key: String) {
    let basic = hub_of(&app);
    let (mut sink, mut source) = ws.split();
    let (tx, mut rx) = mpsc::channel::<Out>(VIEWER_QUEUE);
    let id = basic.next_viewer.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let joined = {
        let mut streams = basic.streams.lock().unwrap();
        match streams.get_mut(&key) {
            Some(s) if s.ended.is_none() => {
                let hello = serde_json::json!({ "type": "hello", "stream": view_of(&key, s), "server_time": unix_ms() }).to_string();
                let _ = tx.try_send(Out::Text(hello));
                if let Some((w, h)) = s.size {
                    let _ = tx.try_send(Out::Binary(encode_session(w, h, false)));
                }
                if let Some(c) = &s.config {
                    let _ = tx.try_send(Out::Binary(c.clone()));
                }
                if s.audio {
                    let _ = tx.try_send(Out::Binary(encode(KIND_AUDIO_CONFIG, 0, 0, &opus_head())));
                }
                s.viewers.push(Viewer { id, tx: tx.clone(), waiting_key: true });
                s.last_viewer_left = None;
                Some(s.session.as_ref().map(|x| x.id.clone()))
            }
            _ => None,
        }
    };
    let Some(session_id) = joined else {
        let _ = sink.send(Message::Text(serde_json::json!({ "type": "error", "message": "That screen is not being shown any more." }).to_string().into())).await;
        let _ = sink.close().await;
        return;
    };
    drop(tx);
    if let Some(sid) = session_id.clone() {
        request_key_frame(&app, sid);
    }
    broadcast_status(&basic, &key);
    loop {
        tokio::select! {
            out = rx.recv() => match out {
                Some(Out::Binary(b)) => {
                    let mut v = b.to_vec();
                    if v.len() >= HEADER {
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
                    let Ok(input) = serde_json::from_str::<Input>(t.as_str()) else { continue };
                    let sid = basic.streams.lock().unwrap().get(&key).and_then(|s| s.session.as_ref().map(|x| x.id.clone()));
                    let reply = match translate(input) {
                        Translated::Input(i) => {
                            if let (Some(sid), Some(hub)) = (sid, crate::hub::current(&app)) {
                                let _ = hub.screen_input(&sid, vec![i]).await;
                            }
                            None
                        }
                        Translated::KeyFrame => {
                            if let Some(sid) = sid {
                                request_key_frame(&app, sid);
                            }
                            None
                        }
                        Translated::Pong(c) => Some(serde_json::json!({ "type": "pong", "c": c, "s": unix_ms() })),
                        Translated::Unsupported(Some(id)) => Some(serde_json::json!({ "type": "clipboard_get", "id": id, "ok": false, "error": "The clipboard needs full control." })),
                        Translated::Unsupported(None) | Translated::Nothing => None,
                    };
                    if let Some(r) = reply {
                        if sink.send(Message::Text(r.to_string().into())).await.is_err() { break; }
                    }
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                Some(Ok(_)) => {}
            },
        }
    }
    let _ = sink.close().await;
    {
        let mut streams = basic.streams.lock().unwrap();
        if let Some(s) = streams.get_mut(&key) {
            s.viewers.retain(|v| v.id != id);
            if s.viewers.is_empty() {
                s.last_viewer_left = Some(Instant::now());
            }
        }
    }
    broadcast_status(&basic, &key);
}

fn broadcast_status(basic: &BasicHub, key: &str) {
    let streams = basic.streams.lock().unwrap();
    if let Some(s) = streams.get(key) {
        let t = serde_json::json!({ "type": "status", "stream": view_of(key, s) }).to_string();
        for v in &s.viewers {
            let _ = v.tx.try_send(Out::Text(t.clone()));
        }
    }
}

/// The platform half of the core's `screen_changed`: a viewer session's state reaches the players.
pub fn on_session_changed(app: &AppHandle, session: &ScreenSession) {
    let Some(state) = app.try_state::<Arc<BasicHub>>() else { return };
    let basic = state.inner().clone();
    let key = key_for(&session.peer);
    {
        let mut streams = basic.streams.lock().unwrap();
        let Some(s) = streams.get_mut(&key) else { return };
        if s.session.as_ref().is_some_and(|x| x.id != session.id) {
            return;
        }
        s.session = Some(session.clone());
        if session.state == ScreenState::Ended && s.ended.is_none() {
            s.ended = Some((end_kind(session.error.as_deref()).to_string(), session.error.clone().unwrap_or_else(|| "The screen stopped.".into())));
            finish(&key, s);
            return;
        }
    }
    broadcast_status(&basic, &key);
}

/// Whether a stream of this device runs, for `screen_live_start` (a pop-out window joining it).
pub fn running_stream(app: &AppHandle, device_id: &str) -> Option<(String, BasicView)> {
    let basic = app.try_state::<Arc<BasicHub>>()?.inner().clone();
    let key = key_for(device_id);
    let streams = basic.streams.lock().unwrap();
    let s = streams.get(&key).filter(|s| s.ended.is_none())?;
    Some((key.clone(), view_of(&key, s)))
}

/// Stops a `basic.` stream (`screen_live_stop`).
pub async fn stop(app: &AppHandle, key: &str) {
    let basic = hub_of(app);
    let sid = basic.streams.lock().unwrap().get(key).and_then(|s| s.session.as_ref().map(|x| x.id.clone()));
    if let (Some(sid), Some(hub)) = (sid, crate::hub::current(app)) {
        let _ = hub.screen_stop(&sid).await;
    }
}

/// Stops every basic stream (quit).
pub async fn stop_all(app: &AppHandle) {
    let Some(state) = app.try_state::<Arc<BasicHub>>() else { return };
    let keys: Vec<String> = state.streams.lock().unwrap().keys().cloned().collect();
    for k in keys {
        stop(app, &k).await;
    }
}

// ---------------------------------------------------------------- commands

#[derive(Debug, Clone, Serialize)]
pub struct BasicStart {
    /// `ws://127.0.0.1:<port>/live/basic.<device>?token=…` for the player.
    pub url: String,
    pub stream_id: String,
    pub session: ScreenSession,
}

/// "Show it now": asks the device to share its screen. Returns at once with the session in
/// `requesting`; its states arrive as `screen_session_changed`. Joins a session that already runs.
#[tauri::command(rename_all = "snake_case")]
pub async fn screen_session_start(app: AppHandle, hub_state: State<'_, HubState>, live: State<'_, LiveState>, device_id: String, audio: bool) -> Result<BasicStart, CoreError> {
    let hub = running(&hub_state)?;
    let addr = live.0.clone().server_addr().await.map_err(|e| CoreError::Failed(e.message))?;
    let key = key_for(&device_id);
    let basic = hub_of(&app);
    {
        let streams = basic.streams.lock().unwrap();
        if let Some(s) = streams.get(&key).filter(|s| s.ended.is_none()) {
            if let Some(session) = s.session.clone() {
                return Ok(BasicStart { url: live.0.url(addr, &key), stream_id: key, session });
            }
        }
    }
    basic.streams.lock().unwrap().insert(
        key.clone(),
        Stream { device_id: device_id.clone(), session: None, viewers: Vec::new(), size: None, config: None, audio, seq: 0, ended: None, last_viewer_left: Some(Instant::now()) },
    );
    let request = ScreenRequest { max_size: 1600, max_fps: 30, bitrate: 6_000_000, audio, control: true };
    let sink = Arc::new(Sink { app: app.clone(), key: key.clone() });
    let session = match hub.screen_start(&device_id, request, sink).await {
        Ok(s) => s,
        Err(e) => {
            basic.streams.lock().unwrap().remove(&key);
            return Err(e);
        }
    };
    if let Some(s) = basic.streams.lock().unwrap().get_mut(&key) {
        // An event may have arrived first with a later state; keep the newer one.
        if s.session.is_none() {
            s.session = Some(session.clone());
        }
    }
    watch_idle(app.clone(), key.clone(), session.id.clone());
    Ok(BasicStart { url: live.0.url(addr, &key), stream_id: key, session })
}

/// Stops it when nobody watched for a while, and forgets it a minute after it ended.
fn watch_idle(app: AppHandle, key: String, session_id: String) {
    tauri::async_runtime::spawn(async move {
        let basic = hub_of(&app);
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let (ended, idle, ours) = {
                let streams = basic.streams.lock().unwrap();
                match streams.get(&key) {
                    Some(s) => (
                        s.ended.is_some(),
                        s.viewers.is_empty() && s.last_viewer_left.is_some_and(|t| t.elapsed() >= IDLE_STOP),
                        s.session.as_ref().is_none_or(|x| x.id == session_id),
                    ),
                    None => return,
                }
            };
            if !ours {
                return;
            }
            if ended {
                tokio::time::sleep(Duration::from_secs(60)).await;
                let mut streams = basic.streams.lock().unwrap();
                if streams.get(&key).is_some_and(|s| s.ended.is_some() && s.session.as_ref().is_none_or(|x| x.id == session_id)) {
                    streams.remove(&key);
                }
                return;
            }
            if idle {
                if let Some(hub) = crate::hub::current(&app) {
                    let _ = hub.screen_stop(&session_id).await;
                }
            }
        }
    });
}

#[tauri::command(rename_all = "snake_case")]
pub async fn screen_session_stop(hub_state: State<'_, HubState>, session_id: String) -> Result<(), CoreError> {
    running(&hub_state)?.screen_stop(&session_id).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An SPS written bit by bit, as `screen-player/testSps.ts` does.
    struct W(Vec<u8>);
    impl W {
        fn u(&mut self, n: u32, v: u32) {
            for i in (0..n).rev() {
                self.0.push(((v >> i) & 1) as u8);
            }
        }
        fn ue(&mut self, v: u32) {
            let x = v + 1;
            let len = 31 - x.leading_zeros();
            self.u(len, 0);
            self.u(len + 1, x);
        }
        fn bytes(mut self) -> Vec<u8> {
            self.0.push(1);
            while !self.0.len().is_multiple_of(8) {
                self.0.push(0);
            }
            self.0.chunks(8).map(|c| c.iter().fold(0u8, |a, b| (a << 1) | b)).collect()
        }
    }

    fn sps(profile: u32, width: u32, height: u32) -> Vec<u8> {
        let mut w = W(Vec::new());
        w.ue(0);
        if profile == 100 {
            w.ue(1);
            w.ue(0);
            w.ue(0);
            w.u(1, 0);
            w.u(1, 0);
        }
        w.ue(0);
        w.ue(0);
        w.ue(2);
        w.ue(1);
        w.u(1, 0);
        let (mw, mh) = (width.div_ceil(16), height.div_ceil(16));
        w.ue(mw - 1);
        w.ue(mh - 1);
        w.u(1, 1);
        w.u(1, 1);
        let (cr, cb) = ((mw * 16 - width) / 2, (mh * 16 - height) / 2);
        if cr > 0 || cb > 0 {
            w.u(1, 1);
            w.ue(0);
            w.ue(cr);
            w.ue(0);
            w.ue(cb);
        } else {
            w.u(1, 0);
        }
        w.u(1, 0);
        let mut out = vec![0, 0, 0, 1, 0x67, profile as u8, 0, 31];
        out.extend(w.bytes());
        out.extend([0, 0, 0, 1, 0x68, 0xce, 0x3c, 0x80]);
        out
    }

    #[test]
    fn reads_the_picture_size_from_the_sps() {
        // The simulator's test pattern, and two real phone sizes (cropped to a non-multiple of 16).
        assert_eq!(sps_size(&sps(66, 352, 640)), Some((352, 640)));
        assert_eq!(sps_size(&sps(100, 1080, 2400)), Some((1080, 2400)));
        assert_eq!(sps_size(&sps(100, 720, 1604)), Some((720, 1604)));
        assert_eq!(sps_size(&[0, 0, 0, 1, 0x65, 1, 2, 3]), None);
        assert_eq!(sps_size(&[]), None);
    }

    #[test]
    fn packets_use_the_live_wire_format() {
        let p = encode(KIND_KEY, 9, 66_000, &[0, 0, 0, 1, 0x65]);
        assert_eq!(p[0], KIND_KEY);
        assert_eq!(u32::from_le_bytes(p[4..8].try_into().unwrap()), 9);
        assert_eq!(f64::from_le_bytes(p[8..16].try_into().unwrap()), 66_000.0);
        assert_eq!(&p[HEADER..], &[0, 0, 0, 1, 0x65]);
        let head = opus_head();
        assert_eq!(&head[..8], b"OpusHead");
        assert_eq!(head.len(), 19);
        assert_eq!(head[9], 2);
    }

    #[test]
    fn touches_become_fractions_with_a_time_and_keys_become_the_phones_keys() {
        let t: Input = serde_json::from_str(r#"{"t":"touch","a":"down","id":0,"x":176,"y":480,"w":352,"h":640}"#).unwrap();
        match translate(t) {
            Translated::Input(ScreenInput::Touch { action: TouchAction::Down, pointer: 0, x, y, t_ms: Some(_) }) => {
                assert!((x - 0.5).abs() < 1e-6);
                assert!((y - 0.75).abs() < 1e-6);
            }
            _ => panic!("not a touch"),
        }
        let s: Input = serde_json::from_str(r#"{"t":"scroll","x":0,"y":0,"w":10,"h":10,"hs":0,"vs":-1}"#).unwrap();
        assert!(matches!(translate(s), Translated::Input(ScreenInput::Scroll { dy, .. }) if dy == 1.0));
        let back: Input = serde_json::from_str(r#"{"t":"action","name":"back"}"#).unwrap();
        assert!(matches!(translate(back), Translated::Input(ScreenInput::Key { key: ScreenKey::Back })));
        let enter: Input = serde_json::from_str(r#"{"t":"key","a":"down","code":66}"#).unwrap();
        assert!(matches!(translate(enter), Translated::Input(ScreenInput::Text { text }) if text == "\n"));
        let up: Input = serde_json::from_str(r#"{"t":"key","a":"up","code":66}"#).unwrap();
        assert!(matches!(translate(up), Translated::Nothing));
        let kf: Input = serde_json::from_str(r#"{"t":"action","name":"key_frame"}"#).unwrap();
        assert!(matches!(translate(kf), Translated::KeyFrame));
        let typed: Input = serde_json::from_str(r#"{"t":"text","s":"hi"}"#).unwrap();
        assert!(matches!(translate(typed), Translated::Input(ScreenInput::Text { text }) if text == "hi"));
    }

    #[test]
    fn why_it_ended_in_one_word() {
        assert_eq!(end_kind(Some("busy: another device is viewing this screen")), "busy");
        assert_eq!(end_kind(Some("no answer")), "no_answer");
        assert_eq!(end_kind(Some("declined")), "declined");
        assert_eq!(end_kind(Some("the connection was lost")), "lost");
        assert_eq!(end_kind(Some("stopped on the device")), "stopped");
        assert_eq!(end_kind(None), "viewer");
    }
}
