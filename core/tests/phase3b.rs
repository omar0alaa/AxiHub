//! Phase 3 part B between real hubs in one process, local-network-only, on this machine: storage
//! (browse, thumbnails, quick look, fetch with progress, upload, refusals, the capability coming
//! and going), the screen without debugging (decline, no answer, busy, a synthetic stream, input
//! in order, source changes, key-frame requests, a slow viewer and the bitrate, a lost connection
//! that comes back and one that does not, stopping from either side), and the remaining checks
//! of part A (`disconnected` with its grace, SMS `keep_days`, the matching message of a search),
//! and a phone's messaging and dialler apps (`get_phone_apps`, `phone_apps_changed`).
//!
//! Set `AXIHUB_TEST_LOG=1` and add `-- --nocapture` to print the hubs' logs.

mod common;

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use axihub_core::*;
use common::*;

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64
}

fn transfer(e: &HubEvent) -> Option<Transfer> {
    match e {
        HubEvent::TransferChanged(t) => Some(t.clone()),
        _ => None,
    }
}

/// A folder tree like a phone's: pictures, documents, a deep folder, a larger file.
fn make_tree(root: &Path) {
    std::fs::create_dir_all(root.join("Camera")).unwrap();
    for i in 0..12u32 {
        let img = image::RgbImage::from_fn(320, 240, |x, y| image::Rgb([(x + i * 20) as u8, (y * 2) as u8, (i * 19) as u8]));
        img.save(root.join(format!("Camera/IMG_{i:04}.png"))).unwrap();
    }
    std::fs::create_dir_all(root.join("Docs/Work/2026/Q4")).unwrap();
    std::fs::write(root.join("Docs/notes.txt"), b"synthetic notes").unwrap();
    std::fs::write(root.join("Docs/Work/2026/Q4/plan.txt"), b"a deep file").unwrap();
    let big: Vec<u8> = (0..6 * 1024 * 1024u32).map(|i| (i % 251) as u8).collect();
    std::fs::write(root.join("big.bin"), big).unwrap();
}

fn same_tree(a: &Path, b: &Path) {
    for e in std::fs::read_dir(a).unwrap().flatten() {
        let (pa, pb) = (e.path(), b.join(e.file_name()));
        if pa.is_dir() {
            same_tree(&pa, &pb);
        } else {
            assert_eq!(std::fs::read(&pa).unwrap(), std::fs::read(&pb).unwrap_or_default(), "{}", pb.display());
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn storage_browse_fetch_upload_and_refusals() {
    let svc = service("stor");
    let a = TestHub::start_with(&temp_dir("stor-a"), "Phone A", &svc, phone_roles).await;
    let b = TestHub::start_with(&temp_dir("stor-b"), "PC B", &svc, desktop_roles).await;
    let shared = PathBuf::from(&a.dir).join("shared");
    let ro = PathBuf::from(&a.dir).join("readonly");
    make_tree(&shared);
    std::fs::create_dir_all(&ro).unwrap();
    std::fs::write(ro.join("keep.txt"), b"read only").unwrap();
    let folders = vec![
        SharedFolder { id: "phone".into(), name: "Phone".into(), path: shared.display().to_string(), writable: true },
        SharedFolder { id: "ro".into(), name: "Read only".into(), path: ro.display().to_string(), writable: false },
    ];
    a.hub.update_storage_settings(StorageSettingsPatch { shared_folders: Some(folders.clone()) }).unwrap();
    pair(&a, &b).await;
    let (ida, idb) = (a.id(), b.id());
    let serves = |h: &TestHub, id: &str| h.device(id).is_some_and(|d| d.capabilities.iter().any(|c| c.id == "storage" && c.has_role(CapabilityRole::Source)));
    wait_for("A offers storage", T, || serves(&b, &ida)).await;

    // ---- Roots and listing ----
    let roots = b.hub.storage_roots(&ida).await.unwrap();
    assert_eq!(roots.iter().map(|r| (r.id.as_str(), r.writable)).collect::<Vec<_>>(), vec![("phone", true), ("ro", false)]);
    let top = b.hub.storage_list(&ida, "phone", "", None, 0, StorageSort::Name, false).await.unwrap();
    assert_eq!(top.entries.iter().map(|e| (e.name.as_str(), e.dir)).collect::<Vec<_>>(), vec![("Camera", true), ("Docs", true), ("big.bin", false)]);
    let p1 = b.hub.storage_list(&ida, "phone", "Camera", None, 5, StorageSort::Name, false).await.unwrap();
    let p2 = b.hub.storage_list(&ida, "phone", "Camera", p1.next.as_deref(), 500, StorageSort::Name, false).await.unwrap();
    assert_eq!((p1.entries.len(), p2.entries.len(), p2.next.clone()), (5, 7, None));
    assert_eq!(p1.entries[0].path, "Camera/IMG_0000.png");
    assert!(p1.entries[0].thumbnail && p1.entries[0].mime.as_deref() == Some("image/png"));
    let by_size = b.hub.storage_list(&ida, "phone", "", None, 0, StorageSort::Size, true).await.unwrap();
    assert_eq!(by_size.entries.last().unwrap().name, "big.bin", "folders first, then by size");

    // ---- Thumbnails: made on A, cached on B ----
    let t0 = Instant::now();
    let thumb = b.hub.storage_thumbnail(&ida, "phone", "Camera/IMG_0003.png", 96).await.unwrap().expect("a thumbnail");
    let first = t0.elapsed();
    let img = image::open(&thumb).unwrap();
    assert!(img.width() <= 96 && img.height() <= 96);
    let t1 = Instant::now();
    assert_eq!(b.hub.storage_thumbnail(&ida, "phone", "Camera/IMG_0003.png", 96).await.unwrap().as_deref(), Some(thumb.as_str()), "from the cache");
    println!("thumbnail: {first:?} first, {:?} from the cache", t1.elapsed());
    assert_eq!(b.hub.storage_thumbnail(&ida, "phone", "Docs/notes.txt", 96).await.unwrap(), None, "not a picture");
    assert!(b.hub.storage_thumbnail_bytes(&ida, "phone", "Camera/IMG_0004.png", 64).await.unwrap().is_some());

    // ---- Quick look ----
    let opened = b.hub.storage_open(&ida, "phone", "Docs/notes.txt").await.unwrap();
    assert_eq!(std::fs::read(&opened).unwrap(), b"synthetic notes");
    assert!(Path::new(&opened).starts_with(Path::new(&b.dir).join("open")));

    // ---- Fetching a folder and a large file: an incoming transfer with progress ----
    let dest = PathBuf::from(&b.dir).join("fetched");
    let t0 = Instant::now();
    let tr = b.hub.storage_fetch(&ida, "phone", &["Camera".into(), "Docs".into(), "big.bin".into()], Some(&dest.display().to_string())).await.unwrap();
    assert_eq!((tr.direction, tr.origin, tr.items.len()), (TransferDirection::Incoming, TransferOrigin::Storage, 15));
    let done = b.wait_event("the copy", Duration::from_secs(60), |e| transfer(e).filter(|t| t.id == tr.id && t.state.is_final())).await;
    let secs = t0.elapsed().as_secs_f64();
    assert_eq!(done.state, TransferState::Done, "{:?}", done.error);
    let progress = b.matching(|e| transfer(e).filter(|t| t.id == tr.id && t.state == TransferState::Transferring)).len();
    println!("fetched {} bytes in {secs:.2} s ({:.1} MB/s), {progress} progress events", done.bytes_total, done.bytes_total as f64 / secs / 1e6);
    same_tree(&shared.join("Camera"), &dest.join("Camera"));
    same_tree(&shared.join("Docs"), &dest.join("Docs"));
    assert_eq!(std::fs::read(dest.join("big.bin")).unwrap(), std::fs::read(shared.join("big.bin")).unwrap());
    assert!(b.hub.list_activity(Some(&ida), None, 0).unwrap().iter().any(|e| e.kind == "files_received"));

    // ---- Uploading into A's folder: never overwrites ----
    let local = PathBuf::from(&b.dir).join("notes.txt");
    std::fs::write(&local, b"from the PC").unwrap();
    let up = b.hub.send_files_to(&ida, &[local.display().to_string()], "phone", "Docs").await.unwrap();
    let up = b.wait_event("the upload", T, |e| transfer(e).filter(|t| t.id == up.id && t.state.is_final())).await;
    assert_eq!(up.state, TransferState::Done, "{:?}", up.error);
    assert_eq!(std::fs::read(shared.join("Docs/notes.txt")).unwrap(), b"synthetic notes", "the existing file is untouched");
    assert_eq!(std::fs::read(shared.join("Docs/notes (1).txt")).unwrap(), b"from the PC");
    // Into a read-only folder, or a folder that is not there: declined.
    let r = b.hub.send_files_to(&ida, &[local.display().to_string()], "ro", "").await.unwrap();
    let r = b.wait_event("refused upload", T, |e| transfer(e).filter(|t| t.id == r.id && t.state.is_final())).await;
    assert_eq!(r.state, TransferState::Declined);
    assert!(r.error.as_deref().unwrap_or_default().contains("read-only"), "{:?}", r.error);
    let r = b.hub.send_files_to(&ida, &[local.display().to_string()], "phone", "Nowhere").await.unwrap();
    let r = b.wait_event("refused upload 2", T, |e| transfer(e).filter(|t| t.id == r.id && t.state.is_final())).await;
    assert_eq!(r.state, TransferState::Declined);
    assert!(!ro.join("notes.txt").exists());

    // ---- Paths that leave the folder never get out ----
    for bad in ["..", "../readonly/keep.txt", "Docs/../../readonly", "C:/Windows", "Docs\\notes.txt", "Docs/notes.txt:ads", "CON"] {
        assert!(matches!(b.hub.storage_list(&ida, "phone", bad, None, 0, StorageSort::Name, false).await, Err(CoreError::InvalidArgument(_))), "{bad}");
        assert!(b.hub.storage_open(&ida, "phone", bad).await.is_err(), "{bad}");
    }
    assert!(b.hub.storage_list(&ida, "nope", "", None, 0, StorageSort::Name, false).await.is_err(), "unknown root");

    // ---- Switched off for B by A: nothing ----
    a.hub.set_capability_enabled(&idb, "storage", false).unwrap();
    match b.hub.storage_roots(&ida).await {
        Err(CoreError::Failed(why)) => assert!(why.contains("not shared"), "{why}"),
        other => panic!("{other:?}"),
    }
    a.hub.set_capability_enabled(&idb, "storage", true).unwrap();
    // Switched off on B for A: refused before asking.
    b.hub.set_capability_enabled(&ida, "storage", false).unwrap();
    assert!(matches!(b.hub.storage_roots(&ida).await, Err(CoreError::Failed(_))));
    b.hub.set_capability_enabled(&ida, "storage", true).unwrap();

    // ---- A shares nothing: the capability goes (a new hello), and comes back ----
    a.hub.update_storage_settings(StorageSettingsPatch { shared_folders: Some(vec![]) }).unwrap();
    wait_for("A no longer offers storage", T, || !serves(&b, &ida)).await;
    match b.hub.storage_roots(&ida).await {
        Err(CoreError::Failed(why)) => assert!(why.contains("does not support"), "{why}"),
        other => panic!("{other:?}"),
    }
    a.hub.update_storage_settings(StorageSettingsPatch { shared_folders: Some(folders) }).unwrap();
    wait_for("A offers storage again", T, || serves(&b, &ida)).await;
    assert_eq!(b.hub.storage_roots(&ida).await.unwrap().len(), 2);

    // ---- An unpaired device gets nothing ----
    b.hub.unpair(&ida).await.unwrap();
    assert!(matches!(b.hub.storage_roots(&ida).await, Err(CoreError::NotFound(_))));
    a.print_log();
    b.print_log();
    a.hub.shutdown().await;
    b.hub.shutdown().await;
}

// ---------------------------------------------------------------- screen

/// A video packet as the sink got it: config, key, pts, data.
type Received = (bool, bool, i64, Vec<u8>);

#[derive(Default)]
struct Sink {
    packets: Mutex<Vec<Received>>,
    ended: AtomicBool,
    /// Milliseconds each video packet takes (a slow viewer).
    delay_ms: AtomicU64,
}

impl ScreenPacketSink for Sink {
    fn video(&self, _id: String, config: bool, key: bool, pts_us: i64, data: Vec<u8>) {
        let d = self.delay_ms.load(Ordering::SeqCst);
        if d > 0 {
            std::thread::sleep(Duration::from_millis(d));
        }
        self.packets.lock().unwrap().push((config, key, pts_us, data));
    }
    fn audio(&self, _id: String, _pts: i64, _data: Vec<u8>) {}
    fn ended(&self, _id: String) {
        self.ended.store(true, Ordering::SeqCst);
    }
}

impl Sink {
    fn count(&self) -> usize {
        self.packets.lock().unwrap().len()
    }
}

#[derive(Default)]
struct Handler {
    inputs: Mutex<Vec<ScreenInput>>,
    keyframes: AtomicU64,
    bitrates: Mutex<Vec<i32>>,
}

impl ScreenSourceHandler for Handler {
    fn input(&self, _id: String, events: Vec<ScreenInput>) {
        self.inputs.lock().unwrap().extend(events);
    }
    fn keyframe_requested(&self, _id: String) {
        self.keyframes.fetch_add(1, Ordering::SeqCst);
    }
    fn set_bitrate(&self, _id: String, bitrate: i32) {
        self.bitrates.lock().unwrap().push(bitrate);
    }
}

/// Pushes a synthetic stream: a config and a key frame every second, delta frames between, each
/// carrying its number. Stops when `stop` is set.
fn push_stream(hub: Hub, id: String, frame_bytes: usize, key_pending: Arc<AtomicBool>, stop: Arc<AtomicBool>) -> tokio::task::JoinHandle<u32> {
    tokio::spawn(async move {
        let mut n = 0u32;
        let t0 = Instant::now();
        while !stop.load(Ordering::SeqCst) {
            let key = n.is_multiple_of(30) || key_pending.swap(false, Ordering::SeqCst);
            let pts = t0.elapsed().as_micros() as i64;
            if key {
                let _ = hub.screen_push_video(&id, true, false, pts, vec![0, 0, 0, 1, 0x67, 1, 2, 3]);
            }
            let mut data = n.to_be_bytes().to_vec();
            data.resize(frame_bytes, (n % 256) as u8);
            let _ = hub.screen_push_video(&id, false, key, pts, data);
            n += 1;
            tokio::time::sleep(Duration::from_millis(33)).await;
        }
        n
    })
}

fn screen_changed(id: &str) -> impl Fn(&HubEvent) -> Option<ScreenSession> + '_ {
    move |e| match e {
        HubEvent::ScreenChanged(s) if s.id == id => Some(s.clone()),
        _ => None,
    }
}

fn start_requested(e: &HubEvent) -> Option<ScreenStartRequest> {
    match e {
        HubEvent::ScreenStartRequested(r) => Some(r.clone()),
        _ => None,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
async fn screen_sessions_end_to_end() {
    let svc = service("scr");
    let mut a = TestHub::start_with(&temp_dir("scr-a"), "Phone A", &svc, screen_phone_roles).await;
    let b = TestHub::start_with(&temp_dir("scr-b"), "PC B", &svc, screen_desktop_roles).await;
    let c = TestHub::start_with(&temp_dir("scr-c"), "Tablet C", &svc, screen_desktop_roles).await;
    pair(&a, &b).await;
    pair(&a, &c).await;
    let (ida, idb) = (a.id(), b.id());
    let req = ScreenRequest { max_size: 1280, max_fps: 30, bitrate: 6_000_000, audio: false, control: true };

    // ---- Declined ----
    let sink = Arc::new(Sink::default());
    let s = b.hub.screen_start(&ida, req.clone(), sink.clone()).await.unwrap();
    assert_eq!(s.state, ScreenState::Requesting);
    let r = a.wait_event("the request", T, start_requested).await;
    assert_eq!((r.session_id.as_str(), r.from.as_str(), r.request.max_size), (s.id.as_str(), idb.as_str(), 1280));
    b.wait_event("awaiting consent", T, |e| screen_changed(&s.id)(e).filter(|x| x.state == ScreenState::AwaitingConsent)).await;
    a.hub.screen_decline(&r.session_id, "not now").await.unwrap();
    let end = b.wait_event("declined", T, |e| screen_changed(&s.id)(e).filter(|x| x.state == ScreenState::Ended)).await;
    assert_eq!(end.error.as_deref(), Some("not now"));
    wait_for("the sink ended", T, || sink.ended.load(Ordering::SeqCst)).await;

    // ---- Nobody answers (the consent timeout is 3 s in tests) ----
    a.clear_events();
    let s = b.hub.screen_start(&ida, req.clone(), Arc::new(Sink::default())).await.unwrap();
    let stopped = a
        .wait_event("no answer on A", Duration::from_secs(10), |e| match e {
            HubEvent::ScreenStopped(x) if x.session_id == s.id => Some(x.reason.clone()),
            _ => None,
        })
        .await;
    assert_eq!(stopped, "no answer");
    let end = b.wait_event("no answer on B", T, |e| screen_changed(&s.id)(e).filter(|x| x.state == ScreenState::Ended)).await;
    assert_eq!(end.error.as_deref(), Some("no answer"));
    assert!(a.hub.screen_accept(&s.id, 360, 640, 0, false, ScreenControl::Touch, Arc::new(Handler::default())).await.is_err(), "too late");

    // ---- Accepted: a synthetic stream ----
    a.clear_events();
    let sink = Arc::new(Sink::default());
    let s = b.hub.screen_start(&ida, req.clone(), sink.clone()).await.unwrap();
    assert!(b.hub.screen_start(&ida, req.clone(), Arc::new(Sink::default())).await.is_err(), "one session per device on the viewer");
    let r = a.wait_event("the request", T, start_requested).await;
    let handler = Arc::new(Handler::default());
    let t0 = Instant::now();
    a.hub.screen_accept(&r.session_id, 360, 640, 0, false, ScreenControl::Touch, handler.clone()).await.unwrap();
    let key = Arc::new(AtomicBool::new(false));
    let stop = Arc::new(AtomicBool::new(false));
    let pusher = push_stream(a.hub.clone(), r.session_id.clone(), 20_000, key.clone(), stop.clone());
    let live = b.wait_event("live", T, |e| screen_changed(&s.id)(e).filter(|x| x.state == ScreenState::Live)).await;
    println!("first frame after accept: {:?}", t0.elapsed());
    assert_eq!((live.width, live.height, live.rotation, live.control), (360, 640, 0, ScreenControl::Touch));
    wait_for("packets arrive", T, || sink.count() >= 30).await;
    {
        let p = sink.packets.lock().unwrap();
        assert!(p[0].0, "a config packet first");
        assert!(p[1].1, "then a key frame");
        // In order, nothing lost while the viewer keeps up.
        let nums: Vec<u32> = p.iter().filter(|x| !x.0).map(|x| u32::from_be_bytes(x.3[..4].try_into().unwrap())).collect();
        assert!(nums.windows(2).all(|w| w[1] == w[0] + 1), "{:?}", &nums[..nums.len().min(40)]);
    }
    assert_eq!(a.hub.list_screen_sessions().len(), 1);
    assert_eq!(b.hub.list_screen_sessions()[0].role, ScreenRole::Viewer);

    // ---- A second viewer: busy ----
    let s3 = c.hub.screen_start(&ida, req.clone(), Arc::new(Sink::default())).await.unwrap();
    let end = c.wait_event("busy", T, |e| screen_changed(&s3.id)(e).filter(|x| x.state == ScreenState::Ended)).await;
    assert!(end.error.as_deref().unwrap_or_default().contains("busy"), "{:?}", end.error);

    // ---- Input reaches the handler in order ----
    let mut events = vec![ScreenInput::Touch { action: TouchAction::Down, pointer: 0, x: 0.1, y: 0.1, t_ms: Some(1000) }];
    for i in 1..=20 {
        events.push(ScreenInput::Touch { action: TouchAction::Move, pointer: 0, x: 0.1 + i as f32 * 0.01, y: 0.1, t_ms: Some(1000 + i * 16) });
    }
    events.push(ScreenInput::Touch { action: TouchAction::Up, pointer: 0, x: 0.3, y: 0.1, t_ms: Some(1400) });
    b.hub.screen_input(&s.id, events[..10].to_vec()).await.unwrap();
    b.hub.screen_input(&s.id, events[10..].to_vec()).await.unwrap();
    b.hub.screen_input(&s.id, vec![ScreenInput::Key { key: ScreenKey::Back }, ScreenInput::Text { text: "hi\n".into() }]).await.unwrap();
    wait_for("input arrives", T, || handler.inputs.lock().unwrap().len() == events.len() + 2).await;
    assert_eq!(handler.inputs.lock().unwrap()[..events.len()], events[..], "in order, with t_ms");

    // ---- The source turns, and turns control off and on ----
    a.hub.screen_source_changed(&r.session_id, 640, 360, 90, ScreenControl::None).await.unwrap();
    let ch = b.wait_event("turned", T, |e| screen_changed(&s.id)(e).filter(|x| x.width == 640)).await;
    assert_eq!((ch.height, ch.rotation, ch.control, ch.state), (360, 90, ScreenControl::None, ScreenState::Live));
    let before = handler.inputs.lock().unwrap().len();
    b.hub.screen_input(&s.id, vec![ScreenInput::Key { key: ScreenKey::Home }]).await.unwrap();
    a.hub.screen_source_changed(&r.session_id, 640, 360, 90, ScreenControl::Touch).await.unwrap();
    b.wait_event("control back", T, |e| screen_changed(&s.id)(e).filter(|x| x.width == 640 && x.control == ScreenControl::Touch)).await;
    assert_eq!(handler.inputs.lock().unwrap().len(), before, "input without control is dropped");

    // ---- A key-frame request ----
    let k0 = handler.keyframes.load(Ordering::SeqCst);
    b.hub.screen_request_keyframe(&s.id).await.unwrap();
    wait_for("key frame asked", T, || handler.keyframes.load(Ordering::SeqCst) > k0).await;

    // ---- A slow viewer: frames dropped to a key frame, bitrate down, then up again ----
    stop.store(true, Ordering::SeqCst);
    pusher.await.unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let k0 = handler.keyframes.load(Ordering::SeqCst);
    sink.delay_ms.store(150, Ordering::SeqCst);
    let pusher = push_stream(a.hub.clone(), r.session_id.clone(), 200_000, key.clone(), stop.clone());
    wait_for("the source drops and asks for a key frame", Duration::from_secs(30), || handler.keyframes.load(Ordering::SeqCst) > k0).await;
    wait_for("the bitrate goes down", T, || handler.bitrates.lock().unwrap().iter().any(|b| *b < 6_000_000)).await;
    let low = *handler.bitrates.lock().unwrap().iter().min().unwrap();
    sink.delay_ms.store(0, Ordering::SeqCst);
    wait_for("the bitrate recovers", Duration::from_secs(40), || {
        let b = handler.bitrates.lock().unwrap();
        b.last().is_some_and(|last| *last > low)
    })
    .await;
    println!("bitrates asked of the source: {:?}", handler.bitrates.lock().unwrap());
    // Despite the drops the viewer still gets a decodable start: every key frame follows a config.
    {
        let p = sink.packets.lock().unwrap();
        for w in p.windows(2) {
            if w[1].1 {
                assert!(w[0].0, "a key frame directly after a config packet");
            }
        }
    }

    // ---- A dropped connection that comes back: the session goes on ----
    let n0 = sink.count();
    b.hub.drop_connections_for_test();
    wait_for("packets again after the reconnect", Duration::from_secs(20), || sink.count() > n0 + 20).await;
    assert_eq!(b.hub.list_screen_sessions().len(), 1, "still the same session");

    // ---- The viewer stops ----
    a.clear_events();
    b.hub.screen_stop(&s.id).await.unwrap();
    wait_for("the sink ended", T, || sink.ended.load(Ordering::SeqCst)).await;
    let why = a
        .wait_event("stopped on A", T, |e| match e {
            HubEvent::ScreenStopped(x) => Some(x.reason.clone()),
            _ => None,
        })
        .await;
    assert_eq!(why, "the viewer stopped");
    stop.store(true, Ordering::SeqCst);
    pusher.await.unwrap();
    assert!(a.hub.list_screen_sessions().is_empty() && b.hub.list_screen_sessions().is_empty());
    let viewed = b.hub.list_activity(Some(&ida), None, 0).unwrap().into_iter().find(|e| e.kind == "screen_viewed").expect("screen_viewed");
    assert!(viewed.detail.contains_key("seconds"));
    assert!(a.hub.list_activity(Some(&idb), None, 0).unwrap().iter().any(|e| e.kind == "screen_shared"));

    // ---- The source ends it ----
    let sink = Arc::new(Sink::default());
    let s = b.hub.screen_start(&ida, req.clone(), sink.clone()).await.unwrap();
    let r = a.wait_event("request 4", T, |e| start_requested(e).filter(|x| x.session_id == s.id)).await;
    a.hub.screen_accept(&r.session_id, 360, 640, 0, false, ScreenControl::Touch, Arc::new(Handler::default())).await.unwrap();
    a.hub.screen_end(&r.session_id, "sharing stopped on the phone").await.unwrap();
    let end = b.wait_event("ended by the source", T, |e| screen_changed(&s.id)(e).filter(|x| x.state == ScreenState::Ended)).await;
    assert_eq!(end.error.as_deref(), Some("sharing stopped on the phone"));
    wait_for("the sink ended", T, || sink.ended.load(Ordering::SeqCst)).await;

    // ---- The source goes away for good: the viewer ends after the grace (3 s in tests) ----
    let sink = Arc::new(Sink::default());
    let s = b.hub.screen_start(&ida, req.clone(), sink.clone()).await.unwrap();
    let r = a.wait_event("request 5", T, |e| start_requested(e).filter(|x| x.session_id == s.id)).await;
    a.hub.screen_accept(&r.session_id, 360, 640, 0, false, ScreenControl::Touch, Arc::new(Handler::default())).await.unwrap();
    let _ = a.hub.screen_push_video(&r.session_id, true, false, 0, vec![1, 2, 3]);
    let _ = a.hub.screen_push_video(&r.session_id, false, true, 1, vec![4; 100]);
    b.wait_event("live 5", T, |e| screen_changed(&s.id)(e).filter(|x| x.state == ScreenState::Live)).await;
    let t0 = Instant::now();
    a.hub.shutdown().await;
    let end = b.wait_event("lost", Duration::from_secs(30), |e| screen_changed(&s.id)(e).filter(|x| x.state == ScreenState::Ended)).await;
    assert_eq!(end.error.as_deref(), Some("the connection was lost"));
    println!("ended {:?} after the source went away", t0.elapsed());
    a.restart().await;
    for h in [&a, &b, &c] {
        h.print_log();
    }
    for h in [&a, &b, &c] {
        h.hub.shutdown().await;
    }
}

// ---------------------------------------------------------------- part A leftovers

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn disconnected_activity_waits_for_its_grace() {
    let svc = service("disc");
    let a = TestHub::start_with(&temp_dir("disc-a"), "Hub A", &svc, desktop_roles).await;
    let mut b = TestHub::start_with(&temp_dir("disc-b"), "Hub B", &svc, desktop_roles).await;
    pair(&a, &b).await;
    let idb = b.id();
    let kinds = |h: &TestHub, id: &str| h.hub.list_activity(Some(id), None, 0).unwrap().into_iter().map(|e| e.kind).collect::<Vec<_>>();
    // A dropped connection that comes back within the grace (2 s in tests) leaves no trace.
    b.hub.drop_connections_for_test();
    wait_for("back online", T, || a.online(&idb)).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(!kinds(&a, &idb).contains(&"disconnected".to_string()), "{:?}", kinds(&a, &idb));
    assert_eq!(kinds(&a, &idb).iter().filter(|k| *k == "connected").count(), 1, "still the first connection");
    // Gone for longer than the grace: recorded, at the time it went, with how long it was connected.
    let went = now_ms();
    b.hub.shutdown().await;
    wait_for("A records disconnected", Duration::from_secs(20), || kinds(&a, &idb).contains(&"disconnected".to_string())).await;
    let e = a.hub.list_activity(Some(&idb), None, 0).unwrap().into_iter().find(|e| e.kind == "disconnected").unwrap();
    assert!(e.time >= went.saturating_sub(1000) && e.time <= went + 12_000, "{} vs {went}", e.time);
    assert!(e.detail.get("seconds").is_some_and(|s| s.parse::<u64>().is_ok()));
    // And connected again when it is back.
    b.restart().await;
    hint(&b.hub, &a.hub);
    hint(&a.hub, &b.hub);
    wait_for("connected again", T, || kinds(&a, &idb).iter().filter(|k| *k == "connected").count() == 2).await;
    a.hub.shutdown().await;
    b.hub.shutdown().await;
}

fn sms(id: &str, thread: &str, time: u64, body: &str) -> PostedSms {
    PostedSms {
        id: id.into(),
        thread: thread.into(),
        address: "+15550142".into(),
        contact_name: Some("Robin".into()),
        direction: SmsDirection::Incoming,
        body: body.into(),
        attachments: 0,
        kind: SmsKind::Sms,
        time,
        read: true,
        status: SmsStatus::Received,
        sim: None,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sms_keep_days_prunes_and_search_shows_the_matching_message() {
    let svc = service("keep");
    let a = TestHub::start_with(&temp_dir("keep-a"), "Phone A", &svc, phone_roles).await;
    let mut b = TestHub::start_with(&temp_dir("keep-b"), "PC B", &svc, desktop_roles).await;
    pair(&a, &b).await;
    let ida = a.id();
    b.hub.update_sms_settings(SmsSettingsPatch { keep_days: Some(5), ..Default::default() }).unwrap();
    b.hub.shutdown().await;
    let day = 86_400_000u64;
    let now = now_ms();
    let mut msgs = vec![];
    for i in 0..10u64 {
        msgs.push(sms(&format!("old{i}"), "t1", now - 10 * day - i * 1000, &format!("old message {i}")));
        msgs.push(sms(&format!("new{i}"), "t1", now - day - i * 1000, &format!("new message {i}")));
    }
    msgs.push(sms("lunch", "t2", now - 2 * day, "lunch tomorrow?"));
    msgs.push(sms("late", "t2", now - 3_600_000, "see you"));
    a.hub.sms_upsert(msgs).unwrap();
    b.restart().await;
    hint(&b.hub, &a.hub);
    hint(&a.hub, &b.hub);
    let count = |h: &TestHub| h.hub.list_sms_threads(&ida, None, None, 0, None).unwrap().iter().map(|t| t.count).sum::<u32>();
    wait_for("B backfilled", T, || count(&b) == 12).await;
    assert!(b.hub.list_sms(&ida, "t1", None, None, 0).unwrap().iter().all(|m| m.id.starts_with("new")), "nothing older than 5 days is stored");
    // A shorter keep_days prunes at once; the phone keeps everything.
    b.hub.update_sms_settings(SmsSettingsPatch { keep_days: Some(2), ..Default::default() }).unwrap();
    b.wait_event("history changed", T, |e| matches!(e, HubEvent::SmsHistoryChanged(s) if s.source == ida).then_some(())).await;
    assert_eq!(count(&b), 11, "the message 2 days old went, the newest stay");
    assert_eq!(count(&a), 22);
    // A search shows the matching message, not the newest.
    let hit = b.hub.list_sms_threads(&ida, None, None, 0, Some("LUNCH")).unwrap();
    assert!(hit.is_empty(), "the matching message is older than B keeps");
    let hit = a.hub.list_sms_threads(&ida, None, None, 0, Some("LUNCH")).unwrap();
    assert_eq!(hit.len(), 1);
    assert_eq!(hit[0].last.id, "late");
    assert_eq!(hit[0].matched.as_ref().map(|m| m.id.as_str()), Some("lunch"));
    assert!(a.hub.list_sms_threads(&ida, None, None, 0, None).unwrap().iter().all(|t| t.matched.is_none()), "no search, no match");
    let json = serde_json::to_value(&hit[0]).unwrap();
    assert_eq!(json["match"]["id"], "lunch", "`match` in JSON");
    a.hub.shutdown().await;
    b.hub.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_phones_messaging_and_dialler_apps_reach_its_sinks() {
    let svc = service("apps");
    let a = TestHub::start_with(&temp_dir("apps-a"), "Phone A", &svc, phone_roles).await;
    let b = TestHub::start_with(&temp_dir("apps-b"), "PC B", &svc, desktop_roles).await;
    pair(&a, &b).await;
    let ida = a.id();
    let changed = |e: &HubEvent| matches!(e, HubEvent::PhoneAppsChanged(s) if s.source == ida).then_some(());
    assert_eq!(b.hub.get_phone_apps(&ida).unwrap(), PhoneApps::default(), "unknown until the phone says");

    b.clear_events();
    a.hub.sms_set_info(Some("com.example.messages".into()), vec![]).unwrap();
    a.hub.calls_set_info(Some("com.example.dialer".into())).unwrap();
    let both = PhoneApps { messaging_app_id: Some("com.example.messages".into()), dialer_app_id: Some("com.example.dialer".into()) };
    wait_for("B knows both apps", T, || b.hub.get_phone_apps(&ida).unwrap() == both).await;
    b.wait_event("phone_apps_changed", T, changed).await;
    assert_eq!(a.hub.get_phone_apps(&ida).unwrap(), both, "the phone itself reports what its shell set");
    a.wait_event("phone_apps_changed on the phone", T, changed).await;
    let json = serde_json::to_value(HubEvent::PhoneAppsChanged(SourceRef { source: ida.clone() })).unwrap();
    assert_eq!((json["event"].as_str(), json["payload"]["source"].as_str()), (Some("phone_apps_changed"), Some(ida.as_str())));
    assert_eq!(serde_json::to_value(&both).unwrap(), serde_json::json!({ "messaging_app_id": "com.example.messages", "dialer_app_id": "com.example.dialer" }));

    // A capability switched off for the phone hides its app; switched on, it is back.
    b.clear_events();
    b.hub.set_capability_enabled(&ida, "sms", false).unwrap();
    b.wait_event("phone_apps_changed (sms off)", T, changed).await;
    assert_eq!(b.hub.get_phone_apps(&ida).unwrap(), PhoneApps { messaging_app_id: None, ..both.clone() });
    b.clear_events();
    b.hub.set_capability_enabled(&ida, "sms", true).unwrap();
    b.wait_event("phone_apps_changed (sms on)", T, changed).await;
    assert_eq!(b.hub.get_phone_apps(&ida).unwrap(), both);
    b.clear_events();
    b.hub.set_capability_enabled(&ida, "calls", false).unwrap();
    b.wait_event("phone_apps_changed (calls off)", T, changed).await;
    assert_eq!(b.hub.get_phone_apps(&ida).unwrap(), PhoneApps { dialer_app_id: None, ..both.clone() });
    b.hub.set_capability_enabled(&ida, "calls", true).unwrap();
    b.wait_event("phone_apps_changed (calls on)", T, changed).await;
    tokio::time::sleep(Duration::from_millis(200)).await;

    // A change on the phone, and clearing one.
    b.clear_events();
    a.hub.calls_set_info(None).unwrap();
    b.wait_event("phone_apps_changed (no dialler)", T, changed).await;
    assert_eq!(b.hub.get_phone_apps(&ida).unwrap(), PhoneApps { dialer_app_id: None, ..both.clone() });
    a.hub.calls_set_info(Some("com.example.dialer".into())).unwrap();
    wait_for("dialler back", T, || b.hub.get_phone_apps(&ida).unwrap() == both).await;

    // Kept while the phone is away; gone once it is unpaired.
    a.hub.shutdown().await;
    wait_for("A offline", T, || !b.online(&ida)).await;
    assert_eq!(b.hub.get_phone_apps(&ida).unwrap(), both, "kept while the phone is away");
    b.clear_events();
    b.hub.unpair(&ida).await.unwrap();
    b.wait_event("phone_apps_changed (unpaired)", T, changed).await;
    assert_eq!(b.hub.get_phone_apps(&ida).unwrap(), PhoneApps::default());
    assert!(b.hub.get_phone_apps("not an id").is_err());
    b.hub.shutdown().await;
}
