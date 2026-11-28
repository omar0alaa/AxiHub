//! Embedded sessions against a fake adb server and a fake scrcpy server, both in this process.
//!
//! The fake adb server speaks the socket protocol on the test's adb port: `host:version`,
//! `host:transport:`, `sync:` (push), `shell:`, `reverse:` and `host-serial:...:forward`. Its shell
//! runs a fake scrcpy server when asked to start `com.genymobile.scrcpy.Server`: it checks the
//! pushed file and the version, deletes the file like scrcpy's clean-up process does, connects
//! through the reverse tunnel (or accepts through the forward one, with the dummy byte), sends the
//! device name, the codec, session headers, a configuration packet, a key frame and frames, and
//! records every control message it receives (answering clipboard requests and key-frame
//! requests). `ps`, `ls`, `rm -f` and `pkill -f` work on its state, so the clean-up checks run
//! against it too.

mod common;

use axihub_devicetools::embed::protocol::*;
use axihub_devicetools::embed::*;
use axihub_devicetools::{Adb, InputMode};
use common::Fake;
use serde_json::json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot};

const SERIAL: &str = "FAKE-0001";
const SPS_PPS: &[u8] = &[0, 0, 0, 1, 0x67, 0x42, 0xC0, 0x1F, 0xAA, 0, 0, 0, 1, 0x68, 0xCE, 0x3C, 0x80];

#[derive(Clone, Default)]
struct Behavior {
    refuse_reverse: bool,
    /// The server stops with an encoder error after this many frames.
    fail_after_frames: Option<u32>,
    /// The server ignores closed sockets and only goes when killed.
    stubborn: bool,
    /// Swap width and height after this many frames (a rotation).
    rotate_after: Option<u32>,
    /// The server starts but never connects.
    never_connect: bool,
    frame_interval_ms: u64,
}

struct RunningServer {
    cmdline: String,
    kill: Option<oneshot::Sender<()>>,
}

#[derive(Default)]
struct Dev {
    present: AtomicBool,
    fs: Mutex<HashMap<String, Vec<u8>>>,
    reverses: Mutex<Vec<(String, String)>>,
    forwards: Mutex<Vec<(u16, String, tokio::task::JoinHandle<()>)>>,
    abstract_sockets: Mutex<HashMap<String, mpsc::UnboundedSender<TcpStream>>>,
    servers: Mutex<HashMap<String, RunningServer>>,
    control_log: Mutex<Vec<Vec<u8>>>,
    shell_log: Mutex<Vec<String>>,
    behavior: Mutex<Behavior>,
    servers_started: AtomicUsize,
    /// The device's screen is off: the fake server sends no frames and `dumpsys power` says so.
    asleep: AtomicBool,
}

impl Dev {
    fn control_messages(&self) -> Vec<Vec<u8>> {
        self.control_log.lock().unwrap().clone()
    }
    fn running(&self) -> usize {
        self.servers.lock().unwrap().len()
    }
}

/// Fields drop in order: the helper's `Drop` sends `host:kill` and waits for the answer, so
/// the fake server must still be running then; it is stopped last.
struct FakeAdb {
    adb: Adb,
    _fake: Fake,
    dev: Arc<Dev>,
    _task: AbortOnDrop,
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn fake_adb(behavior: Behavior) -> FakeAdb {
    let fake = Fake::new(json!({ "devices": [] }));
    let listener = TcpListener::bind(("127.0.0.1", fake.port)).await.unwrap();
    let dev = Arc::new(Dev::default());
    dev.present.store(true, Ordering::SeqCst);
    *dev.behavior.lock().unwrap() = Behavior { frame_interval_ms: if behavior.frame_interval_ms == 0 { 10 } else { behavior.frame_interval_ms }, ..behavior };
    let d = dev.clone();
    let task = tokio::spawn(async move {
        loop {
            let Ok((s, _)) = listener.accept().await else { break };
            tokio::spawn(handle_conn(d.clone(), s));
        }
    });
    let adb = fake.adb();
    FakeAdb { adb, _fake: fake, dev, _task: AbortOnDrop(task) }
}

async fn read_req(s: &mut TcpStream) -> Option<String> {
    let mut len = [0u8; 4];
    s.read_exact(&mut len).await.ok()?;
    let n = usize::from_str_radix(std::str::from_utf8(&len).ok()?, 16).ok()?;
    let mut body = vec![0u8; n];
    s.read_exact(&mut body).await.ok()?;
    Some(String::from_utf8_lossy(&body).into_owned())
}

async fn okay(s: &mut TcpStream) {
    let _ = s.write_all(b"OKAY").await;
}

async fn fail(s: &mut TcpStream, msg: &str) {
    let _ = s.write_all(format!("FAIL{:04x}{msg}", msg.len()).as_bytes()).await;
}

async fn hex_string(s: &mut TcpStream, text: &str) {
    let _ = s.write_all(format!("{:04x}{text}", text.len()).as_bytes()).await;
}

async fn handle_conn(dev: Arc<Dev>, mut s: TcpStream) {
    let Some(req) = read_req(&mut s).await else { return };
    if req == "host:version" {
        let _ = s.write_all(b"OKAY00040029").await;
    } else if req == "host:kill" {
        okay(&mut s).await;
    } else if let Some(serial) = req.strip_prefix("host:transport:") {
        if serial != SERIAL || !dev.present.load(Ordering::SeqCst) {
            fail(&mut s, &format!("device '{serial}' not found")).await;
            return;
        }
        okay(&mut s).await;
        let Some(svc) = read_req(&mut s).await else { return };
        device_service(dev, s, svc).await;
    } else if let Some(rest) = req.strip_prefix("host-serial:") {
        let (serial, cmd) = rest.split_once(':').unwrap();
        if serial != SERIAL || !dev.present.load(Ordering::SeqCst) {
            fail(&mut s, &format!("device '{serial}' not found")).await;
            return;
        }
        if let Some(spec) = cmd.strip_prefix("forward:norebind:") {
            let (local, remote) = spec.split_once(';').unwrap();
            assert_eq!(local, "tcp:0");
            let l = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let port = l.local_addr().unwrap().port();
            let d = dev.clone();
            let name = remote.to_string();
            let task = tokio::spawn(async move {
                loop {
                    let Ok((c, _)) = l.accept().await else { break };
                    // Like adb: with nothing listening on the device the connection is accepted
                    // and closed at once.
                    let target = d.abstract_sockets.lock().unwrap().get(&name).cloned();
                    if let Some(t) = target {
                        let _ = t.send(c);
                    }
                }
            });
            dev.forwards.lock().unwrap().push((port, remote.to_string(), task));
            okay(&mut s).await;
            okay(&mut s).await;
            hex_string(&mut s, &port.to_string()).await;
        } else if let Some(local) = cmd.strip_prefix("killforward:") {
            let port: u16 = local.trim_start_matches("tcp:").parse().unwrap();
            let removed = {
                let mut f = dev.forwards.lock().unwrap();
                match f.iter().position(|x| x.0 == port) {
                    Some(i) => {
                        f.remove(i).2.abort();
                        true
                    }
                    None => false,
                }
            };
            if removed {
                okay(&mut s).await;
                okay(&mut s).await;
            } else {
                fail(&mut s, "listener not found").await;
            }
        }
    } else if req == "host:list-forward" {
        okay(&mut s).await;
        let list: String = dev.forwards.lock().unwrap().iter().map(|(p, r, _)| format!("{SERIAL} tcp:{p} {r}\n")).collect();
        hex_string(&mut s, &list).await;
    }
}

async fn device_service(dev: Arc<Dev>, mut s: TcpStream, svc: String) {
    if svc == "sync:" {
        okay(&mut s).await;
        let mut path = String::new();
        let mut data = Vec::new();
        loop {
            let mut h = [0u8; 8];
            if s.read_exact(&mut h).await.is_err() {
                return;
            }
            let len = u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as usize;
            match &h[..4] {
                b"SEND" => {
                    let mut spec = vec![0u8; len];
                    s.read_exact(&mut spec).await.unwrap();
                    let spec = String::from_utf8(spec).unwrap();
                    path = spec.rsplit_once(',').unwrap().0.to_string();
                }
                b"DATA" => {
                    let mut chunk = vec![0u8; len];
                    s.read_exact(&mut chunk).await.unwrap();
                    data.extend(chunk);
                }
                b"DONE" => {
                    dev.fs.lock().unwrap().insert(path.clone(), std::mem::take(&mut data));
                    let _ = s.write_all(b"OKAY\0\0\0\0").await;
                }
                b"QUIT" => return,
                _ => return,
            }
        }
    } else if let Some(cmd) = svc.strip_prefix("shell:") {
        okay(&mut s).await;
        dev.shell_log.lock().unwrap().push(cmd.to_string());
        fake_shell(dev, s, cmd.to_string()).await;
    } else if let Some(spec) = svc.strip_prefix("reverse:forward:norebind:") {
        okay(&mut s).await;
        if dev.behavior.lock().unwrap().refuse_reverse {
            fail(&mut s, "cannot bind listener: reverse is not supported").await;
            return;
        }
        let (remote, local) = spec.split_once(';').unwrap();
        dev.reverses.lock().unwrap().push((remote.to_string(), local.to_string()));
        okay(&mut s).await;
    } else if let Some(remote) = svc.strip_prefix("reverse:killforward:") {
        okay(&mut s).await;
        let removed = {
            let mut r = dev.reverses.lock().unwrap();
            let before = r.len();
            r.retain(|(rm, _)| rm != remote);
            r.len() != before
        };
        if removed { okay(&mut s).await } else { fail(&mut s, "listener not found").await }
    } else if svc == "reverse:list-forward" {
        okay(&mut s).await;
        let list: String = dev.reverses.lock().unwrap().iter().map(|(r, l)| format!("host-1 {r} {l}\n")).collect();
        hex_string(&mut s, &list).await;
    }
}

/// `scid=[0]123abcd` to `scid=0123abcd`.
fn unbracket(p: &str) -> String {
    p.replace(['[', ']'], "")
}

async fn fake_shell(dev: Arc<Dev>, mut s: TcpStream, cmd: String) {
    if cmd.contains("com.genymobile.scrcpy.Server") {
        fake_server(dev, s, cmd).await;
    } else if cmd.starts_with("dumpsys power") {
        let state = if dev.asleep.load(Ordering::SeqCst) { "Asleep" } else { "Awake" };
        let _ = s.write_all(format!("  mWakefulness={state}\n").as_bytes()).await;
    } else if cmd.starts_with("ps -A") {
        let pattern = cmd.split('\'').nth(1).map(unbracket).unwrap_or_default();
        let mut out = String::new();
        for srv in dev.servers.lock().unwrap().values() {
            if srv.cmdline.contains(&pattern) {
                out.push_str(&srv.cmdline);
                out.push('\n');
            }
        }
        if let Some(path) = cmd.split("; ls ").nth(1).and_then(|r| r.split_whitespace().next())
            && dev.fs.lock().unwrap().contains_key(path) {
                out.push_str(path);
                out.push('\n');
            }
        let _ = s.write_all(out.as_bytes()).await;
    } else if let Some(path) = cmd.strip_prefix("rm -f ") {
        dev.fs.lock().unwrap().remove(path.trim());
    } else if let Some(p) = cmd.strip_prefix("pkill -f ") {
        let pattern = unbracket(p.trim_matches('\''));
        let mut servers = dev.servers.lock().unwrap();
        for srv in servers.values_mut() {
            if srv.cmdline.contains(&pattern)
                && let Some(k) = srv.kill.take() {
                    let _ = k.send(());
                }
        }
    }
}

fn arg<'a>(args: &'a [&'a str], key: &str) -> Option<&'a str> {
    args.iter().find_map(|a| a.strip_prefix(&format!("{key}=")))
}

async fn fake_server(dev: Arc<Dev>, mut shell: TcpStream, cmd: String) {
    let words: Vec<&str> = cmd.split_whitespace().collect();
    let jar = words[0].strip_prefix("CLASSPATH=").unwrap().to_string();
    let at = words.iter().position(|w| *w == "com.genymobile.scrcpy.Server").unwrap();
    let version = words[at + 1];
    let args = &words[at + 2..];
    let pushed = dev.fs.lock().unwrap().get(&jar).cloned();
    if pushed.as_deref() != Some(b"fake server".as_slice()) {
        let _ = shell.write_all(b"Error: Could not find or load main class com.genymobile.scrcpy.Server\n").await;
        return;
    }
    if version != "5.0.1" {
        let _ = shell
            .write_all(format!("[server] ERROR: Exception on thread main\n[server] ERROR: The server version (5.0.1) does not match the client ({version})\n").as_bytes())
            .await;
        return;
    }
    // scrcpy's clean-up process deletes the file as soon as it starts.
    dev.fs.lock().unwrap().remove(&jar);
    let scid = arg(args, "scid").unwrap().to_string();
    let forward = arg(args, "tunnel_forward") == Some("true");
    let audio = arg(args, "audio") != Some("false");
    let control = arg(args, "control") != Some("false");
    let max_size: u32 = arg(args, "max_size").and_then(|v| v.parse().ok()).unwrap_or(0);
    let (kill_tx, mut kill_rx) = oneshot::channel();
    dev.servers.lock().unwrap().insert(scid.clone(), RunningServer { cmdline: cmd.clone(), kill: Some(kill_tx) });
    dev.servers_started.fetch_add(1, Ordering::SeqCst);
    let b = dev.behavior.lock().unwrap().clone();
    let _ = shell.write_all(b"[server] INFO: Device: [Fake] Fake Phone (Android 16)\n").await;

    let body = async {
        if b.never_connect {
            std::future::pending::<()>().await;
        }
        let name = format!("localabstract:scrcpy_{scid}");
        let count = 1 + audio as usize + control as usize;
        let mut sockets = Vec::new();
        if forward {
            let (tx, mut rx) = mpsc::unbounded_channel();
            dev.abstract_sockets.lock().unwrap().insert(name.clone(), tx);
            for i in 0..count {
                let mut c = rx.recv().await.unwrap();
                if i == 0 {
                    c.write_all(&[0]).await.unwrap();
                }
                sockets.push(c);
            }
            dev.abstract_sockets.lock().unwrap().remove(&name);
        } else {
            let local = dev.reverses.lock().unwrap().iter().find(|(r, _)| *r == name).map(|(_, l)| l.clone()).expect("no reverse tunnel");
            let port: u16 = local.trim_start_matches("tcp:").parse().unwrap();
            for _ in 0..count {
                sockets.push(TcpStream::connect(("127.0.0.1", port)).await.unwrap());
            }
        }
        let mut video = sockets.remove(0);
        let audio_sock = if audio { Some(sockets.remove(0)) } else { None };
        let control_sock = if control { Some(sockets.remove(0)) } else { None };
        let mut meta = [0u8; DEVICE_NAME_FIELD_LENGTH];
        meta[..10].copy_from_slice(b"Fake Phone");
        video.write_all(&meta).await.unwrap();
        video.write_all(&VideoCodec::H264.id().to_be_bytes()).await.unwrap();
        let _audio_keep = match audio_sock {
            Some(mut a) => {
                a.write_all(&AudioCodec::Opus.id().to_be_bytes()).await.unwrap();
                Some(a)
            }
            None => None,
        };
        let (reset_tx, mut reset_rx) = mpsc::unbounded_channel::<()>();
        let control_done = Arc::new(AtomicBool::new(!control));
        if let Some(c) = control_sock {
            let d = dev.clone();
            let done = control_done.clone();
            tokio::spawn(async move {
                let (mut r, mut w) = c.into_split();
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    let n = match r.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    buf.extend_from_slice(&chunk[..n]);
                    while let Some(len) = control_message_len(&buf).unwrap() {
                        let m: Vec<u8> = buf.drain(..len).collect();
                        match m[0] {
                            8 => {
                                let _ = w.write_all(&encode_device_message(&DeviceMessage::Clipboard { text: "device clip".into() })).await;
                            }
                            9 => {
                                let seq = u64::from_be_bytes(m[1..9].try_into().unwrap());
                                let _ = w.write_all(&encode_device_message(&DeviceMessage::AckClipboard { sequence: seq })).await;
                            }
                            17 => {
                                let _ = reset_tx.send(());
                            }
                            _ => {}
                        }
                        d.control_log.lock().unwrap().push(m);
                    }
                }
                done.store(true, Ordering::SeqCst);
            });
        }
        let (mut w, mut h) = (1080u32, 2400u32);
        if max_size > 0 {
            let scale = max_size as f64 / h.max(w) as f64;
            w = ((w as f64 * scale) as u32) & !7;
            h = ((h as f64 * scale) as u32) & !7;
        }
        let mut frames = 0u32;
        let mut pts = 0u64;
        let send_head = |v: &mut Vec<u8>, w: u32, h: u32| {
            v.extend_from_slice(&encode_session_header(w, h, false));
            v.extend_from_slice(&encode_media_header(true, false, 0, SPS_PPS.len() as u32));
            v.extend_from_slice(SPS_PPS);
        };
        let mut out = Vec::new();
        send_head(&mut out, w, h);
        let mut key_next = true;
        loop {
            if reset_rx.try_recv().is_ok() {
                send_head(&mut out, w, h);
                key_next = true;
            }
            if b.rotate_after == Some(frames) {
                std::mem::swap(&mut w, &mut h);
                send_head(&mut out, w, h);
                key_next = true;
            }
            let payload: Vec<u8> = if key_next { vec![0, 0, 0, 1, 0x65, 0x88, 0x84, 0x00, 0x33] } else { vec![0, 0, 0, 1, 0x41, 0x9a, (frames & 0xff) as u8] };
            out.extend_from_slice(&encode_media_header(false, key_next, pts, payload.len() as u32));
            out.extend_from_slice(&payload);
            key_next = false;
            if dev.asleep.load(Ordering::SeqCst) {
                // Screen off: nothing new to capture.
                out.clear();
                tokio::time::sleep(Duration::from_millis(b.frame_interval_ms)).await;
                continue;
            }
            if video.write_all(&out).await.is_err() && !b.stubborn {
                return;
            }
            out.clear();
            frames += 1;
            pts += 16_666;
            if b.fail_after_frames == Some(frames) {
                let _ = shell.write_all(b"[server] ERROR: Encoding error: android.media.MediaCodec$CodecException: Error 0xfffffff4\n").await;
                return;
            }
            if control_done.load(Ordering::SeqCst) && control && !b.stubborn {
                return;
            }
            tokio::time::sleep(Duration::from_millis(b.frame_interval_ms)).await;
        }
    };
    tokio::select! {
        _ = body => {
            if b.stubborn {
                let _ = (&mut kill_rx).await;
            }
        }
        _ = &mut kill_rx => {}
    }
    dev.servers.lock().unwrap().remove(&scid);
    // Dropping the shell socket is the server process exiting.
}

async fn next_item(rx: &mut mpsc::Receiver<VideoItem>) -> VideoItem {
    tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.expect("no video item within 5 s").expect("video stream closed")
}

async fn wait_for<F: Fn() -> bool>(f: F) -> bool {
    for _ in 0..200 {
        if f() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    f()
}

fn pos(x: i32, y: i32) -> Position {
    Position { x, y, frame_width: 864, frame_height: 1920 }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_session_streams_controls_and_leaves_nothing_behind() {
    let f = fake_adb(Behavior::default()).await;
    let session = f.adb.embed().start(EmbedOptions::new(SERIAL)).await.unwrap();
    let mut events = session.subscribe();
    let mut video = session.take_video().unwrap();
    let info = session.wait_ready(Duration::from_secs(10)).await.unwrap();
    assert_eq!(info.device_name, "Fake Phone");
    assert_eq!(info.video_codec, VideoCodec::H264);
    assert_eq!(info.tunnel, TunnelMode::Reverse);
    assert_eq!(info.audio_codec, None);

    // The stream: size, configuration, key frame, then frames with growing timestamps.
    assert_eq!(next_item(&mut video).await, VideoItem::Session { width: 864, height: 1920, client_resized: false });
    match next_item(&mut video).await {
        VideoItem::Packet(p) => {
            assert!(p.config && !p.key_frame);
            assert_eq!(&p.data[..], SPS_PPS);
        }
        other => panic!("expected the configuration packet, got {other:?}"),
    }
    let mut last_pts = None;
    for i in 0..5 {
        match next_item(&mut video).await {
            VideoItem::Packet(p) => {
                assert_eq!(p.key_frame, i == 0);
                assert!(!p.config);
                assert!(last_pts.is_none_or(|l| p.pts_us > l));
                assert!(p.received_unix_ms > 1.6e12);
                last_pts = Some(p.pts_us);
            }
            other => panic!("expected a frame, got {other:?}"),
        }
    }
    assert_eq!(session.status().width, 864);
    // The server was started with the right options, and the tunnel is already gone.
    let cmd = f.dev.shell_log.lock().unwrap().iter().find(|c| c.contains("app_process")).cloned().unwrap();
    assert!(cmd.contains("max_size=1920") && cmd.contains("audio=false") && cmd.contains("video_codec=h264"), "{cmd}");
    assert!(!cmd.contains("tunnel_forward"));
    assert!(f.dev.reverses.lock().unwrap().is_empty(), "the reverse tunnel should be removed once connected");

    // Control: every typed method arrives as scrcpy's bytes.
    let c = session.control();
    c.touch(TouchAction::Down, 0, pos(10, 20), 1.0).unwrap();
    c.touch(TouchAction::Move, 0, pos(15, 25), 0.5).unwrap();
    c.touch(TouchAction::Up, 0, pos(15, 25), 1.0).unwrap();
    c.scroll(pos(1, 2), 0.0, -1.0).unwrap();
    c.key(KeyAction::Down, keycodes::VOLUME_DOWN, 0, 0).unwrap();
    c.key(KeyAction::Up, keycodes::VOLUME_DOWN, 0, 0).unwrap();
    c.text("hi").unwrap();
    c.back().unwrap();
    c.home().unwrap();
    c.app_switch().unwrap();
    c.rotate().unwrap();
    c.set_screen_power(false).unwrap();
    c.set_screen_power(true).unwrap();
    c.set_clipboard("from pc", false).await.unwrap();
    assert_eq!(c.get_clipboard(CopyKey::None).await.unwrap(), "device clip");
    c.set_input_mode(InputMode::Mouse).unwrap();
    c.hid_mouse_move(hid_buttons::LEFT, 200, -3).unwrap();
    c.hid_mouse_scroll(0, 0.0, 0.4).unwrap(); // not a whole notch yet: nothing sent
    c.hid_mouse_scroll(0, 0.0, 0.7).unwrap(); // now one notch
    c.hid_keyboard(hid_mods::LEFT_SHIFT, &[0x04]).unwrap();
    c.set_input_mode(InputMode::Touch).unwrap();
    assert!(wait_for(|| f.dev.control_messages().iter().filter(|m| m[0] == 14).count() == 2).await);
    let log = f.dev.control_messages();
    let expect = vec![
        ControlMessage::InjectTouch { action: MotionAction::Down, pointer_id: 0, position: pos(10, 20), pressure: 1.0, action_button: 0, buttons: 0 },
        ControlMessage::InjectTouch { action: MotionAction::Move, pointer_id: 0, position: pos(15, 25), pressure: 0.5, action_button: 0, buttons: 0 },
        ControlMessage::InjectTouch { action: MotionAction::Up, pointer_id: 0, position: pos(15, 25), pressure: 0.0, action_button: 0, buttons: 0 },
        ControlMessage::InjectScroll { position: pos(1, 2), hscroll: 0.0, vscroll: -1.0, buttons: 0 },
        ControlMessage::InjectKeycode { action: KeyAction::Down, keycode: 25, repeat: 0, metastate: 0 },
        ControlMessage::InjectKeycode { action: KeyAction::Up, keycode: 25, repeat: 0, metastate: 0 },
        ControlMessage::InjectText { text: "hi".into() },
        ControlMessage::BackOrScreenOn { action: KeyAction::Down },
        ControlMessage::BackOrScreenOn { action: KeyAction::Up },
        ControlMessage::InjectKeycode { action: KeyAction::Down, keycode: 3, repeat: 0, metastate: 0 },
        ControlMessage::InjectKeycode { action: KeyAction::Up, keycode: 3, repeat: 0, metastate: 0 },
        ControlMessage::InjectKeycode { action: KeyAction::Down, keycode: 187, repeat: 0, metastate: 0 },
        ControlMessage::InjectKeycode { action: KeyAction::Up, keycode: 187, repeat: 0, metastate: 0 },
        ControlMessage::RotateDevice,
        ControlMessage::SetDisplayPower { on: false },
        ControlMessage::SetDisplayPower { on: true },
        ControlMessage::SetClipboard { sequence: 1, text: "from pc".into(), paste: false },
        ControlMessage::GetClipboard { copy_key: CopyKey::None },
        ControlMessage::UhidCreate { id: 1, vendor_id: 0, product_id: 0, name: String::new(), report_desc: HID_KEYBOARD_REPORT_DESC.to_vec() },
        ControlMessage::UhidCreate { id: 2, vendor_id: 0, product_id: 0, name: String::new(), report_desc: HID_MOUSE_REPORT_DESC.to_vec() },
        ControlMessage::UhidInput { id: 2, data: vec![1, 127, 0xFD, 0, 0] },
        ControlMessage::UhidInput { id: 2, data: vec![1, 73, 0, 0, 0] },
        ControlMessage::UhidInput { id: 2, data: vec![0, 0, 0, 1, 0] },
        ControlMessage::UhidInput { id: 1, data: vec![2, 0, 4, 0, 0, 0, 0, 0] },
        // Switching back releases everything, then removes both devices.
        ControlMessage::UhidInput { id: 1, data: vec![0; 8] },
        ControlMessage::UhidInput { id: 2, data: vec![0; 5] },
        ControlMessage::UhidDestroy { id: 2 },
        ControlMessage::UhidDestroy { id: 1 },
    ];
    let want: Vec<Vec<u8>> = expect.iter().map(|m| m.to_bytes()).collect();
    assert_eq!(log, want);
    assert_eq!(c.input_mode(), InputMode::Touch);

    // Events seen along the way.
    let mut seen = Vec::new();
    while let Ok(e) = events.try_recv() {
        seen.push(e);
    }
    assert!(seen.iter().any(|e| matches!(e, EmbedEvent::Starting { step: StartStep::Pushing })));
    assert!(seen.iter().any(|e| matches!(e, EmbedEvent::Ready(_))));
    assert!(seen.iter().any(|e| matches!(e, EmbedEvent::FirstFrame { width: 864, height: 1920, .. })));
    assert!(seen.iter().any(|e| matches!(e, EmbedEvent::InputMode { mode: InputMode::Mouse })));
    assert!(seen.iter().any(|e| matches!(e, EmbedEvent::ScreenPower { on: false })));
    assert!(seen.iter().any(|e| matches!(e, EmbedEvent::Log { text } if text.contains("Device: [Fake]"))));

    let end = session.stop().await;
    assert_eq!(end.reason, EmbedEndReason::StoppedByCaller);
    assert!(end.stats.video_packets >= 6 && end.stats.key_frames >= 1 && end.stats.config_packets >= 1);
    assert!(end.stats.millis_to_ready.is_some() && end.stats.millis_to_first_frame.is_some());
    assert!(wait_for(|| f.dev.running() == 0).await, "the server should exit when its sockets close");
    let left = session.leftovers().await.unwrap();
    assert!(left.is_clean(), "{left:?}");
    assert!(f.dev.fs.lock().unwrap().is_empty());
    // It was the sockets closing that ended the server, not a kill.
    assert!(!f.dev.shell_log.lock().unwrap().iter().any(|c| c.starts_with("pkill")));
    assert!(c.text("late").is_err(), "input after the end is refused");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn falls_back_to_a_forward_tunnel_and_removes_it() {
    let f = fake_adb(Behavior { refuse_reverse: true, ..Default::default() }).await;
    let session = f.adb.embed().start(EmbedOptions::new(SERIAL)).await.unwrap();
    let mut video = session.take_video().unwrap();
    let info = session.wait_ready(Duration::from_secs(10)).await.unwrap();
    assert_eq!(info.tunnel, TunnelMode::Forward);
    assert!(matches!(next_item(&mut video).await, VideoItem::Session { .. }));
    let cmd = f.dev.shell_log.lock().unwrap().iter().find(|c| c.contains("app_process")).cloned().unwrap();
    assert!(cmd.contains("tunnel_forward=true"));
    assert!(f.dev.forwards.lock().unwrap().is_empty(), "the forward should be removed once connected");
    let end = session.stop().await;
    assert_eq!(end.reason, EmbedEndReason::StoppedByCaller);
    assert!(session.leftovers().await.unwrap().is_clean());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reverse_only_fails_when_reverse_is_refused() {
    // Also covers waiting on a session that ended before anyone waited for it.
    let f = fake_adb(Behavior { refuse_reverse: true, ..Default::default() }).await;
    let mut o = EmbedOptions::new(SERIAL);
    o.tunnel = TunnelMode::Reverse;
    let session = f.adb.embed().start(o).await.unwrap();
    let err = session.wait_ready(Duration::from_secs(10)).await.unwrap_err();
    assert!(err.to_string().contains("reverse"), "{err}");
    let end = session.wait().await;
    assert_eq!(end.reason, EmbedEndReason::StartFailed);
    // The pushed file is removed even though the server never ran.
    assert!(f.dev.fs.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_rotation_arrives_in_order_with_an_event() {
    let f = fake_adb(Behavior { rotate_after: Some(3), ..Default::default() }).await;
    let session = f.adb.embed().start(EmbedOptions::new(SERIAL)).await.unwrap();
    let mut events = session.subscribe();
    let mut video = session.take_video().unwrap();
    let mut sizes = Vec::new();
    let mut after_rotation = Vec::new();
    for _ in 0..12 {
        match next_item(&mut video).await {
            VideoItem::Session { width, height, .. } => sizes.push((width, height)),
            VideoItem::Packet(p) if sizes.len() == 2 => after_rotation.push((p.config, p.key_frame)),
            _ => {}
        }
    }
    assert_eq!(sizes, vec![(864, 1920), (1920, 864)]);
    // After the new size: configuration, then a key frame.
    assert_eq!(after_rotation[0], (true, false));
    assert_eq!(after_rotation[1], (false, true));
    let mut resized = false;
    while let Ok(e) = events.try_recv() {
        resized |= matches!(e, EmbedEvent::Resized { width: 1920, height: 864 });
    }
    assert!(resized);
    assert_eq!(session.status().width, 1920);
    session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_failure_ends_the_session_with_the_reason() {
    let f = fake_adb(Behavior { fail_after_frames: Some(4), ..Default::default() }).await;
    let session = f.adb.embed().start(EmbedOptions::new(SERIAL)).await.unwrap();
    let _video = session.take_video().unwrap();
    let end = tokio::time::timeout(Duration::from_secs(10), session.wait()).await.unwrap();
    assert_eq!(end.reason, EmbedEndReason::ServerExited, "{end:?}");
    assert!(end.issues.iter().any(|i| i.raw.contains("Encoding error")), "{:?}", end.issues);
    assert!(end.message.contains("stopped on the device"), "{}", end.message);
    assert!(session.leftovers().await.unwrap().is_clean());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_disappearing_device_is_a_disconnection() {
    let f = fake_adb(Behavior::default()).await;
    let session = f.adb.embed().start(EmbedOptions::new(SERIAL)).await.unwrap();
    let mut video = session.take_video().unwrap();
    session.wait_ready(Duration::from_secs(10)).await.unwrap();
    next_item(&mut video).await;
    // The cable is pulled: adb forgets the device and its server dies with the connection.
    f.dev.present.store(false, Ordering::SeqCst);
    for srv in f.dev.servers.lock().unwrap().values_mut() {
        let _ = srv.kill.take().unwrap().send(());
    }
    let end = tokio::time::timeout(Duration::from_secs(10), session.wait()).await.unwrap();
    assert_eq!(end.reason, EmbedEndReason::DeviceDisconnected, "{end:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unknown_device_fails_to_start() {
    let f = fake_adb(Behavior::default()).await;
    let session = f.adb.embed().start(EmbedOptions::new("NOT-THERE")).await.unwrap();
    let end = tokio::time::timeout(Duration::from_secs(10), session.wait()).await.unwrap();
    assert_eq!(end.reason, EmbedEndReason::StartFailed);
    assert!(end.message.contains("NOT-THERE"), "{}", end.message);
    assert!(f.dev.fs.lock().unwrap().is_empty());
    assert!(f.adb.embed().start(EmbedOptions::new(" ")).await.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_version_mismatch_is_reported_from_the_device() {
    let f = fake_adb(Behavior::default()).await;
    let mut o = EmbedOptions::new(SERIAL);
    o.server_version = Some("4.0".into());
    let session = f.adb.embed().start(o).await.unwrap();
    let end = tokio::time::timeout(Duration::from_secs(10), session.wait()).await.unwrap();
    assert_eq!(end.reason, EmbedEndReason::StartFailed);
    assert!(end.message.contains("does not match the client"), "{}", end.message);
    assert!(session.leftovers().await.unwrap().is_clean());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_slow_consumer_loses_frames_until_a_key_frame() {
    let f = fake_adb(Behavior { frame_interval_ms: 2, ..Default::default() }).await;
    let mut o = EmbedOptions::new(SERIAL);
    o.video_queue = 8;
    let session = f.adb.embed().start(o).await.unwrap();
    let mut video = session.take_video().unwrap();
    session.wait_ready(Duration::from_secs(10)).await.unwrap();
    // Read nothing for a while.
    assert!(wait_for(|| session.stats().dropped_packets > 20).await);
    assert!(wait_for(|| f.dev.control_messages().iter().any(|m| m[0] == 17)).await, "a key frame should be requested");
    // Drain what was queued; after the queued items the stream resumes with configuration and a
    // key frame, never with a frame that depends on dropped ones.
    let mut queued = 0;
    while video.try_recv().is_ok() {
        queued += 1;
    }
    assert!(queued <= 8);
    let mut first_after = None;
    for _ in 0..50 {
        if let VideoItem::Packet(p) = next_item(&mut video).await {
            first_after = Some(p);
            break;
        }
    }
    let p = first_after.unwrap();
    assert!(p.config || p.key_frame, "resumed with {p:?}");
    session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_that_ignores_the_close_is_killed_by_its_id_only() {
    let f = fake_adb(Behavior { stubborn: true, ..Default::default() }).await;
    let a = f.adb.embed().start(EmbedOptions::new(SERIAL)).await.unwrap();
    let b = f.adb.embed().start(EmbedOptions::preview(SERIAL)).await.unwrap();
    a.wait_ready(Duration::from_secs(10)).await.unwrap();
    b.wait_ready(Duration::from_secs(10)).await.unwrap();
    assert_eq!(f.dev.running(), 2);
    let end = a.stop().await;
    assert_eq!(end.reason, EmbedEndReason::StoppedByCaller);
    assert!(f.dev.shell_log.lock().unwrap().iter().any(|c| c.starts_with("pkill -f") && c.contains(&format!("{:08x}", a.scid())[1..])));
    assert!(a.leftovers().await.unwrap().is_clean());
    // The other session's server is untouched and still streaming.
    assert_eq!(f.dev.running(), 1);
    assert_eq!(b.status().phase, EmbedPhase::Ready);
    b.stop().await;
    assert_eq!(f.dev.running(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dropping_the_last_handle_stops_the_session() {
    let f = fake_adb(Behavior::default()).await;
    let session = f.adb.embed().start(EmbedOptions::new(SERIAL)).await.unwrap();
    session.wait_ready(Duration::from_secs(10)).await.unwrap();
    let control = session.control();
    let other = session.clone();
    drop(session);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(other.status().phase, EmbedPhase::Ready, "a clone keeps it alive");
    drop(other);
    assert!(wait_for(|| f.dev.running() == 0).await);
    assert!(wait_for(|| control.text("x").is_err()).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_late_consumer_gets_a_fresh_key_frame() {
    let f = fake_adb(Behavior::default()).await;
    let mut o = EmbedOptions::new(SERIAL);
    o.video_queue = 8;
    let session = f.adb.embed().start(o).await.unwrap();
    session.wait_ready(Duration::from_secs(10)).await.unwrap();
    assert!(wait_for(|| session.stats().dropped_packets > 5).await);
    let (head, config) = session.current_stream_head();
    assert!(matches!(head, Some(VideoItem::Session { .. })));
    assert!(config.is_some_and(|c| c.config));
    let mut video = session.take_video().unwrap();
    assert!(wait_for(|| f.dev.control_messages().iter().any(|m| m[0] == 17)).await);
    // Somewhere after the stale queue, a new head arrives: session, configuration, key frame.
    let mut got_key_after_head = false;
    let mut saw_head = 0;
    for _ in 0..80 {
        match next_item(&mut video).await {
            VideoItem::Session { .. } => saw_head += 1,
            VideoItem::Packet(p) if saw_head >= 2 && p.key_frame => {
                got_key_after_head = true;
                break;
            }
            _ => {}
        }
    }
    assert!(got_key_after_head);
    session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_that_never_connects_times_out_and_is_removed() {
    let f = fake_adb(Behavior { never_connect: true, ..Default::default() }).await;
    let cfg = EmbedConfig { connect_timeout: Duration::from_millis(600), stop_grace: Duration::from_millis(300), ..EmbedConfig::default() };
    let session = Embed::new(f.adb.clone(), cfg).start(EmbedOptions::new(SERIAL)).await.unwrap();
    let end = tokio::time::timeout(Duration::from_secs(10), session.wait()).await.unwrap();
    assert_eq!(end.reason, EmbedEndReason::StartFailed);
    assert!(end.message.contains("did not connect"), "{}", end.message);
    assert!(wait_for(|| f.dev.running() == 0).await, "the server is killed");
    assert!(session.leftovers().await.unwrap().is_clean());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stop_while_starting() {
    let f = fake_adb(Behavior { never_connect: true, ..Default::default() }).await;
    let session = f.adb.embed().start(EmbedOptions::new(SERIAL)).await.unwrap();
    assert!(wait_for(|| f.dev.running() == 1).await);
    let end = session.stop().await;
    assert_eq!(end.reason, EmbedEndReason::StoppedByCaller);
    assert!(wait_for(|| f.dev.running() == 0).await);
    assert!(session.leftovers().await.unwrap().is_clean());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn audio_is_read_when_asked_for() {
    let f = fake_adb(Behavior::default()).await;
    let mut o = EmbedOptions::new(SERIAL);
    o.audio = true;
    let session = f.adb.embed().start(o).await.unwrap();
    let info = session.wait_ready(Duration::from_secs(10)).await.unwrap();
    assert_eq!(info.audio_codec, Some(AudioCodec::Opus));
    assert!(session.take_audio().is_some());
    let cmd = f.dev.shell_log.lock().unwrap().iter().find(|c| c.contains("app_process")).cloned().unwrap();
    assert!(cmd.contains("audio_codec=opus") && !cmd.contains("audio=false"));
    session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_device_whose_screen_goes_off_is_reported_and_frames_mark_it_awake() {
    let f = fake_adb(Behavior::default()).await;
    let session = f.adb.embed().start(EmbedOptions::new(SERIAL)).await.unwrap();
    let mut events = session.subscribe();
    let mut video = session.take_video().unwrap();
    session.wait_ready(Duration::from_secs(10)).await.unwrap();
    next_item(&mut video).await;
    assert_eq!(session.status().device_awake, None, "not asked while frames flow");
    let drain = tokio::spawn(async move { while video.recv().await.is_some() {} });
    f.dev.asleep.store(true, Ordering::SeqCst);
    assert!(wait_for(|| session.status().device_awake == Some(false)).await, "the screen-off state is found within a few seconds");
    let asks = f.dev.shell_log.lock().unwrap().iter().filter(|c| c.starts_with("dumpsys power")).count();
    assert!((1..=3).contains(&asks), "asked {asks} times");
    f.dev.asleep.store(false, Ordering::SeqCst);
    assert!(wait_for(|| session.status().device_awake == Some(true)).await, "frames mark it awake again");
    let mut seen = Vec::new();
    while let Ok(e) = events.try_recv() {
        if let EmbedEvent::DeviceScreen { awake } = e {
            seen.push(awake);
        }
    }
    assert_eq!(seen, vec![false, true]);
    session.stop().await;
    drain.abort();
}
