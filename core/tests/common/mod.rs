//! Helpers for in-process hub tests: start hubs local-network-only with a private mDNS service,
//! tell them where each other is, pair them by code, and record their events.

#![allow(dead_code)]

use std::{
    future::Future,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axihub_core::*;
use tokio::sync::broadcast;

pub const T: Duration = Duration::from_secs(30);

pub fn temp_dir(tag: &str) -> String {
    let d = std::env::temp_dir().join(format!("axihub-it-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d.display().to_string()
}

pub fn service(tag: &str) -> String {
    format!("axihub{tag}{}", std::process::id() % 100_000)
}

/// A hub and everything it emitted since it started.
pub struct TestHub {
    pub hub: Hub,
    pub dir: String,
    pub events: Arc<Mutex<Vec<HubEvent>>>,
    pub name: String,
    pub service: String,
    pub notification_source: bool,
}

impl TestHub {
    pub async fn start(dir: &str, name: &str, service: &str, notification_source: bool) -> TestHub {
        let mut cfg = HubConfig::new(dir, DeviceType::Desktop);
        cfg.default_device_name = name.into();
        cfg.log_level = LogLevel::Debug;
        cfg.notification_source = notification_source;
        let opts = StartOptions {
            secret_store: Some(Arc::new(PlainFileSecretStore::new(dir))),
            status_provider: Some(Arc::new(NoStatusProvider)),
            settings: Some(SettingsPatch { local_network_only: Some(true), ..Default::default() }),
            mdns_service: Some(service.into()),
            ..Default::default()
        };
        let hub = Hub::start(cfg, opts).await.expect("hub starts");
        let events = Arc::new(Mutex::new(vec![]));
        let mut rx = hub.subscribe();
        let ev2 = events.clone();
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(HubEvent::Log(_)) => {}
                    Ok(e) => ev2.lock().unwrap().push(e),
                    Err(broadcast::error::RecvError::Lagged(n)) => eprintln!("test subscriber lagged by {n} events"),
                    Err(_) => return,
                }
            }
        });
        TestHub {
            hub,
            dir: dir.into(),
            events,
            name: name.into(),
            service: service.into(),
            notification_source,
        }
    }

    /// Restarts on the same data directory (same identity, paired list and history).
    pub async fn restart(&mut self) {
        self.hub.shutdown().await;
        *self = TestHub::start(&self.dir.clone(), &self.name.clone(), &self.service.clone(), self.notification_source).await;
    }

    pub fn id(&self) -> String {
        self.hub.get_self().id
    }

    pub fn clear_events(&self) {
        self.events.lock().unwrap().clear();
    }

    /// Events matching `f` so far.
    pub fn matching<R>(&self, f: impl Fn(&HubEvent) -> Option<R>) -> Vec<R> {
        self.events.lock().unwrap().iter().filter_map(f).collect()
    }

    /// Waits for an event matching `f` (already received ones count) and returns its value.
    pub async fn wait_event<R>(&self, what: &str, limit: Duration, f: impl Fn(&HubEvent) -> Option<R>) -> R {
        let end = Instant::now() + limit;
        loop {
            if let Some(r) = self.events.lock().unwrap().iter().find_map(&f) {
                return r;
            }
            assert!(Instant::now() < end, "{}: timed out after {limit:?} waiting for: {what}", self.name);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    pub fn device(&self, id: &str) -> Option<PairedDevice> {
        self.hub.list_paired().into_iter().find(|d| d.id == id)
    }

    pub fn online(&self, id: &str) -> bool {
        self.device(id).is_some_and(|d| d.state == ConnectionState::Online)
    }

    pub fn print_log(&self) {
        if std::env::var_os("AXIHUB_TEST_LOG").is_some() {
            for e in self.hub.recent_logs(3000) {
                println!("{} {}", self.name, format_log_line(&e));
            }
        }
    }
}

/// Tells `to` where `about` is: its advertised addresses plus loopback on its port.
pub fn hint(to: &Hub, about: &Hub) {
    let me = about.get_self();
    let mut addrs = about.local_addrs();
    if let Some(port) = addrs.first().and_then(|a| a.rsplit(':').next()).map(str::to_string) {
        addrs.push(format!("127.0.0.1:{port}"));
    }
    let ud = format!("axihub/0;t={};n={}", me.device_type.as_str(), me.name);
    to.add_nearby_hint(&me.id, &ud, &addrs).expect("hint accepted");
}

pub async fn wait_for<F: Fn() -> bool>(what: &str, limit: Duration, f: F) {
    let end = Instant::now() + limit;
    while !f() {
        assert!(Instant::now() < end, "timed out after {limit:?} waiting for: {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

pub async fn timeout<T>(limit: Duration, f: impl Future<Output = T>, what: &str) -> T {
    tokio::time::timeout(limit, f).await.unwrap_or_else(|_| panic!("timed out waiting for {what}"))
}

/// Pairs `a` and `b` by confirmation code (a initiates) and waits until both are online.
pub async fn pair(a: &TestHub, b: &TestHub) {
    hint(&a.hub, &b.hub);
    hint(&b.hub, &a.hub);
    let (ida, idb) = (a.id(), b.id());
    b.hub.set_pairing_open(true);
    let mut ev_a = a.hub.subscribe();
    let mut ev_b = b.hub.subscribe();
    let sa = a.hub.pair_with_nearby(&idb).await.expect("pairing starts");
    let in_b = timeout(
        T,
        async {
            loop {
                if let Ok(HubEvent::PairingChanged(s)) = ev_b.recv().await
                    && s.direction == PairingDirection::Incoming
                    && s.stage == PairingStage::AwaitingConfirmation
                {
                    return s;
                }
            }
        },
        "incoming pairing",
    )
    .await;
    timeout(
        T,
        async {
            loop {
                if let Ok(HubEvent::PairingChanged(s)) = ev_a.recv().await
                    && s.session_id == sa.session_id
                    && s.stage == PairingStage::AwaitingConfirmation
                {
                    return;
                }
            }
        },
        "outgoing pairing code",
    )
    .await;
    a.hub.confirm_pairing(&sa.session_id, true).unwrap();
    b.hub.confirm_pairing(&in_b.session_id, true).unwrap();
    b.hub.set_pairing_open(false);
    wait_for("both online after pairing", T, || a.online(&idb) && b.online(&ida)).await;
    // The hello with the capabilities has arrived on both sides.
    wait_for("capabilities known", T, || {
        a.device(&idb).is_some_and(|d| d.capabilities.len() > 1) && b.device(&ida).is_some_and(|d| d.capabilities.len() > 1)
    })
    .await;
}
