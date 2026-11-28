//! `axihub-cli simulate phone` (or `tablet`): a believable device for testing the desktop app
//! without one. Everything is synthetic (names, 555-01xx numbers, pictures, folders).
//!
//! The phone offers what a real phone running AxiHub would: its status (battery draining and
//! charging, a Wi-Fi name, a model), notifications now and then, a clipboard, SMS (an imported
//! history, incoming texts, sending that succeeds after a delay or fails on command, two SIMs),
//! calls (incoming on command or on a timer, answer, decline, hang up, mute, dial, a call log),
//! media (a session that plays with a picture and honours commands), storage (a generated folder:
//! a camera roll, documents, a deep folder, a large file) and its screen (accepted after a short
//! "consent" delay, or declined, ignored or busy, as a decodable H.264 test pattern that shows
//! where the viewer touched and turns on command). A tablet offers its status, storage and screen.
//!
//! It runs the hub with pairing open; commands on stdin drive it (`help`), and every ordinary
//! shell command works too.

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use axihub_core::*;
use tokio::io::{AsyncBufReadExt, BufReader};

use crate::h264::{Encoder, Frame};

pub const FLAGS: &[(&str, bool)] = &[("--call-every", true), ("--sms-every", true), ("--notify-every", true), ("--screen-mode", true)];

const CONTACTS: &[(&str, &str)] = &[
    ("Alex Rivera", "+15550101"),
    ("Sam Lee", "+15550102"),
    ("Jordan Park", "+15550103"),
    ("Taylor Kim", "+15550104"),
    ("Morgan Diaz", "+15550105"),
    ("Casey Nguyen", "+15550106"),
    ("Riley Chen", "+15550107"),
    ("Jamie Patel", "+15550108"),
    ("Avery Brooks", "+15550109"),
    ("Quinn Foster", "+15550110"),
];
const PHRASES: &[&str] = &[
    "Are we still on for tonight?",
    "Running ten minutes late, sorry",
    "Can you send me the photos?",
    "Sounds good to me",
    "Thanks! See you tomorrow",
    "Did you see the game last night?",
    "Call me when you are free",
    "On my way",
    "Lunch on Friday?",
    "I left the keys at the front desk",
    "Happy birthday!",
    "The package arrived",
];
const TRACKS: &[(&str, &str, &str)] = &[
    ("Signal Bloom", "The Test Patterns", "Synthetic Sounds"),
    ("Night Shift", "Loopback", "Local Network"),
    ("Paper Planes", "The Test Patterns", "Synthetic Sounds"),
    ("Long Distance", "Packet Loss", "Retransmit"),
    ("Morning Sync", "Loopback", "Local Network"),
];
const MESSAGES_APP: &str = "com.example.messages";
const DIALER_APP: &str = "com.example.dialer";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Phone,
    Tablet,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Kind> {
        match s {
            "phone" => Some(Kind::Phone),
            "tablet" => Some(Kind::Tablet),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScreenMode {
    Accept,
    Decline,
    Ignore,
    Busy,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// A small pseudo-random generator (xorshift), enough for synthetic content.
struct Rng(u64);

impl Rng {
    fn new() -> Rng {
        Rng(now() | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

struct Call {
    info: PostedCall,
    rang_at: Instant,
}

struct State {
    battery: f32,
    charging: bool,
    sms_fail: bool,
    screen_mode: ScreenMode,
    calls: Vec<Call>,
    next_id: u64,
    track: usize,
    playing: bool,
    position_ms: u64,
    position_at: u64,
    volume: u32,
    rng: Rng,
}

/// The status provider: battery, charging, Wi-Fi.
struct SimStatus(Arc<Mutex<State>>);

impl StatusProvider for SimStatus {
    fn current_status(&self) -> LocalStatus {
        let s = self.0.lock().unwrap();
        LocalStatus {
            battery_percent: Some(s.battery.round().clamp(0.0, 100.0) as u8),
            charging: Some(s.charging),
            network: Some(NetworkKind::Wifi),
            wifi_name: Some("Simulated Wi-Fi".into()),
        }
    }
}

/// What `prepare` sets up before the hub starts.
pub struct Prepared {
    kind: Kind,
    state: Arc<Mutex<State>>,
    pub status: Arc<dyn StatusProvider>,
}

/// Adjusts the configuration for the simulated device and makes its status provider.
pub fn prepare(kind: Kind, cfg: &mut HubConfig) -> Prepared {
    match kind {
        Kind::Phone => {
            cfg.device_type = DeviceType::Phone;
            cfg.notification_source = true;
            cfg.sms_source = true;
            cfg.calls_source = true;
            cfg.media_source = true;
            cfg.model = "Simulated phone".into();
        }
        Kind::Tablet => {
            cfg.device_type = DeviceType::Tablet;
            cfg.model = "Simulated tablet".into();
        }
    }
    cfg.screen_source = true;
    cfg.screen_sink = true;
    let state = Arc::new(Mutex::new(State {
        battery: 76.0,
        charging: false,
        sms_fail: false,
        screen_mode: ScreenMode::Accept,
        calls: vec![],
        next_id: 1,
        track: 0,
        playing: true,
        position_ms: 0,
        position_at: now(),
        volume: 7,
        rng: Rng::new(),
    }));
    Prepared { kind, status: Arc::new(SimStatus(state.clone())), state }
}

struct Sim {
    hub: Hub,
    kind: Kind,
    state: Arc<Mutex<State>>,
    dir: PathBuf,
    screen: Mutex<Option<Arc<ScreenRun>>>,
}

/// Runs the simulated device until `quit` or Ctrl-C.
pub async fn run(hub: &Hub, prep: Prepared, c: &crate::phase2::Cmd, data_dir: &str) -> Result<(), String> {
    let secs = |f: &str, d: u64| c.num::<u64>(f).map(|v| v.unwrap_or(d));
    let call_every = secs("--call-every", 0)?;
    let sms_every = secs("--sms-every", 90)?;
    let notify_every = secs("--notify-every", 60)?;
    if let Some(m) = c.get("--screen-mode") {
        prep.state.lock().unwrap().screen_mode = parse_mode(m)?;
    }
    let sim = Arc::new(Sim { hub: hub.clone(), kind: prep.kind, state: prep.state, dir: PathBuf::from(data_dir).join("simulated"), screen: Mutex::new(None) });
    hub.set_pairing_open(true);
    println!(">>> simulated {:?} '{}' {}: pairing is open; type 'help' for its commands", sim.kind, hub.get_self().name, hub.get_self().id);
    sim.setup_storage()?;
    if sim.kind == Kind::Phone {
        sim.setup_phone().await?;
    }
    // Reactions to what other devices ask.
    let mut rx = hub.subscribe();
    let s2 = sim.clone();
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => s2.clone().on_event(ev).await,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => return,
            }
        }
    });
    // Timers.
    let s2 = sim.clone();
    tokio::spawn(async move {
        let mut tick = 0u64;
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            tick += 1;
            s2.second(tick, call_every, sms_every, notify_every).await;
        }
    });
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    loop {
        let line = tokio::select! {
            l = lines.next_line() => match l {
                Ok(Some(l)) => l,
                _ => break,
            },
            _ = tokio::signal::ctrl_c() => break,
        };
        let words = crate::phase2::split_line(&line);
        if matches!(words.first().map(String::as_str), Some("quit" | "exit")) {
            break;
        }
        let r = match sim.clone().command(&words).await {
            Some(r) => r,
            None => crate::shell_line(hub, &words).await,
        };
        if let Err(e) = r {
            println!(">>> error: {e}");
        }
    }
    if let Some(run) = sim.screen.lock().unwrap().take() {
        run.stop.store(true, Ordering::SeqCst);
    }
    Ok(())
}

fn parse_mode(m: &str) -> Result<ScreenMode, String> {
    match m {
        "accept" => Ok(ScreenMode::Accept),
        "decline" => Ok(ScreenMode::Decline),
        "ignore" => Ok(ScreenMode::Ignore),
        "busy" => Ok(ScreenMode::Busy),
        _ => Err("screen mode is accept, decline, ignore or busy".into()),
    }
}

const HELP: &str = "simulated device commands:
  sms                       an incoming text now        sms fail on|off   sends fail (no signal)
  call [1-10]               an incoming call now        call end          the call ends on the phone
  notify                    a notification now          clip              copy something on the phone
  play | pause | next       the media session
  battery <0-100>           charge on|off
  screen accept|decline|ignore|busy   how screen requests are answered
  rotate                    turn the shared screen
  quit
every other shell command works too (help-all lists them)";

impl Sim {
    // ---------- set-up ----------

    /// A folder like a phone's, made once: a camera roll, documents, a deep folder, a large file.
    fn setup_storage(&self) -> Result<(), String> {
        let root = self.dir.join("storage");
        // Outside the served folder, so it is not listed.
        let marker = self.dir.join("storage.made");
        if !marker.exists() {
            println!(">>> making the simulated storage in {} ...", root.display());
            let e = |x: std::io::Error| x.to_string();
            std::fs::create_dir_all(root.join("DCIM/Camera")).map_err(e)?;
            for i in 0..36u32 {
                let img = image::RgbImage::from_fn(640, 480, |x, y| {
                    let t = (x as f32 / 640.0, y as f32 / 480.0);
                    let hue = (i * 37 % 360) as f32 / 360.0;
                    image::Rgb([((t.0 + hue).fract() * 255.0) as u8, (t.1 * 200.0) as u8, ((1.0 - t.0) * hue * 255.0) as u8])
                });
                let path = root.join(format!("DCIM/Camera/IMG_2026{:02}{:02}_{:04}.jpg", 1 + i % 12, 1 + i % 28, 1000 + i));
                img.save(&path).map_err(|x| x.to_string())?;
            }
            std::fs::create_dir_all(root.join("Documents")).map_err(e)?;
            for (name, body) in [
                ("Shopping list.txt", "milk\nbread\ncoffee\n"),
                ("Meeting notes.txt", "Synthetic meeting notes for testing.\n"),
                ("Packing list.txt", "charger\npassport\nheadphones\n"),
            ] {
                std::fs::write(root.join("Documents").join(name), body).map_err(e)?;
            }
            let deep = root.join("Documents/Projects/2026/Q4/Drafts/Old");
            std::fs::create_dir_all(&deep).map_err(e)?;
            std::fs::write(deep.join("deep file.txt"), "found it\n").map_err(e)?;
            std::fs::create_dir_all(root.join("Download")).map_err(e)?;
            let mut big = vec![0u8; 64 * 1024 * 1024];
            let mut r = Rng::new();
            for chunk in big.chunks_mut(8) {
                chunk.copy_from_slice(&r.next().to_le_bytes()[..chunk.len()]);
            }
            std::fs::write(root.join("Download/large-video.mp4"), big).map_err(e)?;
            std::fs::create_dir_all(root.join("Music")).map_err(e)?;
            std::fs::write(&marker, "").map_err(e)?;
        }
        let folder = SharedFolder { id: "internal".into(), name: "Internal storage".into(), path: root.display().to_string(), writable: true };
        self.hub.update_storage_settings(StorageSettingsPatch { shared_folders: Some(vec![folder]) }).map_err(|x| x.to_string())?;
        Ok(())
    }

    /// The phone's SMS history, SIMs, call log and media.
    async fn setup_phone(&self) -> Result<(), String> {
        let e = |x: CoreError| x.to_string();
        self.hub.sms_set_info(Some(MESSAGES_APP.into()), vec![SimInfo { slot: 0, label: "Work".into() }, SimInfo { slot: 1, label: "Home".into() }]).map_err(e)?;
        self.hub.calls_set_info(Some(DIALER_APP.into())).map_err(e)?;
        let t0 = now() - 30 * 86_400_000;
        let mut all = vec![];
        let mut r = Rng(7);
        for (ci, (name, number)) in CONTACTS.iter().enumerate() {
            for m in 0..30u64 {
                let time = t0 + (ci as u64) * 3_600_000 + m * 86_400_000 + r.below(3_600_000);
                let incoming = r.below(2) == 0;
                let unread = incoming && ci < 3 && m >= 28;
                all.push(PostedSms {
                    id: format!("h{ci}-{m}"),
                    thread: format!("t{ci}"),
                    address: number.to_string(),
                    contact_name: Some(name.to_string()),
                    direction: if incoming { SmsDirection::Incoming } else { SmsDirection::Outgoing },
                    body: PHRASES[r.below(PHRASES.len() as u64) as usize].into(),
                    attachments: 0,
                    kind: SmsKind::Sms,
                    time,
                    read: !unread,
                    status: if incoming { SmsStatus::Received } else { SmsStatus::Sent },
                    sim: Some((ci % 2) as u32),
                });
            }
        }
        // Newest first, in batches, as a real shell's first import.
        all.sort_by_key(|m| std::cmp::Reverse(m.time));
        for chunk in all.chunks(500) {
            self.hub.sms_upsert(chunk.to_vec()).map_err(e)?;
        }
        let mut log = vec![];
        for i in 0..20u64 {
            let (name, number) = CONTACTS[(i as usize * 3) % CONTACTS.len()];
            let kind = [CallKind::Incoming, CallKind::Outgoing, CallKind::Missed, CallKind::Incoming][i as usize % 4];
            log.push(PostedCallRecord {
                id: format!("log{i}"),
                number: Some(number.into()),
                contact_name: Some(name.into()),
                kind,
                time: now() - (i + 1) * 7_200_000,
                duration_s: if kind == CallKind::Missed { 0 } else { (30 + i * 17) as u32 },
                sim: Some((i % 2) as u32),
            });
        }
        self.hub.call_log_upsert(log).map_err(e)?;
        println!(">>> imported {} messages in {} conversations and 20 calls", all.len(), CONTACTS.len());
        self.post_media();
        Ok(())
    }

    // ---------- the passing of time ----------

    async fn second(self: &Arc<Self>, tick: u64, call_every: u64, sms_every: u64, notify_every: u64) {
        // Battery: down 1 % every 20 s, up 1 % every 5 s while charging; charge below 20 %.
        let changed = {
            let mut s = self.state.lock().unwrap();
            let before = s.battery.round();
            if s.charging {
                s.battery = (s.battery + 0.2).min(100.0);
                if s.battery >= 95.0 {
                    s.charging = false;
                }
            } else {
                s.battery = (s.battery - 0.05).max(0.0);
                if s.battery <= 20.0 {
                    s.charging = true;
                }
            }
            before != s.battery.round()
        };
        if changed {
            self.hub.status_changed();
        }
        if self.kind != Kind::Phone {
            return;
        }
        if sms_every > 0 && tick.is_multiple_of(sms_every) {
            self.incoming_sms();
        }
        if notify_every > 0 && tick % notify_every == notify_every / 2 {
            self.notification();
        }
        if call_every > 0 && tick.is_multiple_of(call_every) {
            self.incoming_call(None);
        }
        if tick.is_multiple_of(180) {
            self.copy();
        }
        // An unanswered call stops ringing after 25 s: missed.
        let missed: Vec<PostedCall> = {
            let s = self.state.lock().unwrap();
            s.calls.iter().filter(|c| c.info.state == CallState::Ringing && c.rang_at.elapsed() > Duration::from_secs(25)).map(|c| c.info.clone()).collect()
        };
        for c in missed {
            println!(">>> SIM call from {} missed", c.contact_name.clone().unwrap_or_default());
            self.end_call(&c.id, CallKind::Missed);
        }
        // Media: the next track when this one is over (3 minutes each).
        let next = {
            let s = self.state.lock().unwrap();
            s.playing && s.position_ms + now().saturating_sub(s.position_at) >= 180_000
        };
        if next {
            self.media_next(1);
        }
    }

    // ---------- SMS, notifications, clipboard ----------

    fn incoming_sms(&self) {
        let (ci, body, id) = {
            let mut s = self.state.lock().unwrap();
            let ci = s.rng.below(CONTACTS.len() as u64) as usize;
            let body = PHRASES[s.rng.below(PHRASES.len() as u64) as usize];
            s.next_id += 1;
            (ci, body, s.next_id)
        };
        let (name, number) = CONTACTS[ci];
        let m = PostedSms {
            id: format!("in{id}-{}", now()),
            thread: format!("t{ci}"),
            address: number.into(),
            contact_name: Some(name.into()),
            direction: SmsDirection::Incoming,
            body: body.into(),
            attachments: 0,
            kind: SmsKind::Sms,
            time: 0,
            read: false,
            status: SmsStatus::Received,
            sim: Some((ci % 2) as u32),
        };
        let _ = self.hub.sms_upsert(vec![m]);
        // The messaging app's own notification, as on a real phone (a sink shows the text instead).
        let _ = self.hub.notification_posted(PostedNotification {
            key: format!("sms-{ci}"),
            app_id: MESSAGES_APP.into(),
            app_name: "Messages".into(),
            title: name.into(),
            text: body.into(),
            time: 0,
            actions: vec![NotificationAction { id: "reply".into(), label: "Reply".into(), input: true }],
            icon_png: None,
        });
        println!(">>> SIM text from {name}: {body}");
    }

    fn notification(&self) {
        let (app, app_name, title, text, n) = {
            let mut s = self.state.lock().unwrap();
            s.next_id += 1;
            let n = s.next_id;
            let who = CONTACTS[s.rng.below(CONTACTS.len() as u64) as usize].0;
            match s.rng.below(3) {
                0 => ("com.example.chat", "Chat", who.to_string(), PHRASES[s.rng.below(PHRASES.len() as u64) as usize].to_string(), n),
                1 => ("com.example.mail", "Mail", format!("{who} (by mail)"), "Quarterly report draft attached".to_string(), n),
                _ => ("com.example.calendar", "Calendar", "Stand-up in 15 minutes".to_string(), "Room 4 · synthetic event".to_string(), n),
            }
        };
        let actions = if app == "com.example.chat" { vec![NotificationAction { id: "reply".into(), label: "Reply".into(), input: true }] } else { vec![] };
        let icon = icon_png(n as u32);
        let r = self.hub.notification_posted(PostedNotification {
            key: format!("n{n}"),
            app_id: app.into(),
            app_name: app_name.into(),
            title: title.clone(),
            text,
            time: 0,
            actions,
            icon_png: Some(icon),
        });
        println!(">>> SIM notification from {app_name}: {title} ({r:?})");
    }

    fn copy(&self) {
        let text = format!("Copied on the simulated phone at {}", now() / 1000);
        let c = ClipboardContent { kind: ClipboardKind::Text, mime: "text/plain".into(), text: Some(text), data_path: None, size: 0, origin: String::new(), time: 0 };
        let _ = self.hub.clipboard_local_changed(Some(c), false);
        println!(">>> SIM copied text");
    }

    // ---------- calls ----------

    fn push_calls(&self) {
        let list: Vec<PostedCall> = self.state.lock().unwrap().calls.iter().map(|c| c.info.clone()).collect();
        let _ = self.hub.calls_set(list);
    }

    fn incoming_call(&self, contact: Option<usize>) {
        let info = {
            let mut s = self.state.lock().unwrap();
            if s.calls.iter().any(|c| c.info.state == CallState::Ringing) {
                return;
            }
            let ci = contact.unwrap_or_else(|| s.rng.below(CONTACTS.len() as u64) as usize) % CONTACTS.len();
            s.next_id += 1;
            let info = PostedCall {
                id: format!("call{}", s.next_id),
                state: CallState::Ringing,
                direction: CallDirection::Incoming,
                number: Some(CONTACTS[ci].1.into()),
                contact_name: Some(CONTACTS[ci].0.into()),
                started_at: now(),
                connected_at: None,
                sim: Some((ci % 2) as u32),
                muted: Some(false),
            };
            s.calls.push(Call { info: info.clone(), rang_at: Instant::now() });
            info
        };
        println!(">>> SIM incoming call from {}", info.contact_name.clone().unwrap_or_default());
        self.push_calls();
    }

    /// A call ends on the phone and goes into the call log.
    fn end_call(&self, id: &str, kind: CallKind) {
        let ended = {
            let mut s = self.state.lock().unwrap();
            let i = s.calls.iter().position(|c| c.info.id == id);
            i.map(|i| s.calls.remove(i).info)
        };
        let Some(c) = ended else { return };
        self.push_calls();
        let duration_s = c.connected_at.map(|t| (now().saturating_sub(t) / 1000) as u32).unwrap_or(0);
        let rec = PostedCallRecord { id: format!("log-{}", c.id), number: c.number, contact_name: c.contact_name, kind, time: c.started_at, duration_s, sim: c.sim };
        let _ = self.hub.call_log_upsert(vec![rec]);
    }

    /// Performs a call action another device asked for. `Err`: the reason to answer.
    fn call_action(&self, call_id: &str, action: CallAction) -> Result<(), String> {
        let (state, dir) = {
            let s = self.state.lock().unwrap();
            let c = s.calls.iter().find(|c| c.info.id == call_id).ok_or("no such call")?;
            (c.info.state, c.info.direction)
        };
        match action {
            CallAction::Answer if state == CallState::Ringing => {
                self.set_call(call_id, |c| {
                    c.state = CallState::Active;
                    c.connected_at = Some(now());
                });
            }
            CallAction::Answer => return Err("the call is not ringing".into()),
            CallAction::Decline if state == CallState::Ringing => self.end_call(call_id, CallKind::Declined),
            CallAction::Decline | CallAction::HangUp => {
                let kind = if dir == CallDirection::Outgoing { CallKind::Outgoing } else if state == CallState::Ringing { CallKind::Declined } else { CallKind::Incoming };
                self.end_call(call_id, kind);
            }
            CallAction::Silence => println!(">>> SIM ringer silenced"),
            CallAction::Mute => self.set_call(call_id, |c| c.muted = Some(true)),
            CallAction::Unmute => self.set_call(call_id, |c| c.muted = Some(false)),
        }
        Ok(())
    }

    fn set_call(&self, id: &str, f: impl FnOnce(&mut PostedCall)) {
        if let Some(c) = self.state.lock().unwrap().calls.iter_mut().find(|c| c.info.id == id) {
            f(&mut c.info);
        }
        self.push_calls();
    }

    async fn dial(self: Arc<Self>, number: String, sim: Option<u32>) {
        let id = {
            let mut s = self.state.lock().unwrap();
            s.next_id += 1;
            let id = format!("call{}", s.next_id);
            let name = CONTACTS.iter().find(|c| c.1 == number).map(|c| c.0.to_string());
            s.calls.push(Call {
                info: PostedCall {
                    id: id.clone(),
                    state: CallState::Dialing,
                    direction: CallDirection::Outgoing,
                    number: Some(number.clone()),
                    contact_name: name,
                    started_at: now(),
                    connected_at: None,
                    sim,
                    muted: Some(false),
                },
                rang_at: Instant::now(),
            });
            id
        };
        self.push_calls();
        println!(">>> SIM dialling {number}");
        tokio::time::sleep(Duration::from_secs(3)).await;
        self.set_call(&id, |c| {
            if c.state == CallState::Dialing {
                c.state = CallState::Active;
                c.connected_at = Some(now());
            }
        });
    }

    // ---------- media ----------

    fn art_path(&self, track: usize) -> String {
        let dir = self.dir.join("art");
        let path = dir.join(format!("track-{track}.png"));
        if !path.exists() {
            let _ = std::fs::create_dir_all(&dir);
            let img = image::RgbImage::from_fn(300, 300, |x, y| {
                let c = (track as u32 * 53) % 255;
                image::Rgb([(x * 255 / 300) as u8 ^ c as u8, (y * 255 / 300) as u8, (255 - c) as u8])
            });
            let _ = img.save(&path);
        }
        // The CLI's event printer answers a picture request whose key is a file path.
        path.display().to_string()
    }

    fn post_media(&self) {
        let (track, playing, pos, at, vol) = {
            let s = self.state.lock().unwrap();
            (s.track, s.playing, s.position_ms, s.position_at, s.volume)
        };
        let (title, artist, album) = TRACKS[track % TRACKS.len()];
        let session = PostedMediaSession {
            id: "sim-player".into(),
            app_id: "com.example.music".into(),
            app_name: "Music".into(),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            duration_ms: Some(180_000),
            position_ms: Some(pos),
            position_at: at,
            rate: 1.0,
            state: if playing { MediaPlayback::Playing } else { MediaPlayback::Paused },
            actions: vec![MediaAction::Play, MediaAction::Pause, MediaAction::Toggle, MediaAction::Next, MediaAction::Previous, MediaAction::Seek, MediaAction::Stop],
            art_key: Some(self.art_path(track % TRACKS.len())),
        };
        let _ = self.hub.media_set(vec![session], Some(MediaVolume { level: vol, max: 15, muted: vol == 0 }));
    }

    /// The position now (the posted position advances while playing).
    fn freeze(s: &mut State) {
        if s.playing {
            s.position_ms += now().saturating_sub(s.position_at);
        }
        s.position_at = now();
    }

    fn media_next(&self, step: i64) {
        {
            let mut s = self.state.lock().unwrap();
            s.track = (s.track as i64 + step).rem_euclid(TRACKS.len() as i64) as usize;
            s.position_ms = 0;
            s.position_at = now();
            s.playing = true;
        }
        self.post_media();
    }

    fn media_command(&self, action: MediaAction, position_ms: Option<u64>) {
        {
            let mut s = self.state.lock().unwrap();
            Self::freeze(&mut s);
            match action {
                MediaAction::Play => s.playing = true,
                MediaAction::Pause | MediaAction::Stop => s.playing = false,
                MediaAction::Toggle => s.playing = !s.playing,
                MediaAction::Seek => s.position_ms = position_ms.unwrap_or(0).min(180_000),
                MediaAction::Next | MediaAction::Previous => {}
            }
        }
        match action {
            MediaAction::Next => self.media_next(1),
            MediaAction::Previous => self.media_next(-1),
            _ => self.post_media(),
        }
    }

    // ---------- reacting to other devices ----------

    async fn on_event(self: Arc<Self>, ev: HubEvent) {
        match ev {
            HubEvent::SmsSendRequested(r) => {
                let fail = self.state.lock().unwrap().sms_fail;
                tokio::time::sleep(Duration::from_millis(1500)).await;
                if fail {
                    let _ = self.hub.sms_send_result(&r.request_id, false, Some("no signal (simulated)".into()), None).await;
                    return;
                }
                let thread = CONTACTS.iter().position(|c| c.1 == r.address).map(|i| format!("t{i}")).unwrap_or_else(|| r.address.clone());
                let id = format!("out-{}", r.request_id);
                let m = PostedSms {
                    id: id.clone(),
                    thread,
                    address: r.address.clone(),
                    contact_name: CONTACTS.iter().find(|c| c.1 == r.address).map(|c| c.0.to_string()),
                    direction: SmsDirection::Outgoing,
                    body: r.body.clone(),
                    attachments: 0,
                    kind: SmsKind::Sms,
                    time: 0,
                    read: true,
                    status: SmsStatus::Sent,
                    sim: r.sim,
                };
                let _ = self.hub.sms_upsert(vec![m]);
                let _ = self.hub.sms_send_result(&r.request_id, true, None, Some(id)).await;
            }
            HubEvent::SmsMarkReadRequested(r) => {
                // Mark the conversation's messages read, as the phone would.
                let me = self.hub.get_self().id;
                if let Ok(msgs) = self.hub.list_sms(&me, &r.thread, None, None, 500) {
                    let changed: Vec<PostedSms> = msgs
                        .into_iter()
                        .filter(|m| !m.read)
                        .map(|m| PostedSms {
                            id: m.id,
                            thread: m.thread,
                            address: m.address,
                            contact_name: m.contact_name,
                            direction: m.direction,
                            body: m.body,
                            attachments: m.attachments,
                            kind: m.kind,
                            time: m.time,
                            read: true,
                            status: m.status,
                            sim: m.sim,
                        })
                        .collect();
                    let _ = self.hub.sms_upsert(changed);
                }
            }
            HubEvent::CallActionRequested(r) => {
                let res = self.call_action(&r.call_id, r.action);
                let _ = self.hub.call_request_result(&r.request_id, res.is_ok(), res.err()).await;
            }
            HubEvent::DialRequested(r) => {
                let _ = self.hub.call_request_result(&r.request_id, true, None).await;
                tokio::spawn(self.clone().dial(r.number, r.sim));
            }
            HubEvent::MediaCommandRequested(r) => self.media_command(r.action, r.position_ms),
            HubEvent::MediaVolumeRequested(r) => {
                self.state.lock().unwrap().volume = r.level.min(15);
                self.post_media();
            }
            HubEvent::NotificationActionRequested(r) => println!(">>> SIM would perform '{}' on '{}' ({:?})", r.action_id, r.key, r.text),
            HubEvent::NotificationDismissRequested(r) => println!(">>> SIM notification '{}' dismissed from another device", r.key),
            HubEvent::ScreenStartRequested(r) => self.screen_requested(r).await,
            HubEvent::ScreenStopped(r) => {
                if let Some(run) = self.screen.lock().unwrap().take().filter(|run| run.id == r.session_id) {
                    run.stop.store(true, Ordering::SeqCst);
                    println!(">>> SIM screen sharing stopped: {}", r.reason);
                }
            }
            _ => {}
        }
    }

    // ---------- the screen ----------

    async fn screen_requested(self: Arc<Self>, r: ScreenStartRequest) {
        let mode = self.state.lock().unwrap().screen_mode;
        println!(">>> SIM screen request from {}: answering '{mode:?}' after a moment", &r.from[..10]);
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let res = match mode {
            ScreenMode::Ignore => return,
            ScreenMode::Decline => self.hub.screen_decline(&r.session_id, "declined on the phone").await,
            ScreenMode::Busy => self.hub.screen_decline(&r.session_id, "busy: the phone is sharing its screen elsewhere").await,
            ScreenMode::Accept => {
                let run = Arc::new(ScreenRun::new(&r.session_id));
                let handler = Arc::new(SimScreenHandler(run.clone()));
                let (w, h) = run.size();
                match self.hub.screen_accept(&r.session_id, w as i32, h as i32, 0, false, ScreenControl::Touch, handler).await {
                    Ok(()) => {
                        if let Some(old) = self.screen.lock().unwrap().replace(run.clone()) {
                            old.stop.store(true, Ordering::SeqCst);
                        }
                        let (hub, handle) = (self.hub.clone(), tokio::runtime::Handle::current());
                        std::thread::Builder::new().name("sim-screen".into()).spawn(move || run.encode_loop(hub, handle)).ok();
                        Ok(())
                    }
                    Err(e) => Err(e),
                }
            }
        };
        if let Err(e) = res {
            println!(">>> SIM screen answer failed: {e}");
        }
    }

    // ---------- commands ----------

    async fn command(self: Arc<Self>, words: &[String]) -> Option<Result<(), String>> {
        let w: Vec<&str> = words.iter().map(String::as_str).collect();
        let r = match w.as_slice() {
            ["help"] => {
                println!("{HELP}");
                Ok(())
            }
            ["help-all"] => {
                println!("{}", include_str!("usage.txt"));
                Ok(())
            }
            ["sms"] => {
                self.incoming_sms();
                Ok(())
            }
            ["sms", "fail", onoff] => crate::phase2::parse_bool(onoff).map(|on| {
                self.state.lock().unwrap().sms_fail = on;
                println!(">>> SIM sends now {}", if on { "fail" } else { "succeed" });
            }),
            ["call"] => {
                self.incoming_call(None);
                Ok(())
            }
            ["call", "end"] => {
                let ids: Vec<(String, CallDirection, CallState)> = self.state.lock().unwrap().calls.iter().map(|c| (c.info.id.clone(), c.info.direction, c.info.state)).collect();
                for (id, dir, st) in ids {
                    let kind = match (dir, st) {
                        (CallDirection::Outgoing, _) => CallKind::Outgoing,
                        (_, CallState::Ringing) => CallKind::Missed,
                        _ => CallKind::Incoming,
                    };
                    self.end_call(&id, kind);
                }
                Ok(())
            }
            ["call", n] => match n.parse::<usize>() {
                Ok(n) if (1..=CONTACTS.len()).contains(&n) => {
                    self.incoming_call(Some(n - 1));
                    Ok(())
                }
                _ => Err(format!("call 1 to {}", CONTACTS.len())),
            },
            ["notify"] => {
                self.notification();
                Ok(())
            }
            ["clip"] => {
                self.copy();
                Ok(())
            }
            ["play"] => {
                self.media_command(MediaAction::Play, None);
                Ok(())
            }
            ["pause"] => {
                self.media_command(MediaAction::Pause, None);
                Ok(())
            }
            ["next"] => {
                self.media_next(1);
                Ok(())
            }
            ["battery", n] => match n.parse::<f32>() {
                Ok(v) => {
                    self.state.lock().unwrap().battery = v.clamp(0.0, 100.0);
                    self.hub.status_changed();
                    Ok(())
                }
                Err(_) => Err("battery 0 to 100".into()),
            },
            ["charge", onoff] => crate::phase2::parse_bool(onoff).map(|on| {
                self.state.lock().unwrap().charging = on;
                self.hub.status_changed();
            }),
            ["screen", m] if parse_mode(m).is_ok() => {
                self.state.lock().unwrap().screen_mode = parse_mode(m).unwrap_or(ScreenMode::Accept);
                println!(">>> SIM screen requests: {m}");
                Ok(())
            }
            ["rotate"] => match self.screen.lock().unwrap().clone() {
                Some(run) => {
                    run.rotate.store(true, Ordering::SeqCst);
                    Ok(())
                }
                None => Err("the screen is not being shared".into()),
            },
            _ => return None,
        };
        Some(r)
    }
}

/// A notification icon: a small coloured square.
fn icon_png(n: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(48, 48, |x, y| image::Rgb([(n * 70 % 255) as u8, (x * 5) as u8, (y * 5) as u8]));
    let mut out = std::io::Cursor::new(vec![]);
    let _ = img.write_to(&mut out, image::ImageFormat::Png);
    out.into_inner()
}

// ---------------------------------------------------------------- the shared screen

/// Portrait size of the shared screen: phone proportions (9:16 rounded to whole macroblocks).
pub const SCREEN_W: usize = 352;
pub const SCREEN_H: usize = 640;
const SCREEN_FPS: u64 = 15;
const KEY_EVERY: u32 = 30;

/// One sharing session: what the viewer asked for, and the encoder thread's state.
struct ScreenRun {
    id: String,
    stop: AtomicBool,
    rotate: AtomicBool,
    key_wanted: AtomicBool,
    landscape: AtomicBool,
    /// Where touches landed (0..1 of the picture), newest last.
    dots: Mutex<VecDeque<(f32, f32, bool)>>,
    frames: AtomicU32,
}

impl ScreenRun {
    fn new(id: &str) -> ScreenRun {
        ScreenRun {
            id: id.into(),
            stop: AtomicBool::new(false),
            rotate: AtomicBool::new(false),
            key_wanted: AtomicBool::new(true),
            landscape: AtomicBool::new(false),
            dots: Mutex::new(VecDeque::new()),
            frames: AtomicU32::new(0),
        }
    }

    fn size(&self) -> (usize, usize) {
        if self.landscape.load(Ordering::SeqCst) { (SCREEN_H, SCREEN_W) } else { (SCREEN_W, SCREEN_H) }
    }

    /// Draws and pushes frames until stopped (on its own thread).
    fn encode_loop(self: Arc<Self>, hub: Hub, rt: tokio::runtime::Handle) {
        let (mut w, mut h) = self.size();
        let mut enc = Encoder::new(w, h);
        let t0 = Instant::now();
        let mut n = 0u32;
        while !self.stop.load(Ordering::SeqCst) {
            if self.rotate.swap(false, Ordering::SeqCst) {
                self.landscape.store(!self.landscape.load(Ordering::SeqCst), Ordering::SeqCst);
                (w, h) = self.size();
                enc = Encoder::new(w, h);
                let r = rt.block_on(hub.screen_source_changed(&self.id, w as i32, h as i32, if w > h { 90 } else { 0 }, ScreenControl::Touch));
                println!(">>> SIM screen turned to {w}x{h} ({r:?})");
                self.key_wanted.store(true, Ordering::SeqCst);
            }
            let frame = self.draw(w, h, n);
            let key = self.key_wanted.swap(false, Ordering::SeqCst) || n.is_multiple_of(KEY_EVERY);
            let pts = t0.elapsed().as_micros() as i64;
            if key {
                let _ = hub.screen_push_video(&self.id, true, false, pts, enc.config());
            }
            let (data, key) = enc.encode(&frame, key);
            if hub.screen_push_video(&self.id, false, key, pts, data).is_err() {
                break;
            }
            n += 1;
            self.frames.store(n, Ordering::SeqCst);
            let next = t0 + Duration::from_millis(n as u64 * 1000 / SCREEN_FPS);
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
        }
    }

    /// A test pattern: colour bars, a bouncing square, a running bar, and the viewer's touches.
    fn draw(&self, w: usize, h: usize, n: u32) -> Frame {
        let mut f = Frame::new(w, h);
        f.fill(0, 0, w, h, [24, 26, 32]);
        let bars = [[230, 230, 230], [230, 230, 40], [40, 230, 230], [40, 230, 40], [230, 40, 230], [230, 40, 40], [40, 40, 230]];
        let bw = w / bars.len();
        for (i, c) in bars.iter().enumerate() {
            f.fill(i * bw, 0, bw, h / 8, *c);
        }
        // A square bouncing around (it changes few macroblocks per frame).
        let size = 48usize;
        let (span_x, span_y) = ((w - size) as u32, (h - size - h / 8) as u32);
        let bounce = |t: u32, span: u32| {
            let p = t % (2 * span.max(1));
            if p > span { 2 * span - p } else { p }
        };
        let (x, y) = (bounce(n * 6, span_x) as usize, (h / 8) + bounce(n * 4, span_y) as usize);
        f.fill(x, y, size, size, [255, 160, 32]);
        // A bar that fills once a second: frames keep coming.
        let filled = ((n % SCREEN_FPS as u32) as usize + 1) * w / SCREEN_FPS as usize;
        f.fill(0, h - 8, filled, 8, [60, 200, 120]);
        // The viewer's touches: a dot where each landed, white while down.
        for (dx, dy, down) in self.dots.lock().unwrap().iter() {
            let (cx, cy) = ((dx * w as f32) as usize, (dy * h as f32) as usize);
            f.fill(cx.saturating_sub(5), cy.saturating_sub(5), 11, 11, if *down { [255, 255, 255] } else { [80, 160, 255] });
        }
        f
    }
}

/// What the viewer sends: input is printed and drawn; key-frame requests honoured.
struct SimScreenHandler(Arc<ScreenRun>);

impl ScreenSourceHandler for SimScreenHandler {
    fn input(&self, _session_id: String, events: Vec<ScreenInput>) {
        let mut dots = self.0.dots.lock().unwrap();
        for e in events {
            match &e {
                ScreenInput::Touch { action, x, y, .. } => {
                    dots.push_back((*x, *y, matches!(action, TouchAction::Down | TouchAction::Move)));
                    while dots.len() > 40 {
                        dots.pop_front();
                    }
                }
                ScreenInput::Key { key } => println!(">>> SIM screen key {key:?}"),
                ScreenInput::Text { text } => println!(">>> SIM screen text {text:?}"),
                ScreenInput::Scroll { dx, dy, .. } => println!(">>> SIM screen scroll {dx} {dy}"),
            }
            if let ScreenInput::Touch { action, x, y, t_ms, .. } = e
                && !matches!(action, TouchAction::Move)
            {
                println!(">>> SIM screen touch {action:?} at {x:.3},{y:.3} (t_ms {t_ms:?})");
            }
        }
    }

    fn keyframe_requested(&self, _session_id: String) {
        self.0.key_wanted.store(true, Ordering::SeqCst);
    }

    fn set_bitrate(&self, _session_id: String, bitrate: i32) {
        println!(">>> SIM screen asked for {bitrate} bit/s (this test encoder does not compress)");
    }
}

/// Writes a short stream of the test pattern to `path` (Annex B), for checking it with an
/// independent decoder: `axihub-cli simulate h264 <file>`.
pub fn write_test_stream(path: &Path, frames: u32) -> std::io::Result<()> {
    let run = ScreenRun::new("test");
    let mut enc = Encoder::new(SCREEN_W, SCREEN_H);
    let mut out = vec![];
    for n in 0..frames {
        if n == frames / 2 {
            run.dots.lock().unwrap().push_back((0.5, 0.5, true));
        }
        let key = n.is_multiple_of(KEY_EVERY);
        if key {
            out.extend(enc.config());
        }
        out.extend(enc.encode(&run.draw(SCREEN_W, SCREEN_H, n), key).0);
    }
    std::fs::write(path, out)
}
