//! `axihub-fake-device`: a fake adb server with one fake Android device whose scrcpy server
//! streams real H.264 from files, for testing embedded sessions end to end (engine, delivery,
//! a real decoder) without a phone. Test helper only (feature `fake-tools`).
//!
//! ```text
//! axihub-fake-device --port 5099 --serial FAKE-0001 --portrait p.h264 [--landscape l.h264] [--fps 30]
//! ```
//!
//! The files are H.264 Annex B elementary streams (for example from ffmpeg's `testsrc2` with
//! `-bf 0 -f h264`). The fake speaks the adb socket protocol on `--port` (`host:version`,
//! `host:transport:`, `sync:`, `shell:`, `reverse:`, `host-serial:...:forward`, `host:list-forward`,
//! `host:kill`) and, when asked to start `com.genymobile.scrcpy.Server`, streams the portrait
//! file in a loop as scrcpy 5.0.1 would (device name, codec id, session header, configuration
//! packet, frames with timestamps). A `RotateDevice` control message switches to the landscape
//! file (new session header, configuration and key frame); `ResetVideo` restarts the current one
//! at its key frame. Every control message is printed to stdout as a line of JSON.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axihub_devicetools::embed::protocol::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot};

struct Clip {
    width: u32,
    height: u32,
    config: Vec<u8>,
    /// (key frame, Annex B data)
    frames: Vec<(bool, Vec<u8>)>,
}

fn split_nals(b: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut i = 0;
    let mut start: Option<usize> = None;
    while i + 2 < b.len() {
        if b[i] == 0 && b[i + 1] == 0 && b[i + 2] == 1 {
            if let Some(s) = start {
                let mut e = i;
                while e > s && b[e - 1] == 0 {
                    e -= 1;
                }
                out.push(&b[s..e]);
            }
            i += 3;
            start = Some(i);
        } else {
            i += 1;
        }
    }
    if let Some(s) = start {
        out.push(&b[s..]);
    }
    out
}

fn load_clip(path: &str, width: u32, height: u32) -> Clip {
    let data = std::fs::read(path).unwrap_or_else(|e| panic!("reading {path}: {e}"));
    let mut config = Vec::new();
    let mut frames: Vec<(bool, Vec<u8>)> = Vec::new();
    let mut pending: Vec<u8> = Vec::new();
    for nal in split_nals(&data) {
        let t = nal[0] & 0x1f;
        let mut with_sc = vec![0, 0, 0, 1];
        with_sc.extend_from_slice(nal);
        match t {
            7 | 8 => {
                if frames.is_empty() {
                    config.extend_from_slice(&with_sc);
                }
            }
            9 => {}
            6 => pending.extend_from_slice(&with_sc),
            1 | 5 => {
                // first_mb_in_slice == 0 (first bit of the slice header is 1) starts a new picture.
                let first_slice = nal.get(1).is_some_and(|b| b & 0x80 != 0);
                if first_slice || frames.is_empty() {
                    pending.extend_from_slice(&with_sc);
                    frames.push((t == 5, std::mem::take(&mut pending)));
                } else if let Some(last) = frames.last_mut() {
                    last.1.extend_from_slice(&with_sc);
                }
            }
            _ => pending.extend_from_slice(&with_sc),
        }
    }
    assert!(!config.is_empty() && !frames.is_empty(), "{path}: no SPS/PPS or no frames");
    assert!(frames[0].0, "{path}: does not start with a key frame");
    Clip { width, height, config, frames }
}

type Servers = Mutex<HashMap<String, (String, Option<oneshot::Sender<()>>)>>;

#[derive(Default)]
struct State {
    fs: Mutex<HashMap<String, Vec<u8>>>,
    reverses: Mutex<Vec<(String, String)>>,
    forwards: Mutex<Vec<(u16, String, tokio::task::JoinHandle<()>)>>,
    sockets: Mutex<HashMap<String, mpsc::UnboundedSender<TcpStream>>>,
    servers: Servers,
}

struct Ctx {
    serial: String,
    clips: Vec<Clip>,
    fps: u32,
    st: State,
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

async fn hexs(s: &mut TcpStream, t: &str) {
    let _ = s.write_all(format!("{:04x}{t}", t.len()).as_bytes()).await;
}

async fn conn(ctx: Arc<Ctx>, mut s: TcpStream) {
    let Some(req) = read_req(&mut s).await else { return };
    if req == "host:version" {
        let _ = s.write_all(b"OKAY00040029").await;
    } else if req == "host:kill" {
        okay(&mut s).await;
        std::process::exit(0);
    } else if let Some(serial) = req.strip_prefix("host:transport:") {
        if serial != ctx.serial {
            return fail(&mut s, &format!("device '{serial}' not found")).await;
        }
        okay(&mut s).await;
        let Some(svc) = read_req(&mut s).await else { return };
        service(ctx, s, svc).await;
    } else if let Some(rest) = req.strip_prefix("host-serial:") {
        let Some((serial, cmd)) = rest.split_once(':') else { return };
        if serial != ctx.serial {
            return fail(&mut s, &format!("device '{serial}' not found")).await;
        }
        if let Some(spec) = cmd.strip_prefix("forward:norebind:") {
            let Some((_, remote)) = spec.split_once(';') else { return };
            let l = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let port = l.local_addr().unwrap().port();
            let c = ctx.clone();
            let name = remote.to_string();
            let task = tokio::spawn(async move {
                while let Ok((cs, _)) = l.accept().await {
                    let t = c.st.sockets.lock().unwrap().get(&name).cloned();
                    if let Some(t) = t {
                        let _ = t.send(cs);
                    }
                }
            });
            ctx.st.forwards.lock().unwrap().push((port, remote.to_string(), task));
            okay(&mut s).await;
            okay(&mut s).await;
            hexs(&mut s, &port.to_string()).await;
        } else if let Some(local) = cmd.strip_prefix("killforward:") {
            let port: u16 = local.trim_start_matches("tcp:").parse().unwrap_or(0);
            let found = {
                let mut f = ctx.st.forwards.lock().unwrap();
                f.iter().position(|x| x.0 == port).map(|i| f.remove(i).2.abort()).is_some()
            };
            if found {
                okay(&mut s).await;
                okay(&mut s).await;
            } else {
                fail(&mut s, "listener not found").await;
            }
        } else {
            fail(&mut s, "unsupported by the fake").await;
        }
    } else if req == "host:list-forward" {
        okay(&mut s).await;
        let l: String = ctx.st.forwards.lock().unwrap().iter().map(|(p, r, _)| format!("{} tcp:{p} {r}\n", ctx.serial)).collect();
        hexs(&mut s, &l).await;
    } else {
        fail(&mut s, "unsupported by the fake").await;
    }
}

async fn service(ctx: Arc<Ctx>, mut s: TcpStream, svc: String) {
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
                b"SEND" | b"DATA" => {
                    let mut b = vec![0u8; len];
                    if s.read_exact(&mut b).await.is_err() {
                        return;
                    }
                    if &h[..4] == b"SEND" {
                        path = String::from_utf8_lossy(&b).rsplit_once(',').map(|x| x.0.to_string()).unwrap_or_default();
                    } else {
                        data.extend(b);
                    }
                }
                b"DONE" => {
                    ctx.st.fs.lock().unwrap().insert(path.clone(), std::mem::take(&mut data));
                    let _ = s.write_all(b"OKAY\0\0\0\0").await;
                }
                _ => return,
            }
        }
    } else if let Some(cmd) = svc.strip_prefix("shell:") {
        okay(&mut s).await;
        shell(ctx, s, cmd.to_string()).await;
    } else if let Some(spec) = svc.strip_prefix("reverse:forward:norebind:") {
        okay(&mut s).await;
        if let Some((r, l)) = spec.split_once(';') {
            ctx.st.reverses.lock().unwrap().push((r.into(), l.into()));
        }
        okay(&mut s).await;
    } else if let Some(r) = svc.strip_prefix("reverse:killforward:") {
        okay(&mut s).await;
        ctx.st.reverses.lock().unwrap().retain(|(x, _)| x != r);
        okay(&mut s).await;
    } else if svc == "reverse:list-forward" {
        okay(&mut s).await;
        let l: String = ctx.st.reverses.lock().unwrap().iter().map(|(r, l)| format!("fake {r} {l}\n")).collect();
        hexs(&mut s, &l).await;
    } else {
        fail(&mut s, "unsupported by the fake").await;
    }
}

async fn shell(ctx: Arc<Ctx>, mut s: TcpStream, cmd: String) {
    let unbracket = |p: &str| p.replace(['[', ']'], "");
    if cmd.contains("com.genymobile.scrcpy.Server") {
        server(ctx, s, cmd).await;
    } else if cmd.starts_with("ps -A") {
        let pat = cmd.split('\'').nth(1).map(unbracket).unwrap_or_default();
        let mut out = String::new();
        for (c, _) in ctx.st.servers.lock().unwrap().values() {
            if c.contains(&pat) {
                out += c;
                out += "\n";
            }
        }
        if let Some(p) = cmd.split("; ls ").nth(1).and_then(|r| r.split_whitespace().next())
            && ctx.st.fs.lock().unwrap().contains_key(p) {
                out += p;
                out += "\n";
            }
        let _ = s.write_all(out.as_bytes()).await;
    } else if let Some(p) = cmd.strip_prefix("rm -f ") {
        ctx.st.fs.lock().unwrap().remove(p.trim());
    } else if let Some(p) = cmd.strip_prefix("pkill -f ") {
        let pat = unbracket(p.trim_matches('\''));
        for (c, k) in ctx.st.servers.lock().unwrap().values_mut() {
            if c.contains(&pat)
                && let Some(k) = k.take() {
                    let _ = k.send(());
                }
        }
    }
}

fn arg<'a>(args: &'a [&'a str], key: &str) -> Option<&'a str> {
    args.iter().find_map(|a| a.strip_prefix(&format!("{key}=")))
}

fn scaled(clip: &Clip, max_size: u32) -> (u32, u32) {
    // The fake cannot rescale video; it reports the clip's real size.
    let _ = max_size;
    (clip.width, clip.height)
}

async fn server(ctx: Arc<Ctx>, mut shell: TcpStream, cmd: String) {
    let words: Vec<&str> = cmd.split_whitespace().collect();
    let jar = words.first().and_then(|w| w.strip_prefix("CLASSPATH=")).unwrap_or("").to_string();
    let Some(at) = words.iter().position(|w| *w == "com.genymobile.scrcpy.Server") else { return };
    let args = &words[at + 2..];
    if !ctx.st.fs.lock().unwrap().contains_key(&jar) {
        let _ = shell.write_all(b"Error: Could not find class com.genymobile.scrcpy.Server\n").await;
        return;
    }
    ctx.st.fs.lock().unwrap().remove(&jar);
    let scid = arg(args, "scid").unwrap_or("0").to_string();
    let forward = arg(args, "tunnel_forward") == Some("true");
    let audio = arg(args, "audio") != Some("false");
    let control = arg(args, "control") != Some("false");
    let max_size: u32 = arg(args, "max_size").and_then(|v| v.parse().ok()).unwrap_or(0);
    let (kill_tx, kill_rx) = oneshot::channel();
    ctx.st.servers.lock().unwrap().insert(scid.clone(), (cmd.clone(), Some(kill_tx)));
    let _ = shell.write_all(b"[server] INFO: Device: [Fake] AxiHub fake device (Android 16)\n").await;
    println!("{{\"event\":\"server_started\",\"scid\":\"{scid}\",\"max_size\":{max_size},\"forward\":{forward}}}");
    let c = ctx.clone();
    let body = async move {
        let name = format!("localabstract:scrcpy_{scid}");
        let count = 1 + audio as usize + control as usize;
        let mut socks = Vec::new();
        if forward {
            let (tx, mut rx) = mpsc::unbounded_channel();
            c.st.sockets.lock().unwrap().insert(name.clone(), tx);
            for i in 0..count {
                let Some(mut s) = rx.recv().await else { return };
                if i == 0 {
                    let _ = s.write_all(&[0]).await;
                }
                socks.push(s);
            }
        } else {
            let local = c.st.reverses.lock().unwrap().iter().find(|(r, _)| *r == name).map(|(_, l)| l.clone());
            let Some(local) = local else { return };
            let port: u16 = local.trim_start_matches("tcp:").parse().unwrap_or(0);
            for _ in 0..count {
                let Ok(s) = TcpStream::connect(("127.0.0.1", port)).await else { return };
                let _ = s.set_nodelay(true);
                socks.push(s);
            }
        }
        let mut video = socks.remove(0);
        let mut _audio = if audio { Some(socks.remove(0)) } else { None };
        let ctl = if control { Some(socks.remove(0)) } else { None };
        let mut meta = [0u8; DEVICE_NAME_FIELD_LENGTH];
        meta[..22].copy_from_slice(b"AxiHub fake device 01\0");
        if video.write_all(&meta).await.is_err() || video.write_all(&VideoCodec::H264.id().to_be_bytes()).await.is_err() {
            return;
        }
        if let Some(a) = _audio.as_mut() {
            // Like a device that cannot capture audio.
            let _ = a.write_all(&0u32.to_be_bytes()).await;
        }
        let rotate = Arc::new(AtomicBool::new(false));
        let reset = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        if let Some(ctl) = ctl {
            let (rot, rst, dn) = (rotate.clone(), reset.clone(), done.clone());
            tokio::spawn(async move {
                let (mut r, mut w) = ctl.into_split();
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    let n = match r.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    buf.extend_from_slice(&chunk[..n]);
                    while let Ok(Some(len)) = control_message_len(&buf) {
                        let m: Vec<u8> = buf.drain(..len).collect();
                        let hex: String = m.iter().map(|b| format!("{b:02x}")).collect();
                        println!("{{\"event\":\"control\",\"type\":{},\"bytes\":\"{hex}\"}}", m[0]);
                        match m[0] {
                            8 => {
                                let _ = w.write_all(&encode_device_message(&DeviceMessage::Clipboard { text: "fake clipboard".into() })).await;
                            }
                            9 => {
                                let seq = u64::from_be_bytes(m[1..9].try_into().unwrap());
                                let _ = w.write_all(&encode_device_message(&DeviceMessage::AckClipboard { sequence: seq })).await;
                            }
                            11 => rot.store(true, Ordering::SeqCst),
                            17 => rst.store(true, Ordering::SeqCst),
                            _ => {}
                        }
                    }
                }
                dn.store(true, Ordering::SeqCst);
            });
        }
        let mut clip_i = 0usize;
        let mut frame_i = 0usize;
        let mut pts: u64 = 0;
        let interval = Duration::from_micros(1_000_000 / c.fps.max(1) as u64);
        let mut tick = tokio::time::interval(interval);
        let mut head = true;
        loop {
            tick.tick().await;
            if rotate.swap(false, Ordering::SeqCst) && c.clips.len() > 1 {
                clip_i = (clip_i + 1) % c.clips.len();
                frame_i = 0;
                head = true;
            }
            if reset.swap(false, Ordering::SeqCst) {
                frame_i = 0;
                head = true;
            }
            let clip = &c.clips[clip_i];
            let mut out = Vec::new();
            if head {
                let (w, h) = scaled(clip, max_size);
                out.extend_from_slice(&encode_session_header(w, h, false));
                out.extend_from_slice(&encode_media_header(true, false, 0, clip.config.len() as u32));
                out.extend_from_slice(&clip.config);
                head = false;
            }
            if frame_i >= clip.frames.len() {
                // Loop at the key frame (the clips have a single GOP).
                frame_i = 0;
            }
            let (key, data) = &clip.frames[frame_i];
            out.extend_from_slice(&encode_media_header(false, *key, pts, data.len() as u32));
            out.extend_from_slice(data);
            if video.write_all(&out).await.is_err() {
                return;
            }
            frame_i += 1;
            pts += interval.as_micros() as u64;
            if done.load(Ordering::SeqCst) {
                return;
            }
        }
    };
    tokio::select! {
        _ = body => {}
        _ = kill_rx => {}
    }
    ctx.st.servers.lock().unwrap().remove(&arg(args, "scid").unwrap_or("0").to_string());
    println!("{{\"event\":\"server_stopped\"}}");
}

#[tokio::main]
async fn main() {
    let a: Vec<String> = std::env::args().collect();
    let get = |k: &str| a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned();
    let port: u16 = get("--port").and_then(|p| p.parse().ok()).unwrap_or(5099);
    let serial = get("--serial").unwrap_or_else(|| "FAKE-0001".into());
    let fps: u32 = get("--fps").and_then(|p| p.parse().ok()).unwrap_or(30);
    let size = |k: &str, d: (u32, u32)| {
        get(k).and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))).unwrap_or(d)
    };
    let mut clips = Vec::new();
    let (pw, ph) = size("--portrait-size", (1080, 2400));
    clips.push(load_clip(&get("--portrait").expect("--portrait FILE is required"), pw, ph));
    if let Some(l) = get("--landscape") {
        let (lw, lh) = size("--landscape-size", (ph, pw));
        clips.push(load_clip(&l, lw, lh));
    }
    let l = TcpListener::bind(("127.0.0.1", port)).await.expect("port in use");
    println!("{{\"event\":\"listening\",\"port\":{port},\"clips\":{}}}", clips.len());
    let ctx = Arc::new(Ctx { serial, clips, fps, st: State::default() });
    loop {
        let Ok((s, _)) = l.accept().await else { break };
        let _ = s.set_nodelay(true);
        tokio::spawn(conn(ctx.clone(), s));
    }
}
