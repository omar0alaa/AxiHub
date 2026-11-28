//! Local discovery and liveness, with several cores in one process on this machine.
//!
//! These tests use real mDNS (no `add_nearby_hint`), each with a private service name so real
//! devices never list the test hubs. They need multicast to work on one LAN interface of the
//! machine, as the desktop app does.
//!
//! - Rapid `network_changed()` calls do not rebuild discovery when nothing changed, and the
//!   hub stays discoverable: a hub started afterwards finds it.
//! - Many concurrent forced rebuilds (`restart_discovery`) are serialised, and the hub still
//!   announces itself afterwards.
//! - Six hubs on one network all find each other, and every one of them keeps announcing
//!   itself (the announcement floor).
//! - The self-check notices a discoverer that sends nothing and rebuilds it.
//! - A paired device that disappears without closing its connection is shown offline within
//!   about ten seconds.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use axihub_core::*;

fn temp_dir(tag: &str) -> String {
    let d = std::env::temp_dir().join(format!("axihub-disc-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d.display().to_string()
}

fn service(tag: &str) -> String {
    format!("axihubt{tag}{}", std::process::id() % 100_000)
}

async fn start_with(dir: &str, name: &str, service: &str, self_check: Option<SelfCheck>) -> Hub {
    let mut cfg = HubConfig::new(dir, DeviceType::Desktop);
    cfg.default_device_name = name.into();
    cfg.log_level = LogLevel::Debug;
    let opts = StartOptions {
        secret_store: Some(Arc::new(PlainFileSecretStore::new(dir))),
        status_provider: Some(Arc::new(NoStatusProvider)),
        settings: Some(SettingsPatch { local_network_only: Some(true), ..Default::default() }),
        mdns_service: Some(service.into()),
        self_check,
        timing: None,
    };
    Hub::start(cfg, opts).await.expect("hub starts")
}

async fn start(tag: &str, service: &str) -> (Hub, String) {
    let dir = temp_dir(tag);
    (start_with(&dir, &format!("Hub {tag}"), service, None).await, dir)
}

fn lists(hub: &Hub, id: &str) -> bool {
    hub.list_nearby().iter().any(|d| d.id == id)
}

async fn wait_for<F: Fn() -> bool>(what: &str, limit: Duration, f: F) -> Duration {
    let t0 = Instant::now();
    while !f() {
        assert!(t0.elapsed() < limit, "timed out after {limit:?} waiting for: {what}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    t0.elapsed()
}

fn sent(hub: &Hub) -> (u64, u64) {
    let s = hub.discovery_status().expect("discovery runs").stats;
    (s.queries_sent, s.responses_sent)
}

fn dump_logs(tag: &str, hub: &Hub) {
    if std::env::var_os("AXIHUB_TEST_LOG").is_some() {
        for e in hub.recent_logs(0) {
            println!("{tag} {}", format_log_line(&e));
        }
    }
}

async fn stop_all(hubs: &[&Hub], dirs: &[&str]) {
    for h in hubs {
        h.shutdown().await;
    }
    for d in dirs {
        let _ = std::fs::remove_dir_all(d);
    }
}

const FIND: Duration = Duration::from_secs(20);

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn rebuilds_and_network_changes_keep_a_hub_discoverable() {
    let svc = service("r");
    let (a, dir_a) = start("ra", &svc).await;
    let (b, dir_b) = start("rb", &svc).await;
    let (ida, idb) = (a.get_self().id, b.get_self().id);
    wait_for("A and B find each other over mDNS", FIND, || lists(&a, &idb) && lists(&b, &ida)).await;
    assert_eq!(a.discovery_status().unwrap().generation, 1);

    // The Android app reports network changes; a burst of them with nothing changed must not
    // rebuild discovery, and must not stop it.
    for _ in 0..10 {
        a.network_changed().await;
    }
    let mut burst = tokio::task::JoinSet::new();
    for _ in 0..10 {
        let a = a.clone();
        burst.spawn(async move { a.network_changed().await });
    }
    while burst.join_next().await.is_some() {}
    let st = a.discovery_status().unwrap();
    assert_eq!(st.generation, 1, "no rebuild when the interfaces did not change: {}", st.reason);

    // A hub that starts now has never heard of A: it can only list A if A still announces.
    let (c, dir_c) = start("rc", &svc).await;
    let t = wait_for("C finds A after the network changes", FIND, || lists(&c, &ida)).await;
    println!("C found A {:.1} s after starting", t.as_secs_f64());

    // Forced rebuilds, many at once: they are serialised and A keeps announcing.
    let before = a.discovery_status().unwrap().generation;
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..8 {
        let a = a.clone();
        set.spawn(async move { a.restart_discovery().await });
    }
    while let Some(r) = set.join_next().await {
        r.unwrap().expect("restart_discovery");
    }
    let st = a.discovery_status().unwrap();
    assert_eq!(st.generation, before + 8, "every rebuild ran, one after the other");
    let (q0, r0) = sent(&a);
    let (d, dir_d) = start("rd", &svc).await;
    let t = wait_for("D finds A after the rebuilds", FIND, || lists(&d, &ida)).await;
    println!("D found A {:.1} s after starting", t.as_secs_f64());
    tokio::time::sleep(Duration::from_secs(3)).await;
    let (q1, r1) = sent(&a);
    assert!(q1 + r1 > q0 + r0, "A's newest discoverer sends ({q0}+{r0} -> {q1}+{r1})");
    assert!(a.recent_logs(0).iter().any(|e| e.message.contains("unchanged, discovery kept")));

    // A rebuild gives the entries known only from mDNS a deadline (`REBUILD_GRACE`, 20 s) that the
    // new instance's sightings must clear: after one more rebuild and more than that time, every
    // device that is still announcing is still listed.
    a.restart_discovery().await.expect("restart_discovery");
    tokio::time::sleep(Duration::from_secs(23)).await;
    let (idc, idd) = (c.get_self().id, d.get_self().id);
    assert!(lists(&a, &idb) && lists(&a, &idc) && lists(&a, &idd), "A lost devices that kept announcing: {:?}", a.list_nearby());

    for (tag, h) in [("A", &a), ("B", &b), ("C", &c), ("D", &d)] {
        dump_logs(tag, h);
    }
    stop_all(&[&a, &b, &c, &d], &[&dir_a, &dir_b, &dir_c, &dir_d]).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn six_hubs_find_each_other_and_all_keep_announcing() {
    let svc = service("s");
    let mut hubs = vec![];
    let mut dirs = vec![];
    for i in 0..6 {
        let (h, d) = start(&format!("s{i}"), &svc).await;
        hubs.push(h);
        dirs.push(d);
    }
    let ids: Vec<String> = hubs.iter().map(|h| h.get_self().id).collect();
    let t = wait_for("every hub lists the other five", Duration::from_secs(30), || {
        hubs.iter().all(|h| ids.iter().filter(|id| lists(h, id)).count() == 5)
    })
    .await;
    println!("all six hubs listed each other after {:.1} s", t.as_secs_f64());

    // Over 15 s, every hub must announce itself repeatedly, however the swarm's rate limit
    // falls. Without the announcement floor a hub can stay quiet for many rounds.
    let before: Vec<u64> = hubs.iter().map(|h| sent(h).1).collect();
    tokio::time::sleep(Duration::from_secs(15)).await;
    for (i, h) in hubs.iter().enumerate() {
        let s = h.discovery_status().unwrap().stats;
        println!(
            "hub {i}: answers {} (+{}), forced {}, held back {}, queries sent {}, heard back {}",
            s.responses_sent,
            s.responses_sent - before[i],
            s.forced_responses,
            s.suppressed_responses,
            s.queries_sent,
            s.own_responses_heard
        );
        assert!(s.responses_sent - before[i] >= 4, "hub {i} announced itself only {} times in 15 s", s.responses_sent - before[i]);
        assert_eq!(s.send_failures, 0, "hub {i}: {:?}", s.last_error);
    }
    let refs: Vec<&Hub> = hubs.iter().collect();
    let drefs: Vec<&str> = dirs.iter().map(|d| d.as_str()).collect();
    stop_all(&refs, &drefs).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn self_check_rebuilds_a_silent_discoverer() {
    let svc = service("q");
    let fast = SelfCheck { every: Duration::from_millis(500), silent_limit: Duration::from_secs(3) };
    let dir_a = temp_dir("qa");
    let a = start_with(&dir_a, "Hub QA", &svc, Some(fast)).await;
    let (b, dir_b) = start("qb", &svc).await;
    let ida = a.get_self().id;
    wait_for("B finds A", FIND, || lists(&b, &ida)).await;

    a.mute_discovery_for_test(true);
    let t = wait_for("the self-check rebuilds A's discovery", Duration::from_secs(20), || {
        a.discovery_status().is_some_and(|s| s.generation >= 2)
    })
    .await;
    println!("rebuilt {:.1} s after A went silent", t.as_secs_f64());
    let st = a.discovery_status().unwrap();
    assert!(st.reason.starts_with("self-check: nothing sent"), "{}", st.reason);
    assert!(a.recent_logs(0).iter().any(|e| e.level == LogLevel::Warn && e.message.contains("self-check")));

    // The new discoverer works: a newcomer finds A.
    let (c, dir_c) = start("qc", &svc).await;
    wait_for("C finds A after the rebuild", FIND, || lists(&c, &ida)).await;
    assert_eq!(a.discovery_status().unwrap().generation, st.generation, "no further rebuilds once it sends");

    for (tag, h) in [("A", &a), ("B", &b), ("C", &c)] {
        dump_logs(tag, h);
    }
    stop_all(&[&a, &b, &c], &[&dir_a, &dir_b, &dir_c]).await;
}

/// Runs a future on another runtime and waits for it.
async fn on<T: Send + 'static>(rt: &tokio::runtime::Runtime, f: impl Future<Output = T> + Send + 'static) -> T {
    rt.spawn(f).await.expect("task on the other runtime")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_vanished_peer_is_shown_offline_within_seconds() {
    let svc = service("l");
    let (a, dir_a) = start("la", &svc).await;
    // B runs on its own runtime so it can be killed without closing anything.
    let rt_b = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let dir_b = temp_dir("lb");
    let b = {
        let dir_b = dir_b.clone();
        let svc = svc.clone();
        on(&rt_b, async move { start_with(&dir_b, "Hub LB", &svc, None).await }).await
    };
    let (ida, idb) = (a.get_self().id, b.get_self().id);
    wait_for("A and B find each other", FIND, || lists(&a, &idb) && lists(&b, &ida)).await;

    // Pair by token (B uses A's offer), as in the two-hub test.
    let mut ev_a = a.subscribe();
    let offer = a.create_pairing_offer().unwrap();
    let b2 = b.clone();
    on(&rt_b, async move { b2.accept_pairing_token(&offer.token).await.expect("token accepted") }).await;
    let incoming = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if let Ok(HubEvent::PairingChanged(s)) = ev_a.recv().await
                && s.direction == PairingDirection::Incoming
                && s.stage == PairingStage::AwaitingConfirmation
            {
                return s;
            }
        }
    })
    .await
    .expect("A is asked to confirm");
    a.confirm_pairing(&incoming.session_id, true).unwrap();
    let online = |h: &Hub, id: &str| h.list_paired().iter().any(|d| d.id == id && d.state == ConnectionState::Online);
    wait_for("A and B online", Duration::from_secs(30), || online(&a, &idb) && online(&b, &ida)).await;
    // Quiet for a while: a live but idle session must stay online.
    tokio::time::sleep(Duration::from_secs(15)).await;
    assert!(online(&a, &idb), "an idle but reachable device stays online");

    // While B is online and announcing, A knows its addresses.
    let addrs_of_b = |h: &Hub| h.list_paired().into_iter().find(|d| d.id == idb).map(|d| d.addresses).unwrap_or_default();
    assert!(!addrs_of_b(&a).is_empty(), "an online, announcing device has addresses");
    let mut ev_a = a.subscribe();

    // Kill B: its tasks stop and its sockets close without any goodbye.
    let killed = Instant::now();
    rt_b.shutdown_background();
    let t = wait_for("A shows B offline", Duration::from_secs(25), || {
        a.list_paired().iter().any(|d| d.id == idb && d.state == ConnectionState::Offline)
    })
    .await;
    println!("A showed B offline {:.1} s after B vanished", t.as_secs_f64());
    assert!(t < Duration::from_secs(13), "offline after {t:?}");
    // It stays offline (background redials are not shown as connecting).
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(a.list_paired().iter().any(|d| d.id == idb && d.state == ConnectionState::Offline));

    // Genuine disappearance is still detected: B leaves the nearby list 10 to 16 s after its
    // last answer (swarm-discovery's 10 s of silence, its 0.9 s clean-up tick, the 5 s grace).
    wait_for("B leaves A's nearby list", Duration::from_secs(30), || !lists(&a, &idb)).await;
    let gone_after = killed.elapsed();
    println!("B left A's nearby list {:.1} s after it vanished", gone_after.as_secs_f64());
    assert!(gone_after >= Duration::from_secs(9) && gone_after < Duration::from_secs(22), "left the list after {gone_after:?}");
    // With no connection and no discovery entry, the addresses are unknown: empty, reported.
    assert!(addrs_of_b(&a).is_empty(), "{:?}", addrs_of_b(&a));
    let mut last_addresses = None;
    let _ = tokio::time::timeout(Duration::from_secs(6), async {
        loop {
            match ev_a.recv().await {
                Ok(HubEvent::PairedChanged(l)) => last_addresses = l.iter().find(|d| d.id == idb).map(|d| d.addresses.clone()),
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => break,
            }
        }
    })
    .await;
    assert_eq!(last_addresses, Some(vec![]), "the last paired_changed carried no addresses for B");
    dump_logs("A", &a);
    a.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir_a);
    let _ = std::fs::remove_dir_all(&dir_b);
}

/// Counts `nearby_changed` events of one hub.
fn watch_nearby(hub: &Hub) -> Arc<std::sync::atomic::AtomicUsize> {
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (n, mut rx) = (count.clone(), hub.subscribe());
    tokio::spawn(async move {
        while let Ok(ev) = rx.recv().await {
            if matches!(ev, HubEvent::NearbyChanged(_)) {
                n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        }
    });
    count
}

/// Three hubs on one network, left alone: once they list each other, the lists must not change,
/// `nearby_changed` must not fire, and the log must not announce anybody as newly nearby again.
/// Run first as it is, then with a third of the received answers dropped (what lossy Wi-Fi
/// multicast does; before the fix, swarm-discovery then expired each peer every few seconds, and
/// every re-sighting was logged and acted on as news).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nearby_list_is_stable() {
    let svc = service("n");
    let mut hubs = vec![];
    let mut dirs = vec![];
    for i in 0..3 {
        let (h, d) = start(&format!("n{i}"), &svc).await;
        hubs.push(h);
        dirs.push(d);
    }
    let ids: Vec<String> = hubs.iter().map(|h| h.get_self().id).collect();
    let settled = |h: &Hub, mine: &str| ids.iter().filter(|id| id.as_str() != mine).all(|id| lists(h, id));
    wait_for("every hub lists the other two", Duration::from_secs(30), || {
        hubs.iter().zip(&ids).all(|(h, id)| settled(h, id))
    })
    .await;
    let events: Vec<_> = hubs.iter().map(watch_nearby).collect();
    let lists_before: Vec<Vec<NearbyDevice>> = hubs.iter().map(|h| h.list_nearby()).collect();
    let news = |h: &Hub| {
        h.recent_logs(0).iter().filter(|e| e.message.starts_with("[nearby]") && e.level >= LogLevel::Info).count()
    };
    let again = |h: &Hub| h.recent_logs(0).iter().filter(|e| e.message.contains("answered again")).count();

    for (phase, loss, secs) in [("lossless", 0u8, 25u64), ("33% of answers lost", 33, 40)] {
        for h in &hubs {
            h.set_discovery_loss_for_test(loss);
        }
        let expiries: Vec<u64> = hubs.iter().map(|h| h.discovery_status().unwrap().expiries).collect();
        let (lines, agains): (Vec<usize>, Vec<usize>) = hubs.iter().map(|h| (news(h), again(h))).unzip();
        let nearby_events: Vec<usize> = events.iter().map(|e| e.load(std::sync::atomic::Ordering::SeqCst)).collect();
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(secs) {
            tokio::time::sleep(Duration::from_millis(250)).await;
            for (h, id) in hubs.iter().zip(&ids) {
                assert!(settled(h, id), "{phase}: a device dropped out of a nearby list after {:.1} s", t0.elapsed().as_secs_f64());
            }
        }
        for (i, h) in hubs.iter().enumerate() {
            let st = h.discovery_status().unwrap();
            let (expired, ev) = (st.expiries - expiries[i], events[i].load(std::sync::atomic::Ordering::SeqCst) - nearby_events[i]);
            println!(
                "{phase}, hub {i}: {expired} peer expiries, {} re-sightings inside the grace period, {ev} nearby_changed events,                  {} [nearby] info lines in {secs} s (swarm {})",
                again(h) - agains[i],
                news(h) - lines[i],
                st.stats.swarm_size
            );
            assert_eq!(h.list_nearby(), lists_before[i], "{phase}, hub {i}: the list changed");
            assert_eq!(ev, 0, "{phase}, hub {i}: nearby_changed fired although nothing changed");
            assert_eq!(news(h) - lines[i], 0, "{phase}, hub {i}: the log announced a device that was already listed");
        }
    }
    for (i, h) in hubs.iter().enumerate() {
        dump_logs(&format!("n{i}"), h);
    }
    let refs: Vec<&Hub> = hubs.iter().collect();
    let drefs: Vec<&str> = dirs.iter().map(|d| d.as_str()).collect();
    stop_all(&refs, &drefs).await;
}
