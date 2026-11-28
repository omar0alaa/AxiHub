//! Network health: the relay, local discovery and the addresses discovery announces, in one
//! value for a settings page (`get_network_health`, `network_health_changed`).
//!
//! - **Relay.** `off` in local-network-only mode. Otherwise from iroh's home relay status:
//!   `connected` when the home relay is connected; `unreachable` when connecting to it failed,
//!   or when no home relay was found within `RELAY_GRACE` of binding the endpoint (no internet);
//!   `connecting` before that. The latency is the best recent one iroh's net report measured to
//!   that relay.
//! - **Discovery.** `running` while an mDNS instance works, `restarting` while it is rebuilt or
//!   the endpoint is being replaced, `stopped` when the instance stopped or the hub did.
//! - Everything is read from state the core already holds (no interface listing, no traffic), on
//!   the connection manager's one-second tick; `network_health_changed` goes out when anything
//!   but the latency and `updated_at` changes.

use std::time::Duration;

use iroh::Watcher;

use crate::{hub::Inner, time::now_ms, types::*};

/// How long after binding the endpoint a missing home relay still counts as `connecting`.
pub const RELAY_GRACE: Duration = Duration::from_secs(20);

/// What the relay part of the value is, from plain facts (testable without a network).
pub(crate) fn relay_state(local_only: bool, statuses: &[(bool, bool)], bound_for: Duration) -> RelayState {
    // Each status: (connected, failed at least once since the last success).
    if local_only {
        RelayState::Off
    } else if statuses.iter().any(|(c, _)| *c) {
        RelayState::Connected
    } else if statuses.iter().any(|(_, failed)| *failed) || (statuses.is_empty() && bound_for >= RELAY_GRACE) {
        RelayState::Unreachable
    } else {
        RelayState::Connecting
    }
}

/// Whether two values differ in what `network_health_changed` reports.
pub(crate) fn differs(a: &NetworkHealth, b: &NetworkHealth) -> bool {
    a.relay != b.relay || a.relay_name != b.relay_name || a.discovery != b.discovery || a.local_addresses != b.local_addresses
}

impl Inner {
    /// The current value.
    pub fn network_health(&self) -> NetworkHealth {
        let now = now_ms();
        let Ok(net) = self.net() else {
            let running = self.running.load(std::sync::atomic::Ordering::SeqCst);
            return NetworkHealth {
                relay: if self.settings.lock().unwrap().get().local_network_only { RelayState::Off } else { RelayState::Connecting },
                relay_name: None,
                relay_latency_ms: None,
                discovery: if running { DiscoveryState::Restarting } else { DiscoveryState::Stopped },
                local_addresses: vec![],
                updated_at: now,
            };
        };
        let statuses = net.ep.home_relay_status().get();
        let facts: Vec<(bool, bool)> = statuses.iter().map(|s| (s.is_connected(), s.last_error().is_some())).collect();
        let relay = relay_state(net.local_only, &facts, net.started.elapsed());
        let url = statuses.iter().find(|s| s.is_connected()).or(statuses.first()).map(|s| s.url().clone());
        let relay_name = if net.local_only { None } else { url.as_ref().and_then(|u| u.host_str()).map(str::to_string) };
        let relay_latency_ms = match (&url, relay) {
            (Some(u), RelayState::Connected) => net.ep.net_report().get().and_then(|r| {
                r.relay_latency.iter().filter(|(_, ru, _)| *ru == u).map(|(_, _, d)| d).min().map(|d| (d.as_secs_f64() * 10_000.0).round() / 10.0)
            }),
            _ => None,
        };
        let discovery = match net.mdns.lock().unwrap().as_ref() {
            None => DiscoveryState::Restarting,
            Some(m) if m.lookup.stats().stopped.is_some() => DiscoveryState::Stopped,
            Some(_) => DiscoveryState::Running,
        };
        let mut ips: Vec<std::net::IpAddr> = net.allowed.read().unwrap().iter().copied().collect();
        ips.sort_by_key(|ip| (ip.is_ipv6(), *ip));
        NetworkHealth {
            relay,
            relay_name,
            relay_latency_ms,
            discovery,
            local_addresses: ips.into_iter().map(|ip| ip.to_string()).collect(),
            updated_at: now,
        }
    }

    /// Sends `network_health_changed` when the value changed (the manager's tick).
    pub fn check_network_health(&self) {
        let now = self.network_health();
        let send = {
            let mut last = self.health.lock().unwrap();
            let send = last.as_ref().is_none_or(|l| differs(l, &now));
            *last = Some(now.clone());
            send
        };
        if send {
            self.ev.debug(format!(
                "[health] relay {:?} {:?}, discovery {:?}, addresses {:?}",
                now.relay, now.relay_name, now.discovery, now.local_addresses
            ));
            self.ev.emit(HubEvent::NetworkHealthChanged(now));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_states() {
        let s = Duration::from_secs;
        assert_eq!(relay_state(true, &[(true, false)], s(99)), RelayState::Off);
        assert_eq!(relay_state(false, &[(true, false)], s(1)), RelayState::Connected);
        assert_eq!(relay_state(false, &[(false, true)], s(1)), RelayState::Unreachable);
        assert_eq!(relay_state(false, &[(false, false)], s(99)), RelayState::Connecting, "a known relay still being tried");
        assert_eq!(relay_state(false, &[], s(1)), RelayState::Connecting);
        assert_eq!(relay_state(false, &[], RELAY_GRACE), RelayState::Unreachable, "no relay found: no internet");
    }

    #[test]
    fn latency_and_time_alone_are_not_a_change() {
        let a = NetworkHealth {
            relay: RelayState::Connected,
            relay_name: Some("relay.example.net".into()),
            relay_latency_ms: Some(20.0),
            discovery: DiscoveryState::Running,
            local_addresses: vec!["192.0.2.10".into()],
            updated_at: 1,
        };
        let b = NetworkHealth { relay_latency_ms: Some(35.5), updated_at: 2, ..a.clone() };
        assert!(!differs(&a, &b));
        assert!(differs(&a, &NetworkHealth { discovery: DiscoveryState::Restarting, ..b.clone() }));
        assert!(differs(&a, &NetworkHealth { local_addresses: vec![], ..b }));
    }
}
