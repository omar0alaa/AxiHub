//! Storage and screen commands: browsing another device's folders, copying and uploading, and
//! viewing its screen (packets counted, timed, and optionally recorded to an `.h264` file a
//! player or ffmpeg can open). Shares the parser of `phase2`.

use std::{
    io::Write,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use axihub_core::*;

use crate::phase2::{Cmd, device, device_name, wait_online};

fn e(err: CoreError) -> String {
    format!("{err} ({})", serde_json::to_value(&err).ok().and_then(|v| v["kind"].as_str().map(str::to_string)).unwrap_or_default())
}

fn parse_enum<T: serde::de::DeserializeOwned>(what: &str, s: &str) -> Result<T, String> {
    serde_json::from_value(serde_json::Value::String(s.to_string())).map_err(|_| format!("not a {what}: {s}"))
}

/// The screen session this CLI views (one at a time).
static VIEW: Mutex<Option<Arc<Viewer>>> = Mutex::new(None);

/// Counts what arrives; records video packets when asked.
struct Viewer {
    id: Mutex<String>,
    started: Instant,
    first: Mutex<Option<Duration>>,
    frames: AtomicU64,
    keys: AtomicU64,
    bytes: AtomicU64,
    record: Mutex<Option<std::fs::File>>,
}

impl Viewer {
    fn report(&self) -> String {
        let secs = self.started.elapsed().as_secs_f64();
        let (frames, bytes) = (self.frames.load(Ordering::SeqCst), self.bytes.load(Ordering::SeqCst));
        format!(
            "{frames} frames ({} key) in {secs:.1} s: {:.1} fps, {:.0} kbit/s; first frame {:?} after the request",
            self.keys.load(Ordering::SeqCst),
            frames as f64 / secs.max(0.001),
            bytes as f64 * 8.0 / 1000.0 / secs.max(0.001),
            self.first.lock().unwrap()
        )
    }
}

impl ScreenPacketSink for Viewer {
    fn video(&self, _id: String, config: bool, key: bool, _pts: i64, data: Vec<u8>) {
        self.first.lock().unwrap().get_or_insert_with(|| self.started.elapsed());
        if !config {
            self.frames.fetch_add(1, Ordering::SeqCst);
        }
        if key {
            self.keys.fetch_add(1, Ordering::SeqCst);
        }
        self.bytes.fetch_add(data.len() as u64, Ordering::SeqCst);
        if let Some(f) = self.record.lock().unwrap().as_mut() {
            let _ = f.write_all(&data);
        }
    }
    fn audio(&self, _id: String, _pts: i64, data: Vec<u8>) {
        self.bytes.fetch_add(data.len() as u64, Ordering::SeqCst);
    }
    fn ended(&self, id: String) {
        println!(">>> SCREEN {id} ended: {}", self.report());
    }
}

fn current() -> Result<Arc<Viewer>, String> {
    VIEW.lock().unwrap().clone().ok_or_else(|| "no screen session; screen start <device> first".to_string())
}

fn coord(s: &str) -> Result<f32, String> {
    s.parse::<f32>().ok().filter(|v| (0.0..=1.0).contains(v)).ok_or_else(|| format!("{s}: a coordinate is 0 to 1"))
}

/// Runs a `storage` or `screen` command. `None` if the words are not one.
pub async fn execute(hub: &Hub, c: &Cmd, one_shot: bool) -> Option<Result<(), String>> {
    let w: Vec<&str> = c.words.iter().map(String::as_str).collect();
    let target = |t: &str| {
        let t = t.to_string();
        async move {
            let id = device(hub, &t)?;
            wait_online(hub, &id, 10).await;
            Ok::<String, String>(id)
        }
    };
    let r: Result<(), String> = match w.as_slice() {
        // ---- serving ----
        ["storage", "settings"] => {
            println!(">>> {}", serde_json::to_string(&hub.get_storage_settings()).unwrap_or_default());
            Ok(())
        }
        ["storage", "share", "none"] => hub.update_storage_settings(StorageSettingsPatch { shared_folders: Some(vec![]) }).map(|_| println!(">>> sharing nothing")).map_err(e),
        ["storage", "share", dir] => {
            let id = format!("f{}", hub.get_storage_settings().shared_folders.len() + 1);
            let mut list = hub.get_storage_settings().shared_folders;
            list.push(SharedFolder { id, name: c.get("--label").unwrap_or(dir).to_string(), path: dir.to_string(), writable: !c.has("--read-only") });
            hub.update_storage_settings(StorageSettingsPatch { shared_folders: Some(list) }).map(|s| println!(">>> {}", serde_json::to_string(&s).unwrap_or_default())).map_err(e)
        }

        // ---- browsing ----
        ["storage", "roots", t] => match target(t).await {
            Ok(id) => hub.storage_roots(&id).await.map_err(e).map(|roots| {
                for r in roots {
                    println!("    {:<12} {:<24} {:?}{}", r.id, r.name, r.kind, if r.writable { " writable" } else { "" });
                }
            }),
            Err(x) => Err(x),
        },
        ["storage", "ls", t, root, rest @ ..] if rest.len() <= 1 => match target(t).await {
            Ok(id) => {
                let sort = match c.get("--sort").map(|s| parse_enum::<StorageSort>("sort", s)).transpose() {
                    Ok(s) => s.unwrap_or(StorageSort::Name),
                    Err(x) => return Some(Err(x)),
                };
                let limit = c.num::<u32>("--limit").ok().flatten().unwrap_or(0);
                let t0 = Instant::now();
                hub.storage_list(&id, root, rest.first().copied().unwrap_or(""), None, limit, sort, c.has("--desc")).await.map_err(e).map(|l| {
                    println!(">>> {}/{}: {} entr{} in {:?}{}", l.root, l.path, l.entries.len(), if l.entries.len() == 1 { "y" } else { "ies" }, t0.elapsed(), if l.next.is_some() { " (more)" } else { "" });
                    for x in l.entries {
                        println!("    {} {:>12} {:<40}{}", if x.dir { "d" } else { "-" }, x.size, x.path, if x.thumbnail { "  [thumbnail]" } else { "" });
                    }
                })
            }
            Err(x) => Err(x),
        },
        ["storage", "thumb", t, root, path] => match target(t).await {
            Ok(id) => {
                let px = c.num::<u32>("--size").ok().flatten().unwrap_or(256);
                let t0 = Instant::now();
                hub.storage_thumbnail(&id, root, path, px).await.map_err(e).map(|p| println!(">>> {} ({:?})", p.unwrap_or_else(|| "no thumbnail".into()), t0.elapsed()))
            }
            Err(x) => Err(x),
        },
        ["storage", "open", t, root, path] => match target(t).await {
            Ok(id) => hub.storage_open(&id, root, path).await.map_err(e).map(|p| println!(">>> {p}")),
            Err(x) => Err(x),
        },
        ["storage", "fetch", t, root, paths @ ..] if !paths.is_empty() => match target(t).await {
            Ok(id) => {
                let paths: Vec<String> = paths.iter().map(|p| p.to_string()).collect();
                let t0 = Instant::now();
                match hub.storage_fetch(&id, root, &paths, c.get("--to")).await {
                    Ok(tr) => {
                        println!(">>> transfer {} started: {} file(s), {} bytes", tr.id, tr.items.len(), tr.bytes_total);
                        if one_shot || !c.has("--no-wait") {
                            wait_transfer(hub, &tr.id, t0).await
                        } else {
                            Ok(())
                        }
                    }
                    Err(x) => Err(e(x)),
                }
            }
            Err(x) => Err(x),
        },
        ["storage", "put", t, root, dir, files @ ..] if !files.is_empty() => match target(t).await {
            Ok(id) => {
                let files: Vec<String> = files.iter().map(|p| p.to_string()).collect();
                let t0 = Instant::now();
                match hub.send_files_to(&id, &files, root, dir).await {
                    Ok(tr) => wait_transfer(hub, &tr.id, t0).await,
                    Err(x) => Err(e(x)),
                }
            }
            Err(x) => Err(x),
        },

        // ---- the screen ----
        ["screen", "start", t] => match target(t).await {
            Ok(id) => {
                let def = ScreenRequest::default();
                let req = ScreenRequest {
                    max_size: c.num("--size").ok().flatten().unwrap_or(def.max_size),
                    max_fps: c.num("--fps").ok().flatten().unwrap_or(def.max_fps),
                    bitrate: c.num("--bitrate").ok().flatten().unwrap_or(def.bitrate),
                    audio: false,
                    control: true,
                };
                let record = match c.get("--record").map(std::fs::File::create).transpose() {
                    Ok(f) => f,
                    Err(x) => return Some(Err(x.to_string())),
                };
                let v = Arc::new(Viewer {
                    id: Mutex::new(String::new()),
                    started: Instant::now(),
                    first: Mutex::new(None),
                    frames: AtomicU64::new(0),
                    keys: AtomicU64::new(0),
                    bytes: AtomicU64::new(0),
                    record: Mutex::new(record),
                });
                match hub.screen_start(&id, req, v.clone()).await {
                    Ok(s) => {
                        *v.id.lock().unwrap() = s.id.clone();
                        *VIEW.lock().unwrap() = Some(v);
                        println!(">>> screen session {} with {} requested", s.id, device_name(hub, &id));
                        Ok(())
                    }
                    Err(x) => Err(e(x)),
                }
            }
            Err(x) => Err(x),
        },
        ["screen", "stats"] => current().map(|v| println!(">>> {}", v.report())),
        ["screen", "list"] => {
            for s in hub.list_screen_sessions() {
                println!("    {} {:?} {:?} {}x{} rot {} control {:?} with {}", s.id, s.role, s.state, s.width, s.height, s.rotation, s.control, device_name(hub, &s.peer));
            }
            Ok(())
        }
        ["screen", "stop"] => match current() {
            Ok(v) => {
                let id = v.id.lock().unwrap().clone();
                let r = hub.screen_stop(&id).await.map_err(e);
                *VIEW.lock().unwrap() = None;
                r
            }
            Err(x) => Err(x),
        },
        ["screen", "keyframe"] => match current() {
            Ok(v) => {
                let id = v.id.lock().unwrap().clone();
                hub.screen_request_keyframe(&id).await.map_err(e)
            }
            Err(x) => Err(x),
        },
        ["screen", "tap", x, y] => send_input(hub, || {
            let (x, y) = (coord(x)?, coord(y)?);
            Ok(vec![
                ScreenInput::Touch { action: TouchAction::Down, pointer: 0, x, y, t_ms: Some(0) },
                ScreenInput::Touch { action: TouchAction::Up, pointer: 0, x, y, t_ms: Some(80) },
            ])
        })
        .await,
        ["screen", "drag", x1, y1, x2, y2] => send_input(hub, || {
            let (a, b, cx, d) = (coord(x1)?, coord(y1)?, coord(x2)?, coord(y2)?);
            let mut v = vec![ScreenInput::Touch { action: TouchAction::Down, pointer: 0, x: a, y: b, t_ms: Some(0) }];
            for i in 1..=10 {
                let f = i as f32 / 10.0;
                v.push(ScreenInput::Touch { action: TouchAction::Move, pointer: 0, x: a + (cx - a) * f, y: b + (d - b) * f, t_ms: Some(i * 16) });
            }
            v.push(ScreenInput::Touch { action: TouchAction::Up, pointer: 0, x: cx, y: d, t_ms: Some(176) });
            Ok(v)
        })
        .await,
        ["screen", "key", k] => match parse_enum::<ScreenKey>("key", k) {
            Ok(key) => send_input(hub, || Ok(vec![ScreenInput::Key { key }])).await,
            Err(x) => Err(x),
        },
        ["screen", "text", rest @ ..] if !rest.is_empty() => send_input(hub, || Ok(vec![ScreenInput::Text { text: rest.join(" ") }])).await,
        _ => return None,
    };
    Some(r)
}

async fn send_input(hub: &Hub, events: impl FnOnce() -> Result<Vec<ScreenInput>, String>) -> Result<(), String> {
    let v = current()?;
    let events = events()?;
    let id = v.id.lock().unwrap().clone();
    hub.screen_input(&id, events).await.map_err(e)
}

/// Waits for a transfer to finish and reports its throughput.
async fn wait_transfer(hub: &Hub, id: &str, t0: Instant) -> Result<(), String> {
    let mut rx = hub.subscribe();
    loop {
        if let Some(t) = hub.list_transfers().into_iter().find(|t| t.id == id)
            && t.state.is_final()
        {
            let secs = t0.elapsed().as_secs_f64();
            return if t.state == TransferState::Done {
                println!(">>> {} bytes in {secs:.2} s ({:.1} MB/s)", t.bytes_total, t.bytes_total as f64 / secs.max(0.001) / 1e6);
                Ok(())
            } else {
                Err(format!("transfer {:?}: {}", t.state, t.error.unwrap_or_default()))
            };
        }
        let _ = tokio::time::timeout(Duration::from_secs(1), rx.recv()).await;
    }
}

/// Prints storage and screen events. Returns false for other events.
pub fn print_event(hub: &Hub, ev: &HubEvent) -> bool {
    match ev {
        HubEvent::ScreenChanged(s) => println!(
            ">>> SCREEN {} {:?} {:?} with {}: {}x{} rot {} control {:?}{}",
            s.id,
            s.role,
            s.state,
            device_name(hub, &s.peer),
            s.width,
            s.height,
            s.rotation,
            s.control,
            s.error.as_ref().map(|e| format!(" ({e})")).unwrap_or_default()
        ),
        HubEvent::ScreenStartRequested(r) => println!(">>> SCREEN REQUEST {} from {} ({}px, {} fps)", r.session_id, device_name(hub, &r.from), r.request.max_size, r.request.max_fps),
        HubEvent::ScreenStopped(r) => println!(">>> SCREEN STOPPED {}: {}", r.session_id, r.reason),
        _ => return false,
    }
    true
}
