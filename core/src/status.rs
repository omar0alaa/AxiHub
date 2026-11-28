//! The `status` capability: each device reports its battery, charging state and network type
//! to its paired devices.
//!
//! - The platform supplies the values through a `StatusProvider`. The core polls it every 15 s,
//!   and at once after `status_changed()`.
//! - A change is sent to each connected paired device at most once every 30 s, counted per
//!   device; a newer change inside that window is sent when the window ends (only the newest
//!   value). A newly connected device gets the current status right after the hello (that
//!   first report is not delayed, and starts that device's window).
//! - Sent only to devices that offer `status` with the `sink` role and for which this device has
//!   not switched `status` off. Received only from devices that offer the `source` role and are
//!   not switched off; otherwise ignored.
//!
//! Wire message `status.update {battery_percent, charging, network, updated_at, wifi_name}` (new in this
//! core; the S2 test app announces no capabilities, so it never receives it; `wifi_name` is 0.6.0
//! and left out when unknown).

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use iroh::EndpointId;
use tokio::sync::Notify;

use crate::{
    conn::session::Session,
    hub::Inner,
    net::short,
    protocol::{Envelope, StatusBody, msg},
    time::now_ms,
    types::{CapabilityRole, DeviceStatus, LocalStatus, NetworkKind},
};

pub const CAPABILITY_ID: &str = "status";
pub const CAPABILITY_VERSION: u32 = 1;
pub const MIN_INTERVAL: Duration = Duration::from_secs(30);
pub const POLL_INTERVAL: Duration = Duration::from_secs(15);

/// Supplies this device's battery, charging and network state. Implemented by the platform:
/// in Kotlin on Android (BatteryManager, ConnectivityManager), by `SystemStatusProvider` on
/// Windows and Linux. Called from a background thread; may block briefly.
#[uniffi::export(foreign)]
pub trait StatusProvider: Send + Sync {
    fn current_status(&self) -> LocalStatus;
}

/// Reports no battery and no network type. For platforms without a provider.
#[derive(Debug, Default, Clone)]
pub struct NoStatusProvider;

impl StatusProvider for NoStatusProvider {
    fn current_status(&self) -> LocalStatus {
        LocalStatus::default()
    }
}

/// Windows: battery and power line from `GetSystemPowerStatus`. Linux: `/sys/class/power_supply`.
/// Both: network type from the interface that holds the default route. Elsewhere: no battery.
#[derive(Debug, Default, Clone)]
pub struct SystemStatusProvider;

impl StatusProvider for SystemStatusProvider {
    fn current_status(&self) -> LocalStatus {
        let (battery_percent, charging) = battery();
        // The Wi-Fi name is left to the shells: reading it needs the location permission on Windows 11
        // (24H2 and later, which may prompt the user) and on Android. A shell that has it wraps this
        // provider and fills `wifi_name`.
        LocalStatus { battery_percent, charging, network: network_kind(), wifi_name: None }
    }
}

pub fn default_provider() -> Arc<dyn StatusProvider> {
    Arc::new(SystemStatusProvider)
}

#[cfg(windows)]
fn battery() -> (Option<u8>, Option<bool>) {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s = SYSTEM_POWER_STATUS {
        ACLineStatus: 255,
        BatteryFlag: 255,
        BatteryLifePercent: 255,
        SystemStatusFlag: 0,
        BatteryLifeTime: 0,
        BatteryFullLifeTime: 0,
    };
    // SAFETY: `s` is a valid, writable SYSTEM_POWER_STATUS.
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 {
        return (None, None);
    }
    windows_power(s.ACLineStatus, s.BatteryFlag, s.BatteryLifePercent)
}

/// Interprets `SYSTEM_POWER_STATUS`: flag 128 means "no system battery", 255 means unknown.
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_power(ac_line: u8, flag: u8, percent: u8) -> (Option<u8>, Option<bool>) {
    if flag == 128 || flag == 255 {
        return (None, None);
    }
    let percent = if percent <= 100 { Some(percent) } else { None };
    let charging = match ac_line {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    (percent, charging)
}

#[cfg(target_os = "linux")]
fn battery() -> (Option<u8>, Option<bool>) {
    let Ok(dir) = std::fs::read_dir("/sys/class/power_supply") else { return (None, None) };
    let mut percent = None;
    let mut on_mains = None;
    let mut charging_status = None;
    for e in dir.flatten() {
        let p = e.path();
        let read = |f: &str| std::fs::read_to_string(p.join(f)).map(|s| s.trim().to_string()).ok();
        match read("type").as_deref() {
            Some("Battery") if percent.is_none() => {
                if read("scope").as_deref() == Some("Device") {
                    continue; // a mouse or headset, not the system battery
                }
                percent = read("capacity").and_then(|c| c.parse::<u8>().ok()).map(|c| c.min(100));
                charging_status = read("status").map(|s| s == "Charging" || s == "Full");
            }
            Some("Mains") => {
                if read("online").as_deref() == Some("1") {
                    on_mains = Some(true);
                } else if on_mains.is_none() {
                    on_mains = Some(false);
                }
            }
            _ => {}
        }
    }
    match percent {
        Some(p) => (Some(p), on_mains.or(charging_status)),
        None => (None, None),
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn battery() -> (Option<u8>, Option<bool>) {
    (None, None)
}

fn network_kind() -> Option<NetworkKind> {
    use netdev::interface::types::InterfaceType as T;
    match netdev::get_default_interface() {
        Ok(i) => Some(match i.if_type {
            T::Wireless80211 => NetworkKind::Wifi,
            T::Wwanpp | T::Wwanpp2 | T::Wwan => NetworkKind::Cellular,
            T::Ethernet | T::FastEthernetT | T::FastEthernetFx | T::GigabitEthernet => NetworkKind::Ethernet,
            _ => {
                let n = i.name.to_ascii_lowercase();
                if n.starts_with("wl") {
                    NetworkKind::Wifi
                } else if n.starts_with("rmnet") || n.starts_with("ccmni") || n.starts_with("wwan") {
                    NetworkKind::Cellular
                } else {
                    NetworkKind::Ethernet
                }
            }
        }),
        // No default route: offline.
        Err(_) => Some(NetworkKind::NoNetwork),
    }
}

pub(crate) struct StatusState {
    provider: Arc<dyn StatusProvider>,
    pub wake: Notify,
    inner: Mutex<StatusInner>,
}

#[derive(Default)]
struct StatusInner {
    current: Option<DeviceStatus>,
    /// Per device: when it was last sent a status, and the `updated_at` of that status.
    sent: HashMap<EndpointId, (Instant, u64)>,
}

impl StatusState {
    pub fn new(provider: Arc<dyn StatusProvider>) -> Self {
        StatusState { provider, wake: Notify::new(), inner: Mutex::new(StatusInner::default()) }
    }

    pub fn current(&self) -> Option<DeviceStatus> {
        self.inner.lock().unwrap().current.clone()
    }

    /// Records a fresh reading. Returns true if it differs from the last one.
    fn record(&self, s: &LocalStatus) -> bool {
        let wifi_name = s
            .wifi_name
            .as_deref()
            .map(str::trim)
            .filter(|w| !w.is_empty() && w.len() <= crate::protocol::MAX_WIFI_NAME && !w.chars().any(char::is_control))
            .map(str::to_string);
        let mut st = self.inner.lock().unwrap();
        let same = st.current.as_ref().is_some_and(|c| {
            c.battery_percent == s.battery_percent && c.charging == s.charging && c.network == s.network && c.wifi_name == wifi_name
        });
        if same {
            return false;
        }
        // Strictly increasing, so two readings within one millisecond still differ.
        let updated_at = st.current.as_ref().map_or(0, |c| c.updated_at + 1).max(now_ms());
        st.current = Some(DeviceStatus {
            battery_percent: s.battery_percent.map(|b| b.min(100)),
            charging: s.charging,
            network: s.network,
            wifi_name,
            updated_at,
        });
        true
    }

    /// Of `peers`, the ones that should be sent the current status now: they have not had it
    /// yet and their 30 s window has passed. Those are marked as sent. Also returns how long
    /// until the next peer becomes due, if one is waiting.
    fn take_due(&self, now: Instant, peers: &[EndpointId]) -> (Option<DeviceStatus>, Vec<EndpointId>, Option<Duration>) {
        let mut st = self.inner.lock().unwrap();
        let Some(current) = st.current.clone() else { return (None, vec![], None) };
        let mut due = vec![];
        let mut wait: Option<Duration> = None;
        for p in peers {
            match st.sent.get(p) {
                Some((_, sent_at)) if *sent_at == current.updated_at => {}
                Some((at, _)) if now.saturating_duration_since(*at) < MIN_INTERVAL => {
                    let left = MIN_INTERVAL - now.saturating_duration_since(*at);
                    wait = Some(wait.map_or(left, |w| w.min(left)));
                }
                _ => {
                    st.sent.insert(*p, (now, current.updated_at));
                    due.push(*p);
                }
            }
        }
        (Some(current), due, wait)
    }

    /// Records that `peer` was just sent `updated_at` (the first report after the hello).
    fn mark_sent(&self, peer: EndpointId, now: Instant, updated_at: u64) {
        self.inner.lock().unwrap().sent.insert(peer, (now, updated_at));
    }
}
impl Inner {
    pub async fn run_status(self: Arc<Self>) {
        loop {
            let provider = self.status.provider.clone();
            let reading = tokio::task::spawn_blocking(move || provider.current_status()).await;
            match reading {
                Ok(s) => {
                    if self.status.record(&s) {
                        self.emit_self();
                        self.ev.debug(format!(
                            "[status] battery {:?}% charging {:?} network {:?}",
                            s.battery_percent, s.charging, s.network
                        ));
                    }
                }
                Err(e) => self.ev.warn(format!("[status] the status provider failed: {e}")),
            }
            let peers: Vec<EndpointId> =
                self.live_sessions().iter().map(|s| s.peer).filter(|p| self.status_send_allowed(p)).collect();
            let (current, due, wait) = self.status.take_due(Instant::now(), &peers);
            if let Some(st) = current
                && !due.is_empty()
            {
                self.send_status_to(&st, &due).await;
            }
            let wait = wait.map_or(POLL_INTERVAL, |w| w.min(POLL_INTERVAL));
            tokio::select! {
                _ = self.status.wake.notified() => {}
                _ = tokio::time::sleep(wait) => {}
            }
        }
    }

    /// Whether this device sends its status to `peer` (the capability framework's rule).
    fn status_send_allowed(&self, peer: &EndpointId) -> bool {
        self.cap_allowed(peer, CAPABILITY_ID, CapabilityRole::Source)
    }

    fn status_receive_allowed(&self, peer: &EndpointId) -> bool {
        self.cap_allowed(peer, CAPABILITY_ID, CapabilityRole::Sink)
    }

    async fn send_status_to(&self, st: &DeviceStatus, peers: &[EndpointId]) {
        let body = serde_json::to_value(StatusBody::from(st)).unwrap_or_default();
        for s in self.live_sessions() {
            if peers.contains(&s.peer)
                && let Err(e) = s.send(msg::STATUS_UPDATE, body.clone()).await
            {
                self.ev.debug(format!("[status] sending to {} failed: {e:#}", short(&s.peer)));
            }
        }
    }

    pub async fn send_initial_status(&self, s: &Arc<Session>) {
        let Some(st) = self.status.current() else { return };
        if !self.status_send_allowed(&s.peer) {
            return;
        }
        let body = serde_json::to_value(StatusBody::from(&st)).unwrap_or_default();
        self.status.mark_sent(s.peer, Instant::now(), st.updated_at);
        if let Err(e) = s.send(msg::STATUS_UPDATE, body).await {
            self.ev.debug(format!("[status] sending to {} failed: {e:#}", short(&s.peer)));
        }
    }

    pub fn on_status_update(&self, peer: &EndpointId, m: &Envelope) {
        if !self.status_receive_allowed(peer) {
            self.ev.debug(format!("[status] ignored an update from {} (capability off or not offered)", short(peer)));
            return;
        }
        let body: StatusBody = match serde_json::from_value(m.body.clone()) {
            Ok(b) => b,
            Err(e) => {
                self.ev.debug(format!("[status] bad update from {}: {e}", short(peer)));
                return;
            }
        };
        let st = body.to_status(now_ms());
        let changed = {
            let mut peers = self.peers.lock().unwrap();
            let Some(pc) = peers.get_mut(peer) else { return };
            let changed = pc.status.as_ref().is_none_or(|old| {
                old.battery_percent != st.battery_percent
                    || old.charging != st.charging
                    || old.network != st.network
                    || old.wifi_name != st.wifi_name
            });
            pc.status = Some(st);
            changed
        };
        if changed {
            self.emit_paired();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(n: u8) -> EndpointId {
        iroh::SecretKey::from_bytes(&[n; 32]).public()
    }

    #[test]
    fn changes_are_sent_at_most_every_30_seconds_per_device() {
        let st = StatusState::new(Arc::new(NoStatusProvider));
        let (a, b) = (peer(1), peer(2));
        let t0 = Instant::now();
        let s = LocalStatus { battery_percent: Some(50), charging: Some(false), network: Some(NetworkKind::Wifi), wifi_name: None };
        assert!(st.record(&s));
        assert!(!st.record(&s), "same reading is not a change");
        let (cur, due, wait) = st.take_due(t0, &[a]);
        assert_eq!(cur.unwrap().battery_percent, Some(50));
        assert_eq!(due, vec![a]);
        assert_eq!(wait, None);
        assert!(st.take_due(t0, &[a]).1.is_empty(), "A already has it");

        // B connects 20 s later and gets the current value after its hello.
        st.mark_sent(b, t0 + Duration::from_secs(20), st.current().unwrap().updated_at);

        // A change at 25 s: A may have it at 30 s, B only at 50 s. Each device has its own window.
        assert!(st.record(&LocalStatus { battery_percent: Some(49), ..s.clone() }));
        let (_, due, wait) = st.take_due(t0 + Duration::from_secs(25), &[a, b]);
        assert!(due.is_empty());
        assert_eq!(wait, Some(Duration::from_secs(5)));
        assert!(st.record(&LocalStatus { battery_percent: Some(48), ..s.clone() }));
        let (cur, due, wait) = st.take_due(t0 + Duration::from_secs(30), &[a, b]);
        assert_eq!(cur.unwrap().battery_percent, Some(48), "only the newest value goes out");
        assert_eq!(due, vec![a]);
        assert_eq!(wait, Some(Duration::from_secs(20)));
        let (_, due, wait) = st.take_due(t0 + Duration::from_secs(50), &[a, b]);
        assert_eq!(due, vec![b]);
        assert_eq!(wait, None);
        // A device seen for the first time gets it at once.
        assert_eq!(st.take_due(t0 + Duration::from_secs(51), &[peer(3)]).1, vec![peer(3)]);
    }
    #[test]
    fn the_wifi_name_is_part_of_the_status() {
        let st = StatusState::new(Arc::new(NoStatusProvider));
        let s = LocalStatus { battery_percent: Some(50), charging: None, network: Some(NetworkKind::Wifi), wifi_name: None };
        assert!(st.record(&s));
        assert!(st.record(&LocalStatus { wifi_name: Some(" Home network ".into()), ..s.clone() }), "a new network name is a change");
        assert_eq!(st.current().unwrap().wifi_name.as_deref(), Some("Home network"), "trimmed");
        assert!(!st.record(&LocalStatus { wifi_name: Some("Home network".into()), ..s.clone() }));
        // Nonsense from a provider reads as unknown.
        assert!(st.record(&LocalStatus { wifi_name: Some("bad\nname".into()), ..s }));
        assert_eq!(st.current().unwrap().wifi_name, None);
    }

    #[test]
    fn windows_power_status() {
        assert_eq!(windows_power(1, 128, 255), (None, None)); // desktop, no battery
        assert_eq!(windows_power(0, 1, 87), (Some(87), Some(false)));
        assert_eq!(windows_power(1, 8, 40), (Some(40), Some(true)));
        assert_eq!(windows_power(255, 2, 255), (None, None));
    }

    #[test]
    fn system_provider_runs() {
        println!("{:?}", SystemStatusProvider.current_status());
    }
}
