//! Phase 3 between real hubs in one process, local-network-only, on this machine: SMS (an
//! import of thousands of messages, backfill to a sink that connects later, live changes, sending
//! through the phone, the duplicate rule, a sink that was offline catching up), calls (ringing,
//! answered by request, refused, timed out, dialling, the call log), media (state, pictures,
//! commands, pacing), and the gaps (model, network health, clipboard per device, a source's
//! notification apps from afar, activity).
//!
//! Set `AXIHUB_TEST_LOG=1` and add `-- --nocapture` to print the hubs' logs.

mod common;

use std::time::{Duration, Instant};

use axihub_core::*;
use common::*;

const PHONE_NUMBER: &str = "+15550100";

fn msg(id: &str, thread: &str, time: u64, body: &str, read: bool) -> PostedSms {
    PostedSms {
        id: id.into(),
        thread: thread.into(),
        address: format!("+1555010{}", thread.len() % 10),
        contact_name: Some(format!("Contact {thread}")),
        direction: if id.ends_with('o') { SmsDirection::Outgoing } else { SmsDirection::Incoming },
        body: body.into(),
        attachments: 0,
        kind: SmsKind::Sms,
        time,
        read,
        status: SmsStatus::Received,
        sim: Some(0),
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64
}

fn history_changed(source: &str) -> impl Fn(&HubEvent) -> Option<()> + '_ {
    move |e| match e {
        HubEvent::SmsHistoryChanged(s) if s.source == source => Some(()),
        _ => None,
    }
}

fn total_sms(h: &TestHub, source: &str) -> u32 {
    h.hub.list_sms_threads(source, None, None, 500, None).unwrap().iter().map(|t| t.count).sum()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sms_import_backfill_send_and_catch_up() {
    let svc = service("sms");
    let a = TestHub::start_with(&temp_dir("sms-a"), "Phone A", &svc, phone_roles).await;
    let mut b = TestHub::start_with(&temp_dir("sms-b"), "PC B", &svc, desktop_roles).await;
    let mut c = TestHub::start_with(&temp_dir("sms-c"), "Tablet C", &svc, desktop_roles).await;
    pair(&a, &b).await;
    pair(&a, &c).await;
    let (ida, idb, idc) = (a.id(), b.id(), c.id());
    assert!(b.device(&ida).unwrap().capabilities.iter().any(|x| x.id == "sms" && x.has_role(CapabilityRole::Source)));
    assert!(b.hub.sms_upsert(vec![msg("x", "t", 1, "x", true)]).is_err(), "a sink cannot report messages");
    a.hub.sms_set_info(Some("com.messages".into()), vec![SimInfo { slot: 0, label: "Work".into() }, SimInfo { slot: 1, label: "Home".into() }]).unwrap();

    // ---- C goes away; A imports 3000 messages in 30 conversations (newest first, as a shell would) ----
    c.hub.shutdown().await;
    wait_for("A sees C offline", T, || !a.online(&idc)).await;
    let base = now_ms() - 10 * 86_400_000;
    let all: Vec<PostedSms> = (0..3000u64)
        .rev()
        .map(|i| {
            let thread = format!("thread{}", i % 30);
            let id = if i % 3 == 0 { format!("{i}o") } else { format!("{i}") };
            msg(&id, &thread, base + i * 1000, &format!("message number {i} in {thread}"), i < 2970)
        })
        .collect();
    let t0 = Instant::now();
    for chunk in all.chunks(500) {
        a.hub.sms_upsert(chunk.to_vec()).unwrap();
    }
    let import = t0.elapsed();
    // The shell re-reports a chunk it is unsure about: nothing new.
    a.hub.sms_upsert(all[..500].to_vec()).unwrap();
    assert_eq!(total_sms(&a, &ida), 3000, "the phone lists its own messages");
    println!("import of 3000 messages on the phone: {import:?}");

    // ---- B was connected: the import reached it live, as a bulk change ----
    wait_for("B holds the 3000 messages", Duration::from_secs(60), || total_sms(&b, &ida) == 3000).await;
    assert!(b.matching(|e| match e {
        HubEvent::SmsChanged(c) if c.present => Some(()),
        _ => None,
    })
    .is_empty(), "an import is never presented");

    // ---- C connects later and backfills everything ----
    let t1 = Instant::now();
    c.restart().await;
    hint(&c.hub, &a.hub);
    hint(&a.hub, &c.hub);
    c.wait_event("C's backfill", Duration::from_secs(90), history_changed(&ida)).await;
    println!("backfill of 3000 messages to a sink that connected later: {:?}", t1.elapsed());
    assert_eq!(total_sms(&c, &ida), 3000);
    let threads = c.hub.list_sms_threads(&ida, None, None, 0, None).unwrap();
    assert_eq!(threads.len(), 30);
    assert!(threads.windows(2).all(|w| w[0].last.time >= w[1].last.time), "newest conversation first");
    let newest = &threads[0];
    assert_eq!(newest.thread, "thread29", "message 2999 is in thread29");
    assert_eq!(newest.count, 100);
    assert_eq!(newest.contact_name.as_deref(), Some("Contact thread29"));
    // Unread: incoming messages 2970..2999 not read; every third is outgoing.
    let unread: u32 = threads.iter().map(|t| t.unread).sum();
    assert_eq!(unread, (2970..3000).filter(|i| i % 3 != 0).count() as u32);
    // Paging through threads with the cursor gives all 30 once.
    let p1 = c.hub.list_sms_threads(&ida, None, None, 12, None).unwrap();
    let last = p1.last().unwrap();
    let p2 = c.hub.list_sms_threads(&ida, Some(last.last.time), Some(&last.thread), 50, None).unwrap();
    assert_eq!(p1.len() + p2.len(), 30);
    assert!(p2.iter().all(|t| !p1.iter().any(|x| x.thread == t.thread)));
    // A conversation, newest first, paged.
    let page = c.hub.list_sms(&ida, "thread7", None, None, 40).unwrap();
    assert_eq!(page.len(), 40);
    assert!(page.windows(2).all(|w| w[0].time > w[1].time));
    let rest = c.hub.list_sms(&ida, "thread7", Some(page[39].time), Some(&page[39].id), 500).unwrap();
    assert_eq!(page.len() + rest.len(), 100);
    // The same messages as the phone's own copy.
    assert_eq!(a.hub.list_sms(&ida, "thread7", None, None, 5).unwrap().iter().map(|m| (m.id.clone(), m.body.clone(), m.read)).collect::<Vec<_>>(),
        page[..5].iter().map(|m| (m.id.clone(), m.body.clone(), m.read)).collect::<Vec<_>>());
    // Search: name, address and text, ignoring case; looks past the recent messages.
    let hits = c.hub.list_sms_threads(&ida, None, None, 0, Some("MESSAGE NUMBER 7 IN")).unwrap();
    assert_eq!(hits.iter().map(|t| t.thread.as_str()).collect::<Vec<_>>(), vec!["thread7"], "message 7 is old, in thread7");
    assert_eq!(c.hub.list_sms_threads(&ida, None, None, 0, Some("contact thread1")).unwrap().len(), 11, "thread1, thread10..19");
    assert_eq!(c.hub.list_sms_sims(&ida).unwrap().len(), 2);

    // ---- A new incoming message arrives live: presented on B and C ----
    a.hub.sms_upsert(vec![msg("new1", "thread3", now_ms(), "Are you coming?", false)]).unwrap();
    for h in [&b, &c] {
        let ev = h
            .wait_event("the new message", T, |e| match e {
                HubEvent::SmsChanged(x) if x.item.id == "new1" => Some(x.clone()),
                _ => None,
            })
            .await;
        assert!(ev.is_new && ev.present && !ev.backfill);
        assert_eq!(ev.item.source, ida);
        assert_eq!(ev.item.body, "Are you coming?");
    }

    // ---- No duplicates: the messaging app's notification is stored, not presented ----
    let note = |key: &str, app: &str| PostedNotification {
        key: key.into(),
        app_id: app.into(),
        app_name: app.into(),
        title: "Contact thread3".into(),
        text: "Are you coming?".into(),
        time: 0,
        actions: vec![],
        icon_png: None,
    };
    a.hub.notification_posted(note("n-sms", "com.messages")).unwrap();
    a.hub.notification_posted(note("n-chat", "com.chat")).unwrap();
    let get = |key: &'static str| {
        move |e: &HubEvent| match e {
            HubEvent::NotificationChanged(x) if x.item.key == key => Some(x.clone()),
            _ => None,
        }
    };
    let sms_note = b.wait_event("the messaging app's notification", T, get("n-sms")).await;
    assert!(sms_note.is_new && sms_note.stored && !sms_note.present, "stored but not presented");
    let chat_note = b.wait_event("another app's notification", T, get("n-chat")).await;
    assert!(chat_note.present);
    // A device that switched sms off for the phone presents it again.
    c.hub.set_capability_enabled(&ida, "sms", false).unwrap();
    a.hub.notification_posted(note("n-sms2", "com.messages")).unwrap();
    assert!(c.wait_event("the messaging app's notification on C", T, get("n-sms2")).await.present, "sms off: the notification is the only copy");
    c.hub.set_capability_enabled(&ida, "sms", true).unwrap();

    // ---- Sending from B through the phone ----
    let mut rx_a = a.hub.subscribe();
    let req = b.hub.send_sms(&ida, PHONE_NUMBER, "On my way", Some(1)).await.unwrap();
    assert_eq!(req.state, SmsSendState::Queued);
    let asked = timeout(
        T,
        async {
            loop {
                if let Ok(HubEvent::SmsSendRequested(r)) = rx_a.recv().await {
                    return r;
                }
            }
        },
        "the send request on the phone",
    )
    .await;
    assert_eq!((asked.address.as_str(), asked.body.as_str(), asked.sim, asked.from.as_str()), (PHONE_NUMBER, "On my way", Some(1), idb.as_str()));
    b.wait_event("sending", T, |e| match e {
        HubEvent::SmsSendChanged(r) if r.request_id == req.request_id && r.state == SmsSendState::Sending => Some(()),
        _ => None,
    })
    .await;
    a.hub.sms_send_result(&asked.request_id, true, None, Some("sent1o".into())).await.unwrap();
    a.hub.sms_upsert(vec![PostedSms { status: SmsStatus::Sent, ..msg("sent1o", "thread3", now_ms(), "On my way", true) }]).unwrap();
    let done = b
        .wait_event("sent", T, |e| match e {
            HubEvent::SmsSendChanged(r) if r.request_id == req.request_id && r.state == SmsSendState::Sent => Some(r.clone()),
            _ => None,
        })
        .await;
    assert_eq!(done.message_id.as_deref(), Some("sent1o"));
    wait_for("the sent message is in B's copy", T, || b.hub.list_sms(&ida, "thread3", None, None, 3).unwrap().iter().any(|m| m.id == "sent1o")).await;
    assert!(a.hub.sms_send_result(&asked.request_id, true, None, None).await.is_err(), "answered once");
    // A refusal from the phone.
    let req2 = b.hub.send_sms(&ida, PHONE_NUMBER, "second", None).await.unwrap();
    let asked2 = timeout(
        T,
        async {
            loop {
                if let Ok(HubEvent::SmsSendRequested(r)) = rx_a.recv().await {
                    return r;
                }
            }
        },
        "the second request",
    )
    .await;
    a.hub.sms_send_result(&asked2.request_id, false, Some("no signal".into()), None).await.unwrap();
    let failed = b
        .wait_event("failed", T, |e| match e {
            HubEvent::SmsSendChanged(r) if r.request_id == req2.request_id && r.state == SmsSendState::Failed => Some(r.clone()),
            _ => None,
        })
        .await;
    assert_eq!(failed.error.as_deref(), Some("no signal"));
    let kinds: Vec<String> = b.hub.list_activity(Some(&ida), None, 0).unwrap().into_iter().map(|e| e.kind).collect();
    assert!(kinds.contains(&"sms_sent".to_string()) && kinds.contains(&"sms_failed".to_string()), "{kinds:?}");
    let sent_entry = b.hub.list_activity(Some(&ida), None, 0).unwrap().into_iter().find(|e| e.kind == "sms_sent").unwrap();
    assert_eq!(sent_entry.detail.get("address").map(String::as_str), Some(PHONE_NUMBER));
    // Bad input and a phone that is away.
    assert!(matches!(b.hub.send_sms(&ida, "", "x", None).await, Err(CoreError::InvalidArgument(_))));

    // ---- Marking read from B ----
    assert!(b.hub.list_sms_threads(&ida, None, None, 0, None).unwrap().iter().find(|t| t.thread == "thread3").unwrap().unread > 0);
    b.hub.sms_mark_read(&ida, "thread3").await.unwrap();
    assert_eq!(b.hub.list_sms_threads(&ida, None, None, 0, None).unwrap().iter().find(|t| t.thread == "thread3").unwrap().unread, 0, "read here at once");
    let mr = timeout(
        T,
        async {
            loop {
                if let Ok(HubEvent::SmsMarkReadRequested(r)) = rx_a.recv().await {
                    return r;
                }
            }
        },
        "the mark-read request",
    )
    .await;
    assert_eq!((mr.thread.as_str(), mr.from.as_str()), ("thread3", idb.as_str()));

    // ---- C goes away again; A changes things; C catches up ----
    c.hub.shutdown().await;
    wait_for("A sees C offline", T, || !a.online(&idc)).await;
    a.hub.sms_upsert(vec![msg("late1", "thread5", now_ms(), "while you were away", false)]).unwrap();
    a.hub.sms_upsert(vec![msg("2999", "thread29", base + 2999 * 1000, "message number 2999 in thread29", true)]).unwrap();
    a.hub.sms_removed(vec!["2998".into(), "unknown".into()]).unwrap();
    let removed = b
        .wait_event("removal on B", T, |e| match e {
            HubEvent::SmsRemoved(r) if r.source == ida => Some(r.ids.clone()),
            _ => None,
        })
        .await;
    assert_eq!(removed, vec!["2998".to_string()]);
    c.restart().await;
    hint(&c.hub, &a.hub);
    hint(&a.hub, &c.hub);
    wait_for("C caught up", T, || c.hub.list_sms(&ida, "thread5", None, None, 1).unwrap().first().is_some_and(|m| m.id == "late1")).await;
    let t28 = c.hub.list_sms(&ida, "thread28", None, None, 3).unwrap();
    assert!(!t28.is_empty() && t28.iter().all(|m| m.id != "2998"), "the deleted message is gone on C");
    let t29 = c.hub.list_sms(&ida, "thread29", None, None, 3).unwrap();
    assert!(t29.iter().find(|m| m.id == "2999").unwrap().read, "marked read while C was away");
    assert_eq!(total_sms(&c, &ida), total_sms(&a, &ida), "C holds what the phone holds");
    assert!(c.matching(|e| match e {
        HubEvent::SmsChanged(x) if x.present => Some(()),
        _ => None,
    })
    .is_empty(), "nothing from a backfill is presented");

    // ---- Clearing B's copy; B's next backfill fills it again ----
    b.hub.clear_sms_history(Some(&ida)).unwrap();
    assert_eq!(total_sms(&b, &ida), 0);
    assert!(a.hub.clear_sms_history(Some(&ida)).is_err(), "the phone's own messages cannot be cleared");
    b.restart().await;
    hint(&b.hub, &a.hub);
    hint(&a.hub, &b.hub);
    wait_for("B refilled", Duration::from_secs(90), || total_sms(&b, &ida) == total_sms(&a, &ida)).await;

    // ---- Settings; the phone away ----
    let s = b.hub.update_sms_settings(SmsSettingsPatch { show_from_others: Some(false), ..Default::default() }).unwrap();
    assert!(!s.show_from_others);
    let held = total_sms(&b, &ida);
    assert!(held > 3000);
    a.hub.shutdown().await;
    wait_for("B sees A offline", T, || !b.online(&ida)).await;
    assert!(matches!(b.hub.send_sms(&ida, PHONE_NUMBER, "x", None).await, Err(CoreError::Unreachable(_))), "nothing is queued");
    assert_eq!(total_sms(&b, &ida), held, "conversations stay readable while the phone is away");
    for h in [&a, &b, &c] {
        h.print_log();
    }
    b.hub.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn calls_ring_answer_refuse_and_history() {
    let svc = service("calls");
    let a = TestHub::start_with(&temp_dir("calls-a"), "Phone A", &svc, phone_roles).await;
    let b = TestHub::start_with(&temp_dir("calls-b"), "PC B", &svc, desktop_roles).await;
    pair(&a, &b).await;
    let (ida, idb) = (a.id(), b.id());
    a.hub.calls_set_info(Some("com.dialer".into())).unwrap();
    let call = |state: CallState| PostedCall {
        id: "call1".into(),
        state,
        direction: CallDirection::Incoming,
        number: Some(PHONE_NUMBER.into()),
        contact_name: Some("Sara".into()),
        started_at: now_ms(),
        connected_at: None,
        sim: None,
        muted: Some(false),
    };
    let changed = |e: &HubEvent| match e {
        HubEvent::CallsChanged(c) => Some(c.clone()),
        _ => None,
    };

    // ---- An incoming call rings on B, once ----
    a.hub.calls_set(vec![call(CallState::Ringing)]).unwrap();
    let ev = b.wait_event("ringing", T, |e| changed(e).filter(|c| !c.calls.is_empty())).await;
    assert!(ev.ring);
    assert_eq!(ev.source, ida);
    assert_eq!(ev.calls[0].contact_name.as_deref(), Some("Sara"));
    assert_eq!(b.hub.list_calls(None).unwrap().len(), 1);
    assert_eq!(b.hub.list_calls(Some(&ida)).unwrap()[0].state, CallState::Ringing);
    a.hub.calls_set(vec![muted(call(CallState::Ringing))]).unwrap();
    b.wait_event("an update while ringing", T, |e| changed(e).filter(|c| c.calls.first().is_some_and(|x| x.muted == Some(true)))).await;
    assert_eq!(b.matching(changed).iter().filter(|c| c.ring).count(), 1, "ring is true once per call");
    // The dialler's notification is not presented on B.
    a.hub
        .notification_posted(PostedNotification {
            key: "dialer".into(),
            app_id: "com.dialer".into(),
            app_name: "Phone".into(),
            title: "Incoming call".into(),
            text: "Sara".into(),
            time: 0,
            actions: vec![],
            icon_png: None,
        })
        .unwrap();
    let n = b
        .wait_event("the dialler notification", T, |e| match e {
            HubEvent::NotificationChanged(x) if x.item.key == "dialer" => Some(x.clone()),
            _ => None,
        })
        .await;
    assert!(!n.present);

    // ---- B answers; A's shell performs it and confirms ----
    let mut rx_a = a.hub.subscribe();
    let (hb, ida2) = (b.hub.clone(), ida.clone());
    let answering = tokio::spawn(async move { hb.call_action(&ida2, "call1", CallAction::Answer).await });
    let req = timeout(
        T,
        async {
            loop {
                if let Ok(HubEvent::CallActionRequested(r)) = rx_a.recv().await {
                    return r;
                }
            }
        },
        "the action request",
    )
    .await;
    assert_eq!((req.call_id.as_str(), req.action, req.from.as_str()), ("call1", CallAction::Answer, idb.as_str()));
    a.hub.call_request_result(&req.request_id, true, None).await.unwrap();
    answering.await.unwrap().expect("the phone confirmed");
    a.hub.calls_set(vec![PostedCall { connected_at: Some(now_ms()), ..call(CallState::Active) }]).unwrap();
    b.wait_event("active", T, |e| changed(e).filter(|c| c.calls.first().is_some_and(|x| x.state == CallState::Active))).await;

    // ---- A refusal, and a phone that does not answer ----
    let (hb, ida2) = (b.hub.clone(), ida.clone());
    let muting = tokio::spawn(async move { hb.call_action(&ida2, "call1", CallAction::Mute).await });
    let req = timeout(
        T,
        async {
            loop {
                if let Ok(HubEvent::CallActionRequested(r)) = rx_a.recv().await {
                    return r;
                }
            }
        },
        "the mute request",
    )
    .await;
    a.hub.call_request_result(&req.request_id, false, Some("not supported here".into())).await.unwrap();
    match muting.await.unwrap() {
        Err(CoreError::Failed(why)) => assert_eq!(why, "not supported here"),
        other => panic!("{other:?}"),
    }
    let t0 = Instant::now();
    match b.hub.call_action(&ida, "call1", CallAction::Silence).await {
        Err(CoreError::Failed(why)) => assert!(why.contains("did not answer"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert!(t0.elapsed() >= Duration::from_secs(9) && t0.elapsed() < Duration::from_secs(15), "fails after 10 s: {:?}", t0.elapsed());

    // ---- Dialling ----
    let (hb, ida2) = (b.hub.clone(), ida.clone());
    let dialling = tokio::spawn(async move { hb.dial(&ida2, "+15550199", Some(1)).await });
    let d = timeout(
        T,
        async {
            loop {
                if let Ok(HubEvent::DialRequested(r)) = rx_a.recv().await {
                    return r;
                }
            }
        },
        "the dial request",
    )
    .await;
    assert_eq!((d.number.as_str(), d.sim), ("+15550199", Some(1)));
    a.hub.call_request_result(&d.request_id, true, None).await.unwrap();
    dialling.await.unwrap().unwrap();

    // ---- The call ends; activity on B ----
    a.hub.calls_set(vec![]).unwrap();
    b.wait_event("no calls", T, |e| changed(e).filter(|c| c.calls.is_empty())).await;
    let kinds: Vec<String> = b.hub.list_activity(Some(&ida), None, 0).unwrap().into_iter().rev().map(|e| e.kind).collect();
    let calls_kinds: Vec<&str> = kinds.iter().map(String::as_str).filter(|k| k.starts_with("call_")).collect();
    assert_eq!(calls_kinds, vec!["call_incoming", "call_answered"]);
    // A second call that is never answered: missed.
    a.hub.calls_set(vec![PostedCall { id: "call2".into(), ..call(CallState::Ringing) }]).unwrap();
    b.wait_event("call2 rings", T, |e| changed(e).filter(|c| c.ring && c.calls.iter().any(|x| x.id == "call2"))).await;
    a.hub.calls_set(vec![]).unwrap();
    wait_for("a missed call in the activity", T, || {
        b.hub.list_activity(Some(&ida), None, 0).unwrap().iter().any(|e| e.kind == "call_missed")
    })
    .await;

    // ---- The call log: deduplicated, newest first, searchable ----
    let entry = |id: &str, kind: CallKind, time: u64, number: &str| PostedCallRecord {
        id: id.into(),
        number: Some(number.into()),
        contact_name: if number == PHONE_NUMBER { Some("Sara".into()) } else { None },
        kind,
        time,
        duration_s: 42,
        sim: None,
    };
    let t = now_ms();
    let log = vec![entry("l3", CallKind::Missed, t - 1000, "+15550123"), entry("l2", CallKind::Incoming, t - 2000, PHONE_NUMBER), entry("l1", CallKind::Outgoing, t - 3000, PHONE_NUMBER)];
    a.hub.call_log_upsert(log.clone()).unwrap();
    wait_for("B has the call log", T, || b.hub.list_call_history(&ida, None, None, 0, None).unwrap().len() == 3).await;
    b.clear_events();
    a.hub.call_log_upsert(log).unwrap();
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert!(b.matching(|e| matches!(e, HubEvent::CallHistoryChanged(_)).then_some(())).is_empty(), "the same entries again change nothing");
    let hist = b.hub.list_call_history(&ida, None, None, 0, None).unwrap();
    assert_eq!(hist.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), vec!["l3", "l2", "l1"]);
    assert_eq!(b.hub.list_call_history(&ida, None, None, 0, Some("sara")).unwrap().len(), 2);
    let page = b.hub.list_call_history(&ida, Some(hist[0].time), Some(&hist[0].id), 1, None).unwrap();
    assert_eq!(page[0].id, "l2");
    a.hub.call_log_removed(vec!["l1".into()]).unwrap();
    wait_for("the removal reaches B", T, || b.hub.list_call_history(&ida, None, None, 0, None).unwrap().len() == 2).await;

    // ---- The phone disconnects during a call: the call ends on B ----
    a.hub.calls_set(vec![call(CallState::Active)]).unwrap();
    b.wait_event("active again", T, |e| changed(e).filter(|c| !c.calls.is_empty() && c.calls[0].state == CallState::Active)).await;
    b.clear_events();
    a.hub.shutdown().await;
    b.wait_event("calls end with the connection", T, |e| changed(e).filter(|c| c.calls.is_empty())).await;
    assert!(b.hub.list_calls(None).unwrap().is_empty());
    assert!(matches!(b.hub.call_action(&ida, "call1", CallAction::HangUp).await, Err(CoreError::Unreachable(_))));
    assert_eq!(b.hub.list_call_history(&ida, None, None, 0, None).unwrap().len(), 2, "the history stays");
    a.print_log();
    b.print_log();
    b.hub.shutdown().await;
}

/// The same call, muted.
fn muted(c: PostedCall) -> PostedCall {
    PostedCall { muted: Some(true), ..c }
}

fn png(seed: u8) -> Vec<u8> {
    let mut v = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    v.extend((0..20_000u32).map(|i| (i as u8).wrapping_mul(seed)));
    v
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn media_state_pictures_commands_and_pacing() {
    let svc = service("media");
    let a = TestHub::start_with(&temp_dir("media-a"), "Phone A", &svc, phone_roles).await;
    let b = TestHub::start_with(&temp_dir("media-b"), "PC B", &svc, desktop_roles).await;
    pair(&a, &b).await;
    let (ida, idb) = (a.id(), b.id());
    let session = |title: &str, art: Option<&str>| PostedMediaSession {
        id: "player1".into(),
        app_id: "com.music".into(),
        app_name: "Music".into(),
        title: title.into(),
        artist: "An artist".into(),
        album: "An album".into(),
        duration_ms: Some(200_000),
        position_ms: Some(1000),
        position_at: now_ms(),
        rate: 1.0,
        state: MediaPlayback::Playing,
        actions: vec![MediaAction::Pause, MediaAction::Next, MediaAction::Seek],
        art_key: art.map(str::to_string),
    };

    // ---- A plays something with a picture the core does not have yet ----
    a.hub.media_set(vec![session("Song one", Some("art-1"))], Some(MediaVolume { level: 7, max: 15, muted: false })).unwrap();
    let asked = a
        .wait_event("the picture is asked for", T, |e| match e {
            HubEvent::MediaArtRequested(r) => Some(r.art_key.clone()),
            _ => None,
        })
        .await;
    assert_eq!(asked, "art-1");
    let first = b.wait_event("the state on B", T, media_of(&ida)).await;
    assert_eq!(first.sessions[0].title, "Song one");
    assert_eq!(first.sessions[0].art, None, "no picture yet");
    assert_eq!(first.volume.as_ref().map(|v| v.level), Some(7));
    // The shell answers; the session now names the picture and B fetches it.
    a.hub.media_art("art-1", png(3)).unwrap();
    let with_art = b.wait_event("the state with a picture", T, |e| media_of(&ida)(e).filter(|m| m.sessions[0].art.is_some())).await;
    let hash = with_art.sessions[0].art.clone().unwrap();
    wait_for("B fetched the picture", T, || b.hub.get_media_art(&hash).unwrap().is_some()).await;
    assert_eq!(b.hub.get_media_art_bytes(&hash).unwrap().unwrap(), png(3));
    assert!(b.hub.get_media_art(&hash).unwrap().unwrap().ends_with(".png"));
    assert!(a.hub.media_art("art-x", b"not a picture".to_vec()).is_err());
    // The same key later: no second request.
    a.clear_events();
    a.hub.media_set(vec![session("Song one", Some("art-1"))], None).unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(a.matching(|e| matches!(e, HubEvent::MediaArtRequested(_)).then_some(())).is_empty());
    assert_eq!(b.hub.list_media().len(), 1);
    assert_eq!(b.hub.get_media(&ida).unwrap().unwrap().sessions.len(), 1);
    assert!(a.hub.get_media(&ida).unwrap().is_some(), "a source sees its own state");

    // ---- Commands from B ----
    let mut rx_a = a.hub.subscribe();
    b.hub.media_command(&ida, "player1", MediaAction::Seek, Some(30_000)).await.unwrap();
    b.hub.set_media_volume(&ida, 3).await.unwrap();
    let (mut cmd, mut vol) = (None, None);
    timeout(
        T,
        async {
            while cmd.is_none() || vol.is_none() {
                match rx_a.recv().await {
                    Ok(HubEvent::MediaCommandRequested(r)) => cmd = Some(r),
                    Ok(HubEvent::MediaVolumeRequested(r)) => vol = Some(r),
                    _ => {}
                }
            }
        },
        "the commands on A",
    )
    .await;
    let cmd = cmd.unwrap();
    assert_eq!((cmd.session_id.as_str(), cmd.action, cmd.position_ms, cmd.from.as_str()), ("player1", MediaAction::Seek, Some(30_000), idb.as_str()));
    assert_eq!(vol.unwrap().level, 3);
    assert!(b.hub.media_command(&ida, "player1", MediaAction::Seek, None).await.is_err(), "seek needs a position");

    // ---- Both ways: B is a media source too ----
    b.hub.media_set(vec![session("PC song", None)], None).unwrap();
    a.wait_event("B's state on A", T, media_of(&idb)).await;

    // ---- Pacing: thirty changes within a moment arrive as a few, the newest last ----
    tokio::time::sleep(Duration::from_millis(600)).await;
    b.clear_events();
    let t0 = Instant::now();
    for i in 0..30 {
        a.hub.media_set(vec![session(&format!("Track {i}"), Some("art-1"))], None).unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let sent_in = t0.elapsed();
    b.wait_event("the newest state", T, |e| media_of(&ida)(e).filter(|m| m.sessions[0].title == "Track 29")).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let got = b.matching(media_of(&ida));
    let limit = (sent_in.as_millis() as usize / 250) + 2;
    assert!(got.len() <= limit, "at most four a second: {} updates in {sent_in:?}", got.len());
    assert_eq!(got.last().unwrap().sessions[0].title, "Track 29");

    // ---- A disconnects: nothing plays there any more ----
    a.hub.shutdown().await;
    b.wait_event("empty state on disconnect", T, |e| media_of(&ida)(e).filter(|m| m.sessions.is_empty())).await;
    assert!(b.hub.list_media().is_empty());
    assert!(matches!(b.hub.media_command(&ida, "player1", MediaAction::Pause, None).await, Err(CoreError::Unreachable(_))));
    a.print_log();
    b.print_log();
    b.hub.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn gaps_model_health_clipboard_remote_apps_and_activity() {
    let svc = service("gaps");
    let mut a = TestHub::start_with(&temp_dir("gaps-a"), "Phone A", &svc, phone_roles).await;
    let b = TestHub::start_with(&temp_dir("gaps-b"), "PC B", &svc, desktop_roles).await;
    pair(&a, &b).await;
    let (ida, idb) = (a.id(), b.id());

    // ---- Model ----
    assert_eq!(b.device(&ida).unwrap().model.as_deref(), Some("Pixel phone"));
    assert_eq!(a.device(&idb).unwrap().model, None, "B has no model configured");
    assert_eq!(a.hub.get_self().model.as_deref(), Some("Pixel phone"));

    // ---- Network health ----
    let h = b.hub.get_network_health();
    assert_eq!(h.relay, RelayState::Off, "local network only");
    assert_eq!(h.relay_name, None);
    assert_eq!(h.discovery, DiscoveryState::Running);
    assert!(h.updated_at > 0);

    // ---- Clipboard per device ----
    let text = |t: &str| ClipboardContent { kind: ClipboardKind::Text, mime: "text/plain".into(), text: Some(t.into()), data_path: None, size: 0, origin: String::new(), time: 0 };
    a.hub.clipboard_local_changed(Some(text("copied on A")), false).unwrap();
    let ex = b
        .wait_event("clipboard_exchanged on B", T, |e| match e {
            HubEvent::ClipboardExchanged(r) => Some(r.clone()),
            _ => None,
        })
        .await;
    assert_eq!((ex.device.as_str(), ex.direction), (ida.as_str(), ClipboardDirection::Received));
    assert_eq!(b.hub.get_last_clipboard_for(&ida).unwrap().unwrap().content.text.as_deref(), Some("copied on A"));
    let sent = a.hub.get_last_clipboard_for(&idb).unwrap().unwrap();
    assert_eq!((sent.direction, sent.content.text.as_deref()), (ClipboardDirection::Sent, Some("copied on A")));
    assert!(b.hub.get_last_clipboard_for(&idb).unwrap().is_none(), "nothing exchanged with itself");

    // ---- A source's notification apps, from B ----
    a.hub
        .notification_posted(PostedNotification {
            key: "k".into(),
            app_id: "com.chat".into(),
            app_name: "Chat".into(),
            title: "t".into(),
            text: "x".into(),
            time: 0,
            actions: vec![],
            icon_png: None,
        })
        .unwrap();
    b.wait_event("apps changed on B", T, |e| match e {
        HubEvent::RemoteNotificationAppsChanged(s) if s.source == ida => Some(()),
        _ => None,
    })
    .await;
    let apps = b.hub.list_remote_notification_apps(&ida).await.unwrap();
    assert_eq!(apps.iter().map(|x| (x.app_id.as_str(), x.mode)).collect::<Vec<_>>(), vec![("com.chat", NotificationAppMode::Sync)]);
    b.clear_events();
    b.hub.set_remote_notification_app_mode(&ida, "com.chat", NotificationAppMode::NoHistory).await.unwrap();
    assert_eq!(a.hub.list_notification_apps().unwrap()[0].mode, NotificationAppMode::NoHistory, "applied on the source");
    b.wait_event("apps changed after the mode change", T, |e| match e {
        HubEvent::RemoteNotificationAppsChanged(s) if s.source == ida => Some(()),
        _ => None,
    })
    .await;
    assert!(a.matching(|e| match e {
        HubEvent::RemoteNotificationAppsChanged(s) if s.source == ida => Some(()),
        _ => None,
    })
    .len() >= 2, "the source's own views reload too");
    a.hub.update_notification_settings(NotificationSettingsPatch { allow_remote_app_modes: Some(false), ..Default::default() }).unwrap();
    match b.hub.set_remote_notification_app_mode(&ida, "com.chat", NotificationAppMode::Off).await {
        Err(CoreError::Failed(why)) => assert!(why.contains("does not allow"), "{why}"),
        other => panic!("refused expected, got {other:?}"),
    }
    assert_eq!(a.hub.list_notification_apps().unwrap()[0].mode, NotificationAppMode::NoHistory, "unchanged");
    assert!(matches!(a.hub.list_remote_notification_apps(&idb).await, Err(CoreError::Failed(_))), "B is not a notification source");

    // ---- Activity: kept across a restart, encrypted, filtered by device, a shell's own ----
    let mut detail = std::collections::HashMap::new();
    detail.insert("seconds".to_string(), "12".to_string());
    let own = b.hub.add_activity("screen_viewed", Some(&ida), detail).unwrap();
    assert!(b.hub.add_activity("Bad Kind", None, Default::default()).is_err());
    let added = b
        .wait_event("activity_added", T, |e| match e {
            HubEvent::ActivityAdded(x) if x.kind == "screen_viewed" => Some(x.clone()),
            _ => None,
        })
        .await;
    assert_eq!(added, own);
    let list = b.hub.list_activity(Some(&ida), None, 0).unwrap();
    let kinds: Vec<&str> = list.iter().map(|e| e.kind.as_str()).collect();
    for k in ["paired", "connected", "clipboard_received", "screen_viewed"] {
        assert!(kinds.contains(&k), "{k} in {kinds:?}");
    }
    assert!(list.windows(2).all(|w| w[0].id > w[1].id), "newest first");
    let clip = list.iter().find(|e| e.kind == "clipboard_received").unwrap();
    assert_eq!(clip.detail.get("kind").map(String::as_str), Some("text"));
    assert!(!clip.detail.values().any(|v| v.contains("copied on A")), "never the content");
    let page = b.hub.list_activity(None, Some(list[0].id), 1).unwrap();
    assert_eq!(page.len(), 1);
    assert!(page[0].id < list[0].id);
    // On A: sent the clipboard; survives A's restart.
    a.restart().await;
    hint(&a.hub, &b.hub);
    hint(&b.hub, &a.hub);
    let a_kinds: Vec<String> = a.hub.list_activity(Some(&idb), None, 0).unwrap().into_iter().map(|e| e.kind).collect();
    assert!(a_kinds.contains(&"clipboard_sent".to_string()) && a_kinds.contains(&"paired".to_string()), "{a_kinds:?}");
    let n = b.hub.clear_activity(Some(&ida)).unwrap();
    assert!(n >= 4);
    assert!(b.hub.list_activity(Some(&ida), None, 0).unwrap().is_empty(), "cleared");
    a.print_log();
    b.print_log();
    a.hub.shutdown().await;
    b.hub.shutdown().await;
}

/// Matches `media_changed` of one source.
fn media_of(src: &str) -> impl Fn(&HubEvent) -> Option<MediaState> + '_ {
    move |e| match e {
        HubEvent::MediaChanged(m) if m.source == src => Some(m.clone()),
        _ => None,
    }
}
