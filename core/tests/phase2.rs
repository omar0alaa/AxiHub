//! Phase 2 between real hubs in one process, local-network-only, on this machine: clipboard,
//! notifications with history and backfill across two and three hubs, files (complete, cancelled,
//! interrupted and resumed), links and ring.
//!
//! Set `AXIHUB_TEST_LOG=1` and add `-- --nocapture` to print the hubs' logs.

mod common;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use axihub_core::*;
use common::*;

fn text(t: &str) -> ClipboardContent {
    ClipboardContent {
        kind: ClipboardKind::Text,
        mime: "text/plain".into(),
        text: Some(t.into()),
        data_path: None,
        size: 0,
        origin: String::new(),
        time: 0,
    }
}

fn clip_received(e: &HubEvent) -> Option<ClipboardReceived> {
    match e {
        HubEvent::ClipboardReceived(c) => Some(c.clone()),
        _ => None,
    }
}

/// Waits a moment and checks that nothing more arrived.
async fn quiet_for(h: &TestHub, ms: u64, count_before: usize) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
    let n = h.matching(clip_received).len();
    assert_eq!(n, count_before, "{}: unexpected clipboard content arrived", h.name);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn clipboard_both_ways_without_echo() {
    let svc = service("clip");
    let a = TestHub::start(&temp_dir("clip-a"), "Clip A", &svc, false).await;
    let b = TestHub::start(&temp_dir("clip-b"), "Clip B", &svc, false).await;
    pair(&a, &b).await;
    let (ida, idb) = (a.id(), b.id());

    // ---- A copies; B receives; B's shell writes it to its clipboard, which must not echo ----
    a.hub.clipboard_local_changed(Some(text("hello from A")), false).unwrap();
    let got = b.wait_event("text from A", T, clip_received).await;
    assert_eq!(got.from, ida);
    assert_eq!(got.content.text.as_deref(), Some("hello from A"));
    assert_eq!(got.content.origin, ida);
    assert!(got.apply);
    b.hub.clipboard_local_changed(Some(got.content.clone()), false).unwrap(); // the shell applied it
    quiet_for(&a, 1500, 0).await;

    // ---- B copies; A receives; no echo back ----
    b.hub.clipboard_local_changed(Some(text("reply from B\r\nsecond line")), false).unwrap();
    let got = a.wait_event("text from B", T, clip_received).await;
    assert_eq!(got.content.text.as_deref(), Some("reply from B\nsecond line"), "line endings normalised");
    a.hub.clipboard_local_changed(Some(text("reply from B\r\nsecond line")), false).unwrap(); // shell applies (CRLF)
    quiet_for(&b, 1500, 1).await;
    assert_eq!(a.hub.get_last_clipboard().and_then(|c| c.text).as_deref(), Some("reply from B\nsecond line"));
    assert_eq!(b.hub.get_last_clipboard().and_then(|c| c.text).as_deref(), Some("reply from B\nsecond line"));

    // ---- sensitive content is never sent, not even manually ----
    a.hub.clipboard_local_changed(Some(text("hunter2")), true).unwrap();
    a.hub.clipboard_local_changed(None, true).expect("sensitive content may be left out");
    assert!(a.hub.clipboard_local_changed(None, false).is_err(), "only sensitive content may be left out");
    quiet_for(&b, 1500, 1).await;
    assert!(a.hub.send_clipboard(Some(&idb)).await.is_err(), "nothing to send after a sensitive copy");

    // ---- newest wins: a burst of copies ends with the last one ----
    for i in 0..20 {
        a.hub.clipboard_local_changed(Some(text(&format!("burst {i}"))), false).unwrap();
    }
    b.wait_event("the last of a burst", T, |e| clip_received(e).filter(|c| c.content.text.as_deref() == Some("burst 19"))).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let last = b.matching(clip_received).last().cloned().unwrap();
    assert_eq!(last.content.text.as_deref(), Some("burst 19"), "nothing older arrives after the newest");

    // ---- auto_send off: kept for the manual path ----
    a.hub.update_clipboard_settings(ClipboardSettingsPatch { auto_send: Some(false), ..Default::default() }).unwrap();
    let before = b.matching(clip_received).len();
    a.hub.clipboard_local_changed(Some(text("manual only")), false).unwrap();
    quiet_for(&b, 1000, before).await;
    a.hub.send_clipboard(Some(&idb)).await.expect("manual send");
    b.wait_event("manual send", T, |e| clip_received(e).filter(|c| c.content.text.as_deref() == Some("manual only"))).await;
    a.hub.update_clipboard_settings(ClipboardSettingsPatch { auto_send: Some(true), ..Default::default() }).unwrap();

    // ---- an image over a data stream; its re-encoded echo is not sent back ----
    let img_path = std::path::Path::new(&a.dir).join("copied.png");
    let img: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
    std::fs::write(&img_path, &img).unwrap();
    let before_a = a.matching(clip_received).len();
    a.hub
        .clipboard_local_changed(
            Some(ClipboardContent {
                kind: ClipboardKind::Image,
                mime: "image/png".into(),
                text: None,
                data_path: Some(img_path.display().to_string()),
                size: 0,
                origin: String::new(),
                time: 0,
            }),
            false,
        )
        .unwrap();
    let got = b.wait_event("image", T, |e| clip_received(e).filter(|c| c.content.kind == ClipboardKind::Image)).await;
    let path = got.content.data_path.clone().expect("a file to read");
    assert_eq!(std::fs::read(&path).unwrap(), img, "the image arrives intact");
    assert_eq!(got.content.size, img.len() as u64);
    // B's clipboard re-encodes it: different bytes, right after applying.
    let reencoded = std::path::Path::new(&b.dir).join("reencoded.png");
    std::fs::write(&reencoded, &img[..1000]).unwrap();
    b.hub
        .clipboard_local_changed(
            Some(ClipboardContent { data_path: Some(reencoded.display().to_string()), ..got.content.clone() }),
            false,
        )
        .unwrap();
    quiet_for(&a, 1500, before_a).await;

    // ---- the receiver's size limit ----
    b.hub.update_clipboard_settings(ClipboardSettingsPatch { max_image_bytes: Some(1000), ..Default::default() }).unwrap();
    let img2: Vec<u8> = img.iter().map(|x| x.wrapping_add(1)).collect();
    std::fs::write(&img_path, &img2).unwrap();
    let before = b.matching(clip_received).len();
    a.hub
        .clipboard_local_changed(
            Some(ClipboardContent {
                kind: ClipboardKind::Image,
                mime: "image/png".into(),
                text: None,
                data_path: Some(img_path.display().to_string()),
                size: 0,
                origin: String::new(),
                time: 0,
            }),
            false,
        )
        .unwrap();
    quiet_for(&b, 1500, before).await;
    // And the sender's: over its own limit is an error.
    a.hub.update_clipboard_settings(ClipboardSettingsPatch { max_image_bytes: Some(1000), ..Default::default() }).unwrap();
    assert!(a.hub
        .clipboard_local_changed(
            Some(ClipboardContent {
                kind: ClipboardKind::Image,
                mime: "image/png".into(),
                text: None,
                data_path: Some(img_path.display().to_string()),
                size: 0,
                origin: String::new(),
                time: 0,
            }),
            false,
        )
        .is_err());

    // ---- switched off on B for A: B neither takes nor sends ----
    b.hub.set_capability_enabled(&ida, "clipboard", false).unwrap();
    let (nb, na) = (b.matching(clip_received).len(), a.matching(clip_received).len());
    a.hub.clipboard_local_changed(Some(text("after B switched it off")), false).unwrap();
    b.hub.clipboard_local_changed(Some(text("B's copy while off")), false).unwrap();
    quiet_for(&b, 1500, nb).await;
    quiet_for(&a, 0, na).await;
    assert!(b.hub.send_clipboard(Some(&ida)).await.is_err(), "manual send refused too");
    b.hub.set_capability_enabled(&ida, "clipboard", true).unwrap();
    b.hub.clipboard_local_changed(Some(text("B's copy after switching on")), false).unwrap();
    a.wait_event("after switching on", T, |e| {
        clip_received(e).filter(|c| c.content.text.as_deref() == Some("B's copy after switching on"))
    })
    .await;

    a.print_log();
    b.print_log();
    a.hub.shutdown().await;
    b.hub.shutdown().await;
}

// ---------------------------------------------------------------- notifications

fn post(key: &str, app: &str, title: &str, body: &str) -> PostedNotification {
    PostedNotification {
        key: key.into(),
        app_id: app.into(),
        app_name: app.rsplit('.').next().unwrap_or(app).to_string(),
        title: title.into(),
        text: body.into(),
        time: 0,
        actions: vec![NotificationAction { id: "reply".into(), label: "Reply".into(), input: true }],
        icon_png: None,
    }
}

fn changed(e: &HubEvent) -> Option<NotificationChanged> {
    match e {
        HubEvent::NotificationChanged(c) => Some(c.clone()),
        _ => None,
    }
}

fn changed_key(key: &'static str) -> impl Fn(&HubEvent) -> Option<NotificationChanged> {
    move |e| changed(e).filter(|c| c.item.key == key)
}

fn list(h: &TestHub, source: &str, state: NotificationListState) -> Vec<NotificationItem> {
    h.hub.list_notifications(source, state, None, 100, None, None).expect("list")
}

fn find(h: &TestHub, source: &str, key: &str) -> Option<NotificationItem> {
    list(h, source, NotificationListState::All).into_iter().find(|i| i.key == key)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn notifications_across_three_hubs_with_history() {
    let svc = service("notif");
    let mut a = TestHub::start(&temp_dir("notif-a"), "Phone A", &svc, true).await;
    let mut b = TestHub::start(&temp_dir("notif-b"), "Tablet B", &svc, false).await;
    let c = TestHub::start(&temp_dir("notif-c"), "PC C", &svc, false).await;
    pair(&a, &b).await;
    pair(&a, &c).await;
    pair(&b, &c).await;
    let (ida, idb, idc) = (a.id(), b.id(), c.id());
    let caps = b.device(&ida).unwrap().capabilities;
    assert!(caps.iter().any(|x| x.id == "notifications" && x.has_role(CapabilityRole::Source)), "A offers notifications as a source");
    assert!(
        !a.device(&idb).unwrap().capabilities.iter().any(|x| x.id == "notifications" && x.has_role(CapabilityRole::Source)),
        "B is a sink only"
    );
    assert!(b.hub.notification_posted(post("x", "com.x", "t", "t")).is_err(), "a sink-only device cannot post");

    // ---- posted on A, appears on B and C, with its icon ----
    let icon: Vec<u8> = (0..5000u32).map(|i| (i % 256) as u8).collect();
    let mut p = post("k1", "com.chat", "Sara", "On my way");
    p.icon_png = Some(icon.clone());
    a.hub.notification_posted(p).unwrap();
    for h in [&b, &c] {
        let ev = h.wait_event("k1 posted", T, changed_key("k1")).await;
        assert!(ev.is_new && !ev.backfill && ev.stored && ev.present);
        assert_eq!(ev.item.source, ida);
        assert_eq!(ev.item.title, "Sara");
        assert_eq!(ev.item.text, "On my way");
        assert_eq!(ev.item.state, NotificationState::Active);
        assert_eq!(ev.item.actions.len(), 1);
        let hash = ev.item.icon.clone().expect("an icon hash");
        let path = h.hub.get_notification_icon(&hash).unwrap().expect("icon fetched before the event");
        assert_eq!(std::fs::read(path).unwrap(), icon);
    }
    assert_eq!(find(&a, &ida, "k1").unwrap().title, "Sara", "the source keeps its own history");

    // ---- a reply from B reaches A ----
    b.hub.notification_action(&ida, "k1", "reply", Some("See you soon".into())).await.unwrap();
    let req = a
        .wait_event("action request", T, |e| match e {
            HubEvent::NotificationActionRequested(r) => Some(r.clone()),
            _ => None,
        })
        .await;
    assert_eq!((req.key.as_str(), req.action_id.as_str(), req.text.as_deref(), req.from.as_str()), ("k1", "reply", Some("See you soon"), idb.as_str()));

    // ---- a dismissal on C reaches A and B ----
    c.hub.notification_dismiss(&ida, "k1").await.unwrap();
    let d = a
        .wait_event("dismiss request", T, |e| match e {
            HubEvent::NotificationDismissRequested(r) => Some(r.clone()),
            _ => None,
        })
        .await;
    assert_eq!((d.key.as_str(), d.from.as_str()), ("k1", idc.as_str()));
    b.wait_event("k1 dismissed on B", T, |e| changed_key("k1")(e).filter(|c| c.item.state == NotificationState::Dismissed)).await;
    assert_eq!(find(&a, &ida, "k1").unwrap().state, NotificationState::Dismissed);
    wait_for("C's copy confirmed", T, || find(&c, &ida, "k1").is_some_and(|i| i.state == NotificationState::Dismissed)).await;
    assert!(list(&b, &ida, NotificationListState::Active).is_empty());
    assert_eq!(list(&b, &ida, NotificationListState::All).len(), 1, "kept in B's history");

    // ---- B goes away; A posts more; B comes back and catches up without presenting them ----
    b.hub.shutdown().await;
    wait_for("A sees B offline", T, || !a.online(&idb)).await;
    a.hub.notification_posted(post("k2", "com.chat", "Sam", "Dinner?")).unwrap();
    a.hub.notification_posted(post("k3", "com.mail", "Invoice", "Your invoice is ready")).unwrap();
    a.hub.notification_removed("k2").unwrap();
    a.hub.notification_posted(post("k3", "com.mail", "Invoice", "Your invoice is ready (updated)")).unwrap();
    c.wait_event("k3 update on C", T, |e| changed_key("k3")(e).filter(|c| c.item.text.ends_with("(updated)"))).await;
    b.restart().await;
    hint(&b.hub, &a.hub);
    hint(&a.hub, &b.hub);
    hint(&b.hub, &c.hub);
    b.wait_event("history changed after backfill", T, |e| match e {
        HubEvent::NotificationHistoryChanged(s) if s.source == ida => Some(()),
        _ => None,
    })
    .await;
    let k2 = find(&b, &ida, "k2").expect("k2 backfilled");
    assert_eq!(k2.state, NotificationState::Dismissed);
    let k3 = find(&b, &ida, "k3").expect("k3 backfilled");
    assert_eq!(k3.text, "Your invoice is ready (updated)", "the newest version of an updated item");
    assert_eq!(find(&b, &ida, "k1").unwrap().state, NotificationState::Dismissed, "history survived B's restart");
    let presented: Vec<_> = b.matching(changed).into_iter().filter(|c| c.is_new && !c.backfill).collect();
    assert!(presented.is_empty(), "backfilled items are not presented as new: {presented:?}");
    assert!(b.matching(changed).iter().any(|c| c.item.key == "k3" && c.backfill), "the active one is reported, marked backfill");

    // ---- search, filter, paging ----
    for i in 0..5 {
        a.hub.notification_posted(post(&format!("p{i}"), "com.chat", &format!("Sara {i}"), "page test")).unwrap();
    }
    wait_for("B has the page items", T, || find(&b, &ida, "p4").is_some()).await;
    let hits = b.hub.list_notifications(&ida, NotificationListState::All, None, 50, Some("INVOICE"), None).unwrap();
    assert_eq!(hits.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(), vec!["k3"], "search ignores case");
    let mail = b.hub.list_notifications(&ida, NotificationListState::All, None, 50, None, Some("com.mail")).unwrap();
    assert_eq!(mail.len(), 1);
    let apps = b.hub.list_notification_history_apps(&ida).unwrap();
    assert_eq!(apps.iter().map(|x| (x.app_id.as_str(), x.count)).collect::<Vec<_>>(), vec![("com.chat", 7), ("com.mail", 1)]);
    // Silent per device: still stored and listed, not presented.
    c.hub.update_notification_settings(NotificationSettingsPatch { silent_devices: Some(vec![ida.clone()]), ..Default::default() }).unwrap();
    a.hub.notification_posted(post("quiet", "com.mail", "Quiet", "stored, not presented")).unwrap();
    let ev = c.wait_event("quiet on C", T, changed_key("quiet")).await;
    assert!(ev.is_new && ev.stored && !ev.present);
    assert!(find(&c, &ida, "quiet").is_some());
    let ev = b.wait_event("quiet on B", T, changed_key("quiet")).await;
    assert!(ev.present, "B did not silence A");
    c.hub.update_notification_settings(NotificationSettingsPatch { silent_devices: Some(vec![]), ..Default::default() }).unwrap();
    let page1 = b.hub.list_notifications(&ida, NotificationListState::All, None, 3, None, None).unwrap();
    assert_eq!(page1.len(), 3);
    assert!(page1.windows(2).all(|w| w[0].seq > w[1].seq), "newest first");
    let page2 = b.hub.list_notifications(&ida, NotificationListState::All, Some(page1[2].seq), 3, None, None).unwrap();
    assert!(page2.iter().all(|i| i.seq < page1[2].seq) && !page2.is_empty());

    // ---- no_history: shown everywhere, kept nowhere after dismissal ----
    a.hub.set_notification_app_mode("com.otp", NotificationAppMode::NoHistory).unwrap();
    a.hub.notification_posted(post("otp1", "com.otp", "Code", "Your code is 482913")).unwrap();
    for h in [&b, &c] {
        let ev = h.wait_event("otp shown", T, changed_key("otp1")).await;
        assert!(ev.is_new, "shown on other devices");
    }
    a.hub.notification_removed("otp1").unwrap();
    for h in [&b, &c] {
        let ev = h.wait_event("otp withdrawn", T, |e| changed_key("otp1")(e).filter(|c| c.item.state == NotificationState::Dismissed)).await;
        assert!(!ev.stored, "the UI learns it is gone from storage");
        assert!(find(h, &ida, "otp1").is_none(), "{} keeps nothing of a no_history item", h.name);
    }
    assert!(find(&a, &ida, "otp1").is_none(), "nor does the source (only a tombstone without content)");

    // ---- off: never leaves the source, not even into its own history ----
    a.hub.set_notification_app_mode("com.bank", NotificationAppMode::Off).unwrap();
    a.hub.notification_posted(post("bank1", "com.bank", "Bank", "Balance 1,234")).unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    for h in [&a, &b, &c] {
        assert!(find(h, &ida, "bank1").is_none(), "{} has nothing of an off app", h.name);
    }
    assert!(b.matching(changed).iter().all(|c| c.item.key != "bank1"));
    let apps = a.hub.list_notification_apps().unwrap();
    let bank = apps.iter().find(|x| x.app_id == "com.bank").expect("the off app is listed");
    assert_eq!(bank.mode, NotificationAppMode::Off);
    assert!(bank.last_seen.is_some());
    assert_eq!(apps.iter().find(|x| x.app_id == "com.chat").unwrap().mode, NotificationAppMode::Sync, "default mode");

    // ---- switching an app to no_history removes its kept history everywhere ----
    a.hub.set_notification_app_mode("com.chat", NotificationAppMode::NoHistory).unwrap();
    for h in [&a, &b, &c] {
        wait_for("chat history dropped", T, || find(h, &ida, "k1").is_none() && find(h, &ida, "k2").is_none()).await;
        assert!(find(h, &ida, "p4").is_some(), "{}: active ones stay until dismissed", h.name);
    }

    // ---- dismissing on C while A is away: delivered when A is back ----
    a.hub.shutdown().await;
    wait_for("C sees A offline", T, || !c.online(&ida)).await;
    assert!(
        matches!(c.hub.notification_action(&ida, "k3", "open", None).await, Err(CoreError::Unreachable(_))),
        "an action needs the source"
    );
    c.hub.notification_dismiss(&ida, "k3").await.expect("queued");
    assert_eq!(find(&c, &ida, "k3").unwrap().state, NotificationState::Dismissed, "dismissed here at once");
    a.restart().await;
    for h in [&b, &c] {
        hint(&a.hub, &h.hub);
        hint(&h.hub, &a.hub);
    }
    let d = a
        .wait_event("queued dismissal arrives", T, |e| match e {
            HubEvent::NotificationDismissRequested(r) if r.key == "k3" => Some(r.clone()),
            _ => None,
        })
        .await;
    assert_eq!(d.from, idc);
    wait_for("B learns of the dismissal", T, || find(&b, &ida, "k3").is_some_and(|i| i.state == NotificationState::Dismissed)).await;
    assert_eq!(find(&a, &ida, "k3").unwrap().state, NotificationState::Dismissed, "A's own history survived its restart");
    assert_eq!(a.hub.list_notification_apps().unwrap().iter().find(|x| x.app_id == "com.bank").unwrap().mode, NotificationAppMode::Off, "modes survive a restart");

    // ---- clearing deletes the local copy only ----
    c.hub.clear_notification_history(Some(&ida)).unwrap();
    assert!(find(&c, &ida, "k3").is_none());
    assert!(find(&b, &ida, "k3").is_some(), "other devices keep theirs");
    assert!(!list(&c, &ida, NotificationListState::Active).is_empty(), "active ones stay");

    // ---- switched off on B for A: nothing more arrives on B ----
    b.hub.set_capability_enabled(&ida, "notifications", false).unwrap();
    a.hub.notification_posted(post("late", "com.mail", "Late", "after B switched it off")).unwrap();
    c.wait_event("late on C", T, changed_key("late")).await;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert!(find(&b, &ida, "late").is_none());

    // ---- settings ----
    let s = b.hub.update_notification_settings(NotificationSettingsPatch { history_days: Some(7), ..Default::default() }).unwrap();
    assert_eq!(s.history_days, 7);
    assert!(b.hub.update_notification_settings(NotificationSettingsPatch { history_days: Some(0), ..Default::default() }).is_err());

    for h in [&a, &b, &c] {
        h.print_log();
    }
    for h in [&a, &b, &c] {
        h.hub.shutdown().await;
    }
}

// ---------------------------------------------------------------- files, links, ring

/// Produces `size` bytes of a known pattern, slowly, so a transfer can be interrupted midway.
struct SlowSource {
    size: u64,
    delay: Duration,
}

fn pattern(i: u64) -> u8 {
    (i % 251) as u8
}

impl TransferSource for SlowSource {
    fn read(&self, _item: u32, offset: u64, max_len: u32) -> Result<Vec<u8>, FileAccessError> {
        std::thread::sleep(self.delay);
        let end = (offset + max_len as u64).min(self.size);
        Ok((offset..end).map(pattern).collect())
    }
}

/// Records the calls to `TransferItemObserver::item_finished`.
#[derive(Default)]
struct Finished {
    calls: std::sync::Mutex<Vec<(String, u32, bool)>>,
}

impl TransferItemObserver for Finished {
    fn item_finished(&self, transfer_id: String, item: u32, ok: bool) {
        self.calls.lock().unwrap().push((transfer_id, item, ok));
    }
}

impl Finished {
    fn of(&self, id: &str) -> Vec<(u32, bool)> {
        self.calls.lock().unwrap().iter().filter(|c| c.0 == id).map(|c| (c.1, c.2)).collect()
    }
}

/// A transfer must not be reported twice with the same content: every `transfer_changed` for it
/// differs from the one before.
fn assert_no_repeats(h: &TestHub, id: &str) {
    let all: Vec<Transfer> = h.matching(transfer).into_iter().filter(|t| t.id == id).collect();
    for w in all.windows(2) {
        assert_ne!(w[0], w[1], "{}: transfer_changed repeated an identical state: {:?}", h.name, w[1]);
    }
    let cancelled = all.iter().filter(|t| t.state == TransferState::Cancelled).count();
    assert!(cancelled <= 1, "{}: {cancelled} cancelled events for one transfer", h.name);
}

fn transfer(e: &HubEvent) -> Option<Transfer> {
    match e {
        HubEvent::TransferChanged(t) => Some(t.clone()),
        _ => None,
    }
}

async fn wait_state(h: &TestHub, id: &str, state: TransferState) -> Transfer {
    let id = id.to_string();
    h.wait_event(&format!("transfer {id} {state:?}"), Duration::from_secs(60), move |e| {
        transfer(e).filter(|t| t.id == id && t.state == state)
    })
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn files_links_and_ring() {
    let svc = service("files");
    let a = TestHub::start(&temp_dir("files-a"), "Files A", &svc, false).await;
    let b = TestHub::start(&temp_dir("files-b"), "Files B", &svc, false).await;
    pair(&a, &b).await;
    let (ida, idb) = (a.id(), b.id());
    let rx = std::path::Path::new(&b.dir).join("received");
    b.hub.update_file_settings(FileSettingsPatch { receive_dir: Some(rx.display().to_string()), ..Default::default() }).unwrap();

    // ---- a file and a folder, complete ----
    let src = std::path::Path::new(&a.dir).join("outbox");
    std::fs::create_dir_all(src.join("album").join("day 1")).unwrap();
    let big: Vec<u8> = (0..700_000u64).map(pattern).collect();
    std::fs::write(src.join("video.bin"), &big).unwrap();
    std::fs::write(src.join("album").join("cover.png"), b"cover").unwrap();
    std::fs::write(src.join("album").join("day 1").join("a.jpg"), b"aaaa").unwrap();
    let paths = vec![src.join("video.bin").display().to_string(), src.join("album").display().to_string()];
    let t = a.hub.send_files(&idb, &paths).await.expect("offer sent");
    assert_eq!(t.items.len(), 3);
    assert_eq!(t.direction, TransferDirection::Outgoing);
    let done_b = wait_state(&b, &t.id, TransferState::Done).await;
    wait_state(&a, &t.id, TransferState::Done).await;
    assert_eq!(done_b.bytes_done, done_b.bytes_total);
    assert_eq!(done_b.saved_paths.len(), 3);
    assert_eq!(std::fs::read(rx.join("video.bin")).unwrap(), big);
    assert_eq!(std::fs::read(rx.join("album").join("day 1").join("a.jpg")).unwrap(), b"aaaa", "folder structure kept");
    let progress = b.matching(transfer).into_iter().filter(|x| x.id == t.id && x.state == TransferState::Transferring).count();
    assert!(progress >= 1, "progress reported");

    // ---- the same file again: never overwrites ----
    let t2 = a.hub.send_files(&idb, &paths[..1]).await.unwrap();
    let done2 = wait_state(&b, &t2.id, TransferState::Done).await;
    assert!(done2.saved_paths[0].ends_with("video (1).bin"), "{:?}", done2.saved_paths);
    assert_eq!(std::fs::read(rx.join("video.bin")).unwrap(), big);

    // ---- cancelled midway by the receiver ----
    let size = 6 * 1024 * 1024;
    let slow = Arc::new(SlowSource { size, delay: Duration::from_millis(4) });
    let item = TransferItem { name: "slow/cancel me.bin".into(), size, mime: None };
    let finished = Arc::new(Finished::default());
    let t3 = a.hub.send_streams_observed(&idb, vec![item.clone()], slow.clone(), Some(finished.clone())).await.unwrap();
    b.wait_event("some progress", T, |e| transfer(e).filter(|x| x.id == t3.id && x.bytes_done > 512 * 1024)).await;
    b.hub.cancel_transfer(&t3.id).await.unwrap();
    wait_state(&b, &t3.id, TransferState::Cancelled).await;
    let on_a = wait_state(&a, &t3.id, TransferState::Cancelled).await;
    assert_eq!(on_a.error.as_deref(), Some("cancelled on the other device"));
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!rx.join("slow").join("cancel me.bin").exists(), "no file for a cancelled transfer");
    let partial = std::fs::read_dir(rx.join(".axihub-partial")).map(|d| d.count()).unwrap_or(0);
    assert_eq!(partial, 0, "partial data deleted");
    // One cancelled event per side, not one per later bookkeeping step.
    assert_no_repeats(&a, &t3.id);
    assert_no_repeats(&b, &t3.id);
    assert_eq!(b.matching(transfer).iter().filter(|t| t.id == t3.id && t.state == TransferState::Cancelled).count(), 1);
    assert_eq!(a.matching(transfer).iter().filter(|t| t.id == t3.id && t.state == TransferState::Cancelled).count(), 1);
    // The sender was told that the item it was reading is finished, unsuccessfully.
    wait_for("the cancelled item is reported finished", T, || !finished.of(&t3.id).is_empty()).await;
    assert_eq!(finished.of(&t3.id), vec![(0, false)]);

    // ---- interrupted (connection lost) and resumed from where it stopped ----
    let item = TransferItem { name: "resume.bin".into(), size, mime: None };
    let t4 = a.hub.send_streams_observed(&idb, vec![item], slow.clone(), Some(finished.clone())).await.unwrap();
    b.wait_event("progress before the cut", T, |e| transfer(e).filter(|x| x.id == t4.id && x.bytes_done > 1024 * 1024)).await;
    a.hub.drop_connections_for_test();
    b.wait_event("interruption reported", T, |e| {
        transfer(e).filter(|x| x.id == t4.id && x.error.as_deref().is_some_and(|m| m.contains("waiting to resume")))
    })
    .await;
    let done4 = wait_state(&b, &t4.id, TransferState::Done).await;
    wait_state(&a, &t4.id, TransferState::Done).await;
    let got = std::fs::read(&done4.saved_paths[0]).unwrap();
    assert_eq!(got.len() as u64, size);
    assert!(got.iter().enumerate().all(|(i, x)| *x == pattern(i as u64)), "resumed file is intact");
    let resumed = b.hub.recent_logs(0).iter().any(|l| l.message.contains(&format!("transfer {}: resuming", t4.id)));
    assert!(resumed, "the receiver resumed from a non-zero offset");
    // The interrupted stream was reported failed, the resumed one finished.
    let calls = finished.of(&t4.id);
    assert!(calls.len() >= 2 && calls[..calls.len() - 1].iter().all(|c| *c == (0, false)) && calls[calls.len() - 1] == (0, true), "{calls:?}");
    assert_no_repeats(&b, &t4.id);
    // Two items sent completely: each reported once, successfully, as soon as it is done.
    let two = vec![
        TransferItem { name: "two/a.bin".into(), size: 300_000, mime: None },
        TransferItem { name: "two/b.bin".into(), size: 200_000, mime: None },
    ];
    let t_two = a.hub.send_streams_observed(&idb, two, Arc::new(SlowSource { size: 300_000, delay: Duration::ZERO }), Some(finished.clone())).await.unwrap();
    wait_state(&a, &t_two.id, TransferState::Done).await;
    let mut calls = finished.of(&t_two.id);
    calls.sort();
    assert_eq!(calls, vec![(0, true), (1, true)]);

    // ---- auto_accept off: decline, then accept ----
    b.hub.update_file_settings(FileSettingsPatch { auto_accept: Some(false), ..Default::default() }).unwrap();
    let t5 = a.hub.send_files(&idb, &paths[..1]).await.unwrap();
    wait_state(&b, &t5.id, TransferState::Offered).await;
    b.hub.decline_transfer(&t5.id).await.unwrap();
    wait_state(&a, &t5.id, TransferState::Declined).await;
    let t6 = a.hub.send_files(&idb, &paths[..1]).await.unwrap();
    wait_state(&b, &t6.id, TransferState::Offered).await;
    assert!(b.hub.accept_transfer("nope").await.is_err());
    b.hub.accept_transfer(&t6.id).await.unwrap();
    wait_state(&b, &t6.id, TransferState::Done).await;
    wait_state(&a, &t6.id, TransferState::Done).await;
    // The sender cancels one in flight.
    b.hub.update_file_settings(FileSettingsPatch { auto_accept: Some(true), ..Default::default() }).unwrap();
    let t7 = a.hub.send_streams(&idb, vec![TransferItem { name: "x.bin".into(), size, mime: None }], slow.clone()).await.unwrap();
    b.wait_event("t7 progress", T, |e| transfer(e).filter(|x| x.id == t7.id && x.bytes_done > 256 * 1024)).await;
    a.hub.cancel_transfer(&t7.id).await.unwrap();
    wait_state(&b, &t7.id, TransferState::Cancelled).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_no_repeats(&a, &t7.id);
    assert_no_repeats(&b, &t7.id);
    let listed = a.hub.list_transfers();
    assert!(listed.iter().any(|x| x.id == t7.id && x.state == TransferState::Cancelled));
    assert!(listed.windows(2).all(|w| w[0].started_at >= w[1].started_at), "newest first");
    a.clear_events();
    assert_eq!(a.hub.clear_finished_transfers() as usize, listed.len());
    assert!(a.hub.list_transfers().is_empty());
    // Clearing is reported once, with the IDs that went; clearing nothing reports nothing.
    let cleared = a
        .wait_event("transfers_cleared", T, |e| match e {
            HubEvent::TransfersCleared(c) => Some(c.ids.clone()),
            _ => None,
        })
        .await;
    let mut expected: Vec<String> = listed.iter().map(|t| t.id.clone()).collect();
    expected.sort();
    assert_eq!(cleared, expected);
    assert_eq!(a.hub.clear_finished_transfers(), 0);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(a.matching(|e| matches!(e, HubEvent::TransfersCleared(_)).then_some(())).len(), 1);
    let fs = b.hub.update_file_settings(FileSettingsPatch { open_links: Some(true), ..Default::default() }).unwrap();
    assert!(fs.open_links && fs.receive_dir == rx.display().to_string());

    // ---- files switched off on B for A: B declines ----
    b.hub.set_capability_enabled(&ida, "files", false).unwrap();
    let t8 = a.hub.send_files(&idb, &paths[..1]).await.unwrap();
    wait_state(&a, &t8.id, TransferState::Declined).await;
    b.hub.set_capability_enabled(&ida, "files", true).unwrap();

    // ---- link ----
    a.hub.send_link(&idb, "https://example.com/a?b=c").await.unwrap();
    let l = b
        .wait_event("link", T, |e| match e {
            HubEvent::LinkReceived(l) => Some(l.clone()),
            _ => None,
        })
        .await;
    assert_eq!((l.from.as_str(), l.text.as_str()), (ida.as_str(), "https://example.com/a?b=c"));
    assert!(a.hub.send_link(&idb, "   ").await.is_err());

    // ---- ring ----
    let ring_state = |want: bool| {
        let ida = ida.clone();
        move |e: &HubEvent| match e {
            HubEvent::RingStateChanged(r) if r.device_id == ida && r.ringing == want => Some(()),
            _ => None,
        }
    };
    b.hub.ring(&ida).await.unwrap();
    let r = a.wait_event("ring", T, |e| if let HubEvent::RingRequested(r) = e { Some(r.clone()) } else { None }).await;
    assert_eq!(r.from, idb);
    b.wait_event("requester sees ringing", T, ring_state(true)).await;
    b.hub.stop_ring(&ida).await.unwrap();
    a.wait_event("ring stopped", T, |e| if let HubEvent::RingStopped(r) = e { Some(r.clone()) } else { None }).await;
    b.wait_event("requester sees it stopped", T, ring_state(false)).await;
    // Silenced on the ringing device: the requester learns it.
    b.clear_events();
    a.clear_events();
    b.hub.ring(&ida).await.unwrap();
    a.wait_event("ring again", T, |e| if let HubEvent::RingRequested(_) = e { Some(()) } else { None }).await;
    a.hub.ring_ended(None).await.unwrap();
    b.wait_event("requester learns it was silenced there", T, ring_state(false)).await;
    a.hub.set_capability_enabled(&idb, "ring", false).unwrap();
    let err = a.hub.ring(&idb).await.unwrap_err();
    assert!(err.to_string().contains("switched off"), "{err}");
    assert!(a.hub.ring(&"0".repeat(64)).await.is_err(), "not paired");

    // ---- a device that is not connected ----
    b.hub.shutdown().await;
    wait_for("A sees B offline", T, || !a.online(&idb)).await;
    let started = Instant::now();
    assert!(matches!(a.hub.send_link(&idb, "x").await, Err(CoreError::Unreachable(_))));
    assert!(started.elapsed() < Duration::from_secs(2), "fails at once, no dial");

    a.print_log();
    b.print_log();
    a.hub.shutdown().await;
}
