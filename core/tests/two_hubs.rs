//! Two cores in one process, local-network-only, on this machine.
//!
//! Pairs them both ways (code, A initiates; token, B initiates), checks hello, capabilities,
//! status and its 30-second rate limit, ping, the tie-break (one session per side), capability
//! switches, a restart with automatic reconnect, unpairing with `pair.revoke` in both
//! directions, and refusals (pairing closed, declined).
//!
//! The hubs use a private mDNS service name so real devices on the network never see them, and
//! each is told the other's addresses through `add_nearby_hint` (the Android entry point), so
//! the test does not depend on multicast working on the machine.

use std::{
    future::Future,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axihub_core::*;
use tokio::sync::broadcast;

struct TestStatus(Mutex<LocalStatus>);

impl StatusProvider for TestStatus {
    fn current_status(&self) -> LocalStatus {
        self.0.lock().unwrap().clone()
    }
}

fn temp_dir(tag: &str) -> String {
    let d = std::env::temp_dir().join(format!("axihub-it-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d.display().to_string()
}

async fn start(dir: &str, name: &str, service: &str, status: Arc<TestStatus>) -> Hub {
    let mut cfg = HubConfig::new(dir, DeviceType::Desktop);
    cfg.default_device_name = name.into();
    cfg.log_level = LogLevel::Debug;
    cfg.model = format!("{name} model");
    let opts = StartOptions {
        secret_store: Some(Arc::new(PlainFileSecretStore::new(dir))),
        status_provider: Some(status),
        settings: Some(SettingsPatch { local_network_only: Some(true), ..Default::default() }),
        mdns_service: Some(service.into()),
        ..Default::default()
    };
    Hub::start(cfg, opts).await.expect("hub starts")
}

/// Tells `to` where `about` is: its advertised addresses plus loopback on its port.
fn hint(to: &Hub, about: &Hub) {
    let me = about.get_self();
    let mut addrs = about.local_addrs();
    if let Some(port) = addrs.first().and_then(|a| a.rsplit(':').next()).map(str::to_string) {
        addrs.push(format!("127.0.0.1:{port}"));
    }
    let ud = format!("axihub/0;t={};n={}", me.device_type.as_str(), me.name);
    to.add_nearby_hint(&me.id, &ud, &addrs).expect("hint accepted");
}

async fn wait_for<F: Fn() -> bool>(what: &str, limit: Duration, f: F) {
    let end = Instant::now() + limit;
    while !f() {
        assert!(Instant::now() < end, "timed out after {limit:?} waiting for: {what}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Waits for a pairing event matching `pred` on a subscription.
async fn next_pairing(
    rx: &mut broadcast::Receiver<HubEvent>,
    limit: Duration,
    pred: impl Fn(&PairingSession) -> bool,
) -> PairingSession {
    let fut = async {
        loop {
            match rx.recv().await {
                Ok(HubEvent::PairingChanged(s)) if pred(&s) => return s,
                Ok(_) => {}
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(e) => panic!("event stream ended: {e}"),
            }
        }
    };
    timeout(limit, fut, "pairing event").await
}

async fn timeout<T>(limit: Duration, f: impl Future<Output = T>, what: &str) -> T {
    tokio::time::timeout(limit, f).await.unwrap_or_else(|_| panic!("timed out waiting for {what}"))
}

fn device(hub: &Hub, id: &str) -> Option<PairedDevice> {
    hub.list_paired().into_iter().find(|d| d.id == id)
}

fn online(hub: &Hub, id: &str) -> bool {
    device(hub, id).is_some_and(|d| d.state == ConnectionState::Online)
}

const T: Duration = Duration::from_secs(30);

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_hubs_pair_connect_restart_and_unpair() {
    let service = format!("axihubtest{}", std::process::id() % 100_000);
    let (dir_a, dir_b) = (temp_dir("a"), temp_dir("b"));
    let status_a = Arc::new(TestStatus(Mutex::new(LocalStatus {
        battery_percent: Some(55),
        charging: Some(true),
        network: Some(NetworkKind::Wifi),
        wifi_name: Some("Home network".into()),
    })));
    let status_b = Arc::new(TestStatus(Mutex::new(LocalStatus {
        battery_percent: None,
        charging: None,
        network: Some(NetworkKind::Ethernet),
        wifi_name: None,
    })));

    let mut a = start(&dir_a, "Hub A", &service, status_a.clone()).await;
    let b = start(&dir_b, "Hub B", &service, status_b.clone()).await;
    let (ida, idb) = (a.get_self().id, b.get_self().id);
    assert!(a.get_settings().local_network_only);
    hint(&a, &b);
    hint(&b, &a);
    assert!(a.list_nearby().iter().any(|d| d.id == idb && d.name == "Hub B" && !d.paired));

    // ---- 1. Pairing by code, A initiates ----
    let mut ev_a = a.subscribe();
    let mut ev_b = b.subscribe();
    assert!(!b.get_pairing_open());
    b.set_pairing_open(true);
    assert!(b.get_pairing_open());
    let sa = a.pair_with_nearby(&idb).await.expect("pairing starts");
    assert_eq!(sa.stage, PairingStage::Connecting);
    assert_eq!(sa.direction, PairingDirection::Outgoing);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    assert!(sa.expires_at > now + 85_000 && sa.expires_at <= now + 91_000, "expires_at is 90 s ahead");
    let in_b = next_pairing(&mut ev_b, T, |s| {
        s.direction == PairingDirection::Incoming && s.stage == PairingStage::AwaitingConfirmation
    })
    .await;
    let out_a = next_pairing(&mut ev_a, T, |s| s.session_id == sa.session_id && s.stage == PairingStage::AwaitingConfirmation).await;
    assert_eq!(in_b.peer.id, ida);
    assert_eq!(in_b.peer.name, "Hub A");
    assert_eq!(out_a.peer.name, "Hub B");
    let code = out_a.code.clone().expect("code shown");
    assert_eq!(in_b.code.as_deref(), Some(code.as_str()), "both sides show the same code");
    assert_eq!(code.len(), 7);
    assert!(b.list_pairing_sessions().iter().any(|s| s.session_id == in_b.session_id), "B lists the open session");
    assert!(a.list_pairing_sessions().iter().any(|s| s.session_id == sa.session_id));
    a.confirm_pairing(&sa.session_id, true).unwrap();
    next_pairing(&mut ev_a, T, |s| s.session_id == sa.session_id && s.stage == PairingStage::WaitingForPeer).await;
    b.confirm_pairing(&in_b.session_id, true).unwrap();
    next_pairing(&mut ev_a, T, |s| s.session_id == sa.session_id && s.stage == PairingStage::Paired).await;
    next_pairing(&mut ev_b, T, |s| s.session_id == in_b.session_id && s.stage == PairingStage::Paired).await;
    assert!(device(&a, &idb).is_some() && device(&b, &ida).is_some());
    assert!(a.confirm_pairing(&sa.session_id, true).is_err(), "a finished session takes no answer");
    assert!(a.cancel_pairing(&sa.session_id).is_err(), "a finished session cannot be cancelled");
    assert!(a.list_pairing_sessions().is_empty() && b.list_pairing_sessions().is_empty());

    // ---- 2. Automatic connection, hello, one session per side ----
    wait_for("both online", T, || online(&a, &idb) && online(&b, &ida)).await;
    tokio::time::sleep(Duration::from_secs(3)).await; // let any duplicate connection settle
    assert_eq!(a.session_count(&idb), 1, "tie-break leaves one session on A");
    assert_eq!(b.session_count(&ida), 1, "tie-break leaves one session on B");
    let b_on_a = device(&a, &idb).unwrap();
    assert_eq!(b_on_a.platform, Some(Platform::current()));
    assert_eq!(b_on_a.model.as_deref(), Some("Hub B model"), "the model travels in the hello");
    assert_eq!(a.get_self().model.as_deref(), Some("Hub A model"));
    assert!(b_on_a.capabilities.iter().any(|c| c.id == "status" && c.has_role(CapabilityRole::Source)));
    assert_eq!(b_on_a.path, Some(PathKind::Direct));
    assert!(b_on_a.rtt_ms.is_some() && b_on_a.last_seen.is_some());
    let b_near = a.list_nearby().into_iter().find(|d| d.id == idb).expect("B is nearby");
    assert!(b_near.paired, "a paired device on the LAN is listed nearby with paired=true");
    assert_eq!(b_near.platform, Some(Platform::current()), "platform known after the hello");
    let me = a.get_self();
    assert!(me.capabilities.iter().any(|c| c.id == "status"));
    assert_eq!(me.status.as_ref().and_then(|s| s.battery_percent), Some(55), "own status in SelfInfo");

    // ---- 3. Status ----
    wait_for("B sees A's status", T, || {
        device(&b, &ida).and_then(|d| d.status).is_some_and(|s| {
            s.battery_percent == Some(55) && s.charging == Some(true) && s.wifi_name.as_deref() == Some("Home network")
        })
    })
    .await;
    wait_for("A sees B's status", T, || {
        device(&a, &idb).and_then(|d| d.status).is_some_and(|s| s.battery_percent.is_none() && s.network == Some(NetworkKind::Ethernet))
    })
    .await;
    status_a.0.lock().unwrap().battery_percent = Some(54);
    a.status_changed();
    // Sent at most once every 30 s, so this can take up to 30 s.
    wait_for("B sees A's new battery level", Duration::from_secs(45), || {
        device(&b, &ida).and_then(|d| d.status).is_some_and(|s| s.battery_percent == Some(54))
    })
    .await;

    // ---- 4. Ping and capability switches ----
    let p = a.ping(&idb).await.expect("ping");
    assert!(p.rtt_ms >= 0.0 && p.rtt_ms < 5000.0);
    b.set_capability_enabled(&ida, "status", false).unwrap();
    let a_on_b = device(&b, &ida).unwrap();
    assert_eq!(a_on_b.disabled_capabilities, vec!["status".to_string()]);
    assert!(a_on_b.status.is_none(), "a switched-off capability's data is dropped");
    b.set_capability_enabled(&ida, "status", true).unwrap();
    assert!(device(&b, &ida).unwrap().disabled_capabilities.is_empty());
    assert!(b.set_capability_enabled(&"0".repeat(64), "status", false).is_err());

    // ---- 5. Unpair from B: A receives pair.revoke ----
    b.unpair(&ida).await.expect("unpair");
    assert!(device(&b, &ida).is_none());
    wait_for("A removed B after pair.revoke", T, || device(&a, &idb).is_none()).await;
    assert!(a.list_nearby().iter().any(|d| d.id == idb && !d.paired));

    // ---- 6. Pairing by token, B initiates ----
    let offer = a.create_pairing_offer().expect("offer");
    assert!(offer.token.starts_with("axihub0:"));
    let sb = b.accept_pairing_token(&offer.token).await.expect("token accepted");
    assert_eq!(sb.method, PairingMethod::Token);
    let in_a = next_pairing(&mut ev_a, T, |s| {
        s.direction == PairingDirection::Incoming && s.method == PairingMethod::Token && s.stage == PairingStage::AwaitingConfirmation
    })
    .await;
    assert_eq!(in_a.peer.id, idb);
    assert!(in_a.code.is_none());
    a.confirm_pairing(&in_a.session_id, true).unwrap();
    next_pairing(&mut ev_b, T, |s| s.session_id == sb.session_id && s.stage == PairingStage::Paired).await;
    wait_for("both paired and online again", T, || online(&a, &idb) && online(&b, &ida)).await;
    // The token is single use.
    let reuse = b.accept_pairing_token(&offer.token).await.expect("starts");
    let end = next_pairing(&mut ev_b, T, |s| s.session_id == reuse.session_id && s.stage.is_final()).await;
    assert_eq!(end.stage, PairingStage::Failed, "a used token is refused: {:?}", end.error);

    // ---- 7. Restart A: they reconnect by themselves ----
    a.shutdown().await;
    assert!(a.ping(&idb).await.is_err());
    wait_for("B sees A offline", T, || !online(&b, &ida)).await;
    a = start(&dir_a, "ignored on restart", &service, status_a.clone()).await;
    assert_eq!(a.get_self().id, ida, "same identity after restart");
    assert_eq!(a.get_self().name, "Hub A", "stored name wins over the default");
    hint(&a, &b);
    hint(&b, &a);
    wait_for("reconnected after restart", T, || online(&a, &idb) && online(&b, &ida)).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(a.session_count(&idb), 1);
    assert_eq!(b.session_count(&ida), 1);
    a.ping(&idb).await.expect("ping after restart");
    b.ping(&ida).await.expect("ping the other way");

    // ---- 8. Renaming reaches the other device ----
    a.update_settings(SettingsPatch { device_name: Some("Hub A renamed".into()), ..Default::default() }).await.unwrap();
    wait_for("B sees the new name", T, || device(&b, &ida).is_some_and(|d| d.name == "Hub A renamed")).await;
    assert!(a.update_settings(SettingsPatch { device_name: Some("  ".into()), ..Default::default() }).await.is_err());

    // ---- 9. Unpair from A: B receives pair.revoke ----
    a.unpair(&idb).await.expect("unpair");
    wait_for("B removed A after pair.revoke", T, || device(&b, &ida).is_none()).await;

    // ---- 10. Refusals ----
    let mut ev_a = a.subscribe();
    b.set_pairing_open(false);
    let s = a.pair_with_nearby(&idb).await.expect("starts");
    let end = next_pairing(&mut ev_a, T, |x| x.session_id == s.session_id && x.stage.is_final()).await;
    assert_eq!(end.stage, PairingStage::Failed);
    assert!(end.error.unwrap_or_default().contains("not accepting"));

    let mut ev_b = b.subscribe();
    b.set_pairing_open(true);
    tokio::time::sleep(Duration::from_secs(1)).await;
    let s = a.pair_with_nearby(&idb).await.expect("starts");
    let in_b = next_pairing(&mut ev_b, T, |x| x.direction == PairingDirection::Incoming && x.stage == PairingStage::AwaitingConfirmation).await;
    b.confirm_pairing(&in_b.session_id, false).unwrap();
    let end = next_pairing(&mut ev_a, T, |x| x.session_id == s.session_id && x.stage.is_final()).await;
    assert_eq!(end.stage, PairingStage::Declined);
    assert!(device(&a, &idb).is_none() && device(&b, &ida).is_none());

    // ---- 11. Cancelling, from either side ----
    tokio::time::sleep(Duration::from_millis(3500)).await; // B's per-key rate limit
    let s = a.pair_with_nearby(&idb).await.expect("starts");
    let in_b = next_pairing(&mut ev_b, T, |x| x.direction == PairingDirection::Incoming && x.stage == PairingStage::AwaitingConfirmation).await;
    a.cancel_pairing(&s.session_id).unwrap();
    let end = next_pairing(&mut ev_a, T, |x| x.session_id == s.session_id && x.stage.is_final()).await;
    assert_eq!(end.stage, PairingStage::Cancelled);
    let end_b = next_pairing(&mut ev_b, T, |x| x.session_id == in_b.session_id && x.stage.is_final()).await;
    assert_eq!(end_b.stage, PairingStage::Failed, "the answering side sees the session end: {:?}", end_b.error);

    tokio::time::sleep(Duration::from_millis(3500)).await;
    let s = a.pair_with_nearby(&idb).await.expect("starts");
    let in_b = next_pairing(&mut ev_b, T, |x| x.direction == PairingDirection::Incoming && x.stage == PairingStage::AwaitingConfirmation).await;
    b.cancel_pairing(&in_b.session_id).unwrap();
    let end_b = next_pairing(&mut ev_b, T, |x| x.session_id == in_b.session_id && x.stage.is_final()).await;
    assert_eq!(end_b.stage, PairingStage::Cancelled);
    let end = next_pairing(&mut ev_a, T, |x| x.session_id == s.session_id && x.stage.is_final()).await;
    assert_eq!(end.stage, PairingStage::Declined);
    assert_eq!(end.error.as_deref(), Some("cancelled on the other device"));
    assert!(device(&a, &idb).is_none() && device(&b, &ida).is_none());

    // ---- logs ----
    assert!(!a.recent_logs(0).is_empty());
    assert_eq!(a.recent_logs(3).len(), 3);
    let path = a.export_logs().expect("export");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("unpaired"), "the export holds this run's log");

    if std::env::var_os("AXIHUB_TEST_LOG").is_some() {
        for (tag, hub) in [("A", &a), ("B", &b)] {
            for e in hub.recent_logs(2000) {
                println!("{tag} {}", format_log_line(&e));
            }
        }
    }
    a.shutdown().await;
    b.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir_a);
    let _ = std::fs::remove_dir_all(&dir_b);
}
