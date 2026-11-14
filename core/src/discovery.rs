//! The nearby list: AxiHub devices on the local network, from the core's own mDNS and from the
//! platform's service discovery (Android NsdManager, through `add_nearby_hint`).
//!
//! **Stability of the list.** swarm-discovery drops a peer after about one second per swarm
//! member without an answer from it (2 s with one other device, 3 s with two), a figure that
//! assumes no multicast packet is lost and every device answers on schedule. On Wi-Fi neither
//! holds, so a device that was still there was dropped and rediscovered every few seconds (the
//! "flapping" of spike S2 and of the field logs of 2026-11-14). Three layers keep the list steady:
//! - the vendored swarm-discovery never expires a peer before `net::PEER_EXPIRY_FLOOR` (10 s) of
//!   silence;
//! - an entry that mDNS reports gone stays listed for `EXPIRY_GRACE` more and is dropped only if
//!   it is not seen again, and a sighting inside that time is not news (no log line, no event);
//! - `emit_nearby` sends `nearby_changed` only when the list differs from the last one sent.
//!
//! A device that really disappears therefore leaves the list 10 to 16 s after its last answer.
//! When mDNS is rebuilt, the new instance starts with no peers and so can never report the ones
//! that left meanwhile: entries known only from mDNS are given `REBUILD_GRACE` to be seen again.
//!
//! Keeping this device discoverable:
//! - mDNS is rebuilt only when the set of LAN IPv4 interfaces changes (or when asked to, or by
//!   the self-check). A change of the advertised addresses alone updates the advertisement in
//!   place. Rebuilds are serialised (`Net::mdns_rebuild`), and the old instance is dropped
//!   before the new one is built.
//! - The self-check (`watch_discovery`) looks at the discoverer's counters every
//!   `SelfCheck::every`. If nothing has been sent for `SelfCheck::silent_limit` on two checks in
//!   a row while a LAN interface exists, or the discoverer stopped, it rebuilds discovery and
//!   logs why. Rebuilds by the self-check back off from 1 to 15 minutes while the problem
//!   persists.
//! - A one-line summary of the counters goes to the log at info level one minute after each
//!   (re)build and every five minutes, so a stall can be diagnosed from the activity log.

use std::{
    net::{IpAddr, SocketAddr},
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

use iroh::{EndpointId, Watcher};
use iroh_mdns_address_lookup::{DiscoveryEvent, MdnsAddressLookup, MdnsStats};
use n0_future::StreamExt;

use crate::{
    error::{CoreError, Result},
    hub::Inner,
    net::{self, MdnsInstance, Net, lan::LanSnapshot, short},
    time::{format_utc, now_ms},
    types::{DeviceType, NearbyDevice},
};

/// How long an entry stays listed after mDNS reported it gone (on top of the 10 s of silence
/// swarm-discovery waits for).
pub const EXPIRY_GRACE: Duration = Duration::from_secs(5);
/// How long an entry known only from mDNS stays listed after a rebuild if the new instance does
/// not see it again.
pub const REBUILD_GRACE: Duration = Duration::from_secs(20);
/// After the endpoint's addresses change, wait this long for the burst of updates to settle.
const LAN_SETTLE: Duration = Duration::from_secs(1);
/// Summary lines: one this long after each (re)build, then every `SUMMARY_EVERY`.
const FIRST_SUMMARY_AFTER: Duration = Duration::from_secs(60);
const SUMMARY_EVERY: Duration = Duration::from_secs(300);
const REBUILD_BACKOFF_MIN: Duration = Duration::from_secs(60);
const REBUILD_BACKOFF_MAX: Duration = Duration::from_secs(900);

/// Timing of the discovery self-check. The defaults are for real use; tests shorten them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelfCheck {
    /// How often the counters are checked.
    pub every: Duration,
    /// Discovery that has sent nothing for this long (on two checks in a row) is rebuilt.
    /// A working discoverer sends a query or an answer about once a second.
    pub silent_limit: Duration,
}

impl Default for SelfCheck {
    fn default() -> Self {
        SelfCheck { every: Duration::from_secs(10), silent_limit: Duration::from_secs(45) }
    }
}

/// The state of local discovery, for diagnostics and tests.
#[derive(Debug, Clone)]
pub struct DiscoveryStatus {
    /// Number of the current mDNS instance on this endpoint (1 for the first).
    pub generation: u64,
    /// Why the current instance was built.
    pub reason: String,
    /// IPv4 interfaces mDNS uses.
    pub interfaces: Vec<std::net::Ipv4Addr>,
    /// The discoverer's counters.
    pub stats: MdnsStats,
    /// Interface listings since the endpoint was bound.
    pub interface_reads: u64,
    /// Peers the mDNS engine reported as expired since the endpoint was bound. A device that
    /// keeps announcing should never be counted here.
    pub expiries: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LanChange {
    /// mDNS was rebuilt.
    Rebuilt,
    /// Only the advertised addresses changed; the advertisement was updated in place.
    Readvertised,
    Unchanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Mdns,
    Hint,
}

#[derive(Debug, Clone)]
pub(crate) struct NearbyEntry {
    pub name: String,
    pub device_type: DeviceType,
    /// Every address seen for the device since the last failed dial: what to dial.
    pub addrs: Vec<SocketAddr>,
    /// What the device's latest mDNS announcement listed.
    pub mdns_addrs: Vec<SocketAddr>,
    /// What the platform's service discovery last resolved for it.
    pub hint_addrs: Vec<SocketAddr>,
    pub via_mdns: bool,
    pub via_hint: bool,
    /// Set when mDNS reported the device gone (or discovery was rebuilt): the entry is dropped
    /// at this time unless it is seen again, which clears it.
    pub expires: Option<Instant>,
}

impl NearbyEntry {
    /// The IP addresses the core currently knows for the device: what its latest mDNS
    /// announcement (while mDNS still sees it) and the platform's service discovery listed.
    /// Not the dial list in `addrs`, which also keeps older ones.
    pub fn current_ips(&self) -> Vec<IpAddr> {
        let mut ips: Vec<IpAddr> = self.hint_addrs.iter().map(|a| a.ip()).collect();
        if self.via_mdns {
            ips.extend(self.mdns_addrs.iter().map(|a| a.ip()));
        }
        ips
    }
}

impl Inner {
    /// Reads the LAN interfaces and builds mDNS (and the other address lookups) anew.
    pub fn rebuild_mdns(self: &Arc<Self>, net: &Arc<Net>, reason: &str) -> Result<()> {
        let _guard = net.mdns_rebuild.lock().unwrap();
        let lan = net.read_lan();
        self.build_mdns_locked(net, lan, reason)
    }

    /// Re-reads the LAN interfaces. Rebuilds mDNS only if the IPv4 interfaces changed (or
    /// there is no working instance); updates the advertisement in place if only the
    /// advertised addresses changed; otherwise does nothing.
    pub fn refresh_lan(self: &Arc<Self>, net: &Arc<Net>, reason: &str) -> Result<LanChange> {
        let _guard = net.mdns_rebuild.lock().unwrap();
        let now = net.read_lan();
        let cur = net.lan.lock().unwrap().clone();
        let working = net.mdns.lock().unwrap().as_ref().is_some_and(|m| m.lookup.stats().stopped.is_none());
        if !working || cur.ipv4 != now.ipv4 {
            let why = if !working {
                format!("{reason}; no working discovery instance")
            } else {
                format!("{reason}; IPv4 interfaces {:?} -> {:?}", cur.ipv4, now.ipv4)
            };
            self.build_mdns_locked(net, now, &why)?;
            return Ok(LanChange::Rebuilt);
        }
        if cur.allowed != now.allowed {
            *net.allowed.write().unwrap() = now.allowed.clone();
            if let Some(m) = net.mdns.lock().unwrap().as_ref() {
                m.lookup.republish();
            }
            self.ev.info(format!(
                "[mdns] {reason}: same interfaces {:?}, advertising {:?} now (no rebuild)",
                now.ipv4, now.allowed
            ));
            *net.lan.lock().unwrap() = now;
            return Ok(LanChange::Readvertised);
        }
        self.ev.info(format!("[mdns] {reason}: interfaces {:?} unchanged, discovery kept", now.ipv4));
        *net.lan.lock().unwrap() = now;
        Ok(LanChange::Unchanged)
    }

    /// Builds a new mDNS instance. The caller holds `net.mdns_rebuild`.
    fn build_mdns_locked(self: &Arc<Self>, net: &Arc<Net>, lan: LanSnapshot, reason: &str) -> Result<()> {
        // Stop the old instance first: its task holds the lookup, and iroh's clone goes when
        // the lookups are cleared below, which stops its sockets and actors.
        let old = net.mdns.lock().unwrap().take();
        if old.is_some() {
            net.counters.rebuilds.fetch_add(1, Ordering::Relaxed);
        }
        drop(old);
        *net.allowed.write().unwrap() = lan.allowed.clone();
        let mdns = net::install_lookups(net, &lan)?;
        let generation = net.mdns_generation.fetch_add(1, Ordering::Relaxed) + 1;
        self.ev.info(format!(
            "[mdns] #{generation} '{}' on IPv4 interfaces {:?}{}; advertising {:?}{} ({reason})",
            net.mdns_service,
            lan.ipv4,
            if lan.fallback { " (fallback: interface listing found no LAN adapter)" } else { "" },
            lan.allowed,
            if lan.skipped.is_empty() { String::new() } else { format!("; skipped {}", lan.skipped.join(", ")) }
        ));
        *net.lan.lock().unwrap() = lan;
        // The new instance knows no peers, so it cannot report the ones that went while the old
        // one was gone: entries known only from mDNS must be seen again.
        {
            let deadline = Instant::now() + REBUILD_GRACE;
            for e in self.nearby.lock().unwrap().values_mut() {
                if e.via_mdns && !e.via_hint && e.expires.is_none() {
                    e.expires = Some(deadline);
                }
            }
        }
        let task = tokio::spawn(self.clone().watch_mdns(mdns.clone()));
        *net.mdns.lock().unwrap() = Some(MdnsInstance {
            lookup: mdns,
            task,
            generation,
            started_ms: now_ms(),
            reason: reason.to_string(),
        });
        Ok(())
    }

    /// Re-checks the LAN when the endpoint's own address list changes (on a desktop nothing
    /// else reports network changes). Updates that leave the list of IP addresses as it was
    /// (relay changes, repeats) do not read the interfaces.
    pub async fn watch_lan(self: Arc<Self>, net: Arc<Net>) {
        let mut addrs = net.ep.watch_addr().stream();
        let mut last = net.sorted_endpoint_ips();
        while let Some(addr) = addrs.next().await {
            net.counters.addr_updates.fetch_add(1, Ordering::Relaxed);
            let mut ips: Vec<IpAddr> = addr.ip_addrs().map(|a| a.ip()).collect();
            ips.sort();
            ips.dedup();
            if ips == last {
                continue;
            }
            last = ips;
            tokio::time::sleep(LAN_SETTLE).await;
            match self.refresh_lan(&net, "the endpoint's addresses changed") {
                Ok(LanChange::Rebuilt) => self.trigger_all_dials(true),
                Ok(_) => {}
                Err(e) => self.ev.warn(format!("[mdns] rebuild failed: {e}")),
            }
        }
    }

    /// The self-check and the periodic summary (see the module documentation).
    pub async fn watch_discovery(self: Arc<Self>, net: Arc<Net>) {
        let timing = self.self_check;
        let mut summary_for = 0;
        let mut next_summary = Instant::now() + FIRST_SUMMARY_AFTER;
        let mut strikes = 0u32;
        let mut backoff = REBUILD_BACKOFF_MIN;
        let mut not_before = Instant::now();
        loop {
            tokio::time::sleep(timing.every).await;
            let Some((generation, stats)) =
                net.mdns.lock().unwrap().as_ref().map(|m| (m.generation, m.lookup.stats()))
            else {
                continue;
            };
            if generation != summary_for {
                summary_for = generation;
                next_summary = Instant::now() + FIRST_SUMMARY_AFTER;
            }
            let has_lan = !net.lan.lock().unwrap().ipv4.is_empty();
            let silent = stats.since_last_sent.unwrap_or(stats.age);
            let problem = if let Some(why) = &stats.stopped {
                Some(format!("the discovery service stopped ({why})"))
            } else if has_lan && stats.age >= timing.silent_limit && silent >= timing.silent_limit {
                Some(format!("nothing sent for {} s", silent.as_secs()))
            } else {
                None
            };
            match problem {
                None => {
                    if strikes > 0 {
                        self.ev.info("[mdns] self-check: discovery is sending again");
                    }
                    strikes = 0;
                    if stats.age >= backoff {
                        backoff = REBUILD_BACKOFF_MIN;
                    }
                }
                Some(problem) => {
                    strikes += 1;
                    if strikes >= 2 && Instant::now() >= not_before {
                        self.ev.warn(format!(
                            "[mdns] self-check: {problem}; rebuilding discovery. {}",
                            self.discovery_summary(&net)
                        ));
                        match self.rebuild_mdns(&net, &format!("self-check: {problem}")) {
                            Ok(()) => self.trigger_all_dials(true),
                            Err(e) => self.ev.warn(format!("[mdns] rebuild failed: {e}")),
                        }
                        not_before = Instant::now() + backoff;
                        backoff = (backoff * 2).min(REBUILD_BACKOFF_MAX);
                        strikes = 0;
                    } else if strikes == 2 {
                        self.ev.warn(format!(
                            "[mdns] self-check: {problem}; next rebuild allowed in {} s",
                            not_before.saturating_duration_since(Instant::now()).as_secs()
                        ));
                    }
                }
            }
            if Instant::now() >= next_summary {
                self.ev.info(self.discovery_summary(&net));
                next_summary = Instant::now() + SUMMARY_EVERY;
            }
        }
    }

    /// One line describing local discovery, for the log.
    pub fn discovery_summary(&self, net: &Net) -> String {
        let (nearby_mdns, nearby_hint, nearby) = {
            let n = self.nearby.lock().unwrap();
            let live = |e: &&NearbyEntry| e.expires.is_none();
            (
                n.values().filter(live).filter(|e| e.via_mdns).count(),
                n.values().filter(|e| e.via_hint).count(),
                n.len(),
            )
        };
        let reads = net.counters.interface_reads.load(Ordering::Relaxed);
        let updates = net.counters.addr_updates.load(Ordering::Relaxed);
        let rebuilds = net.counters.rebuilds.load(Ordering::Relaxed);
        let interfaces = net.lan.lock().unwrap().ipv4.clone();
        let guard = net.mdns.lock().unwrap();
        let Some(m) = guard.as_ref() else {
            return "[mdns] summary: no discovery instance".into();
        };
        let s = m.lookup.stats();
        let secs = |d: Option<Duration>| d.map(|d| format!("{:.1} s ago", d.as_secs_f64())).unwrap_or_else(|| "never".into());
        format!(
            "[mdns] summary: #{} on {:?}, up {} s, built {} ({}); sent {} queries + {} answers ({} forced, {} held back), \
             last {}, {} failed sends ({} timed out){}; heard {} queries + {} answers, own answers back {}, last {}; \
             swarm {}; nearby {} ({} live via mDNS, {} via platform discovery); peer expiries {}, interface reads {}, \
             address updates {}, rebuilds {}{}",
            m.generation,
            interfaces,
            s.age.as_secs(),
            format_utc(m.started_ms),
            m.reason,
            s.queries_sent,
            s.responses_sent,
            s.forced_responses,
            s.suppressed_responses,
            secs(s.since_last_sent),
            s.send_failures,
            s.send_timeouts,
            s.last_error.as_ref().map(|e| format!(", last error: {e}")).unwrap_or_default(),
            s.queries_received,
            s.responses_received,
            s.own_responses_heard,
            secs(s.since_last_received),
            s.swarm_size,
            nearby,
            nearby_mdns,
            nearby_hint,
            net.counters.expiries.load(Ordering::Relaxed),
            reads,
            updates,
            rebuilds,
            s.stopped.as_ref().map(|e| format!("; STOPPED: {e}")).unwrap_or_default(),
        )
    }

    pub fn discovery_status(&self) -> Option<DiscoveryStatus> {
        let net = self.net().ok()?;
        let interfaces = net.lan.lock().unwrap().ipv4.clone();
        let interface_reads = net.counters.interface_reads.load(Ordering::Relaxed);
        let guard = net.mdns.lock().unwrap();
        let m = guard.as_ref()?;
        Some(DiscoveryStatus {
            generation: m.generation,
            reason: m.reason.clone(),
            interfaces,
            stats: m.lookup.stats(),
            interface_reads,
            expiries: net.counters.expiries.load(Ordering::Relaxed),
        })
    }

    /// Test hook: makes the current discoverer drop a percentage of received answers.
    pub fn set_discovery_loss(&self, percent: u8) {
        if let Ok(net) = self.net()
            && let Some(m) = net.mdns.lock().unwrap().as_ref()
        {
            m.lookup.set_receive_loss(percent);
        }
    }

    /// Test hook: silences (or un-silences) the current discoverer.
    pub fn mute_discovery(&self, muted: bool) {
        if let Ok(net) = self.net()
            && let Some(m) = net.mdns.lock().unwrap().as_ref()
        {
            m.lookup.set_muted(muted);
        }
    }
    async fn watch_mdns(self: Arc<Self>, mdns: MdnsAddressLookup) {
        let mut events = mdns.subscribe().await;
        while let Some(ev) = events.next().await {
            match ev {
                DiscoveryEvent::Discovered { endpoint_info, .. } => {
                    let ud = endpoint_info.user_data().map(|u| u.to_string()).unwrap_or_default();
                    let (name, device_type) = net::parse_advert(&ud);
                    let addrs: Vec<SocketAddr> = endpoint_info.ip_addrs().copied().collect();
                    self.upsert_nearby(endpoint_info.endpoint_id, name, device_type, addrs, Source::Mdns);
                }
                DiscoveryEvent::Expired { endpoint_id } => {
                    if let Ok(net) = self.net() {
                        net.counters.expiries.fetch_add(1, Ordering::Relaxed);
                    }
                    let addresses_changed = {
                        let mut nearby = self.nearby.lock().unwrap();
                        nearby.get_mut(&endpoint_id).is_some_and(|e| {
                            let before = e.current_ips();
                            e.via_mdns = false;
                            e.mdns_addrs.clear();
                            // Entries the platform's discovery also knows do not expire (see the
                            // module documentation); the others get their grace period.
                            if !e.via_hint {
                                e.expires.get_or_insert_with(|| Instant::now() + EXPIRY_GRACE);
                            }
                            e.current_ips() != before
                        })
                    };
                    self.ev.debug(format!("[nearby] {} stopped answering mDNS", short(&endpoint_id)));
                    if addresses_changed {
                        self.note_addresses_changed(&endpoint_id);
                    }
                }
                _ => {}
            }
        }
        // Keeps the instance alive as long as this task runs.
        drop(mdns);
    }

    pub fn upsert_nearby(
        &self,
        id: EndpointId,
        name: Option<String>,
        device_type: Option<DeviceType>,
        addrs: Vec<SocketAddr>,
        source: Source,
    ) {
        if id == self.id {
            return;
        }
        struct Change {
            is_new: bool,
            reappeared: bool,
            new_addrs: bool,
            ips_changed: bool,
            old_name: Option<String>,
            old_type: Option<DeviceType>,
            name: String,
            device_type: DeviceType,
        }
        let c = {
            let mut nearby = self.nearby.lock().unwrap();
            let old = nearby.get(&id).cloned();
            let mut all = addrs.clone();
            if let Some(o) = &old {
                for a in &o.addrs {
                    if !all.contains(a) {
                        all.push(*a);
                    }
                }
            }
            let name = name.or_else(|| old.as_ref().map(|o| o.name.clone())).unwrap_or_else(|| short(&id));
            let device_type = device_type.or(old.as_ref().map(|o| o.device_type)).unwrap_or(DeviceType::Desktop);
            let mut entry = NearbyEntry {
                name: name.clone(),
                device_type,
                addrs: all.clone(),
                mdns_addrs: old.as_ref().map(|o| o.mdns_addrs.clone()).unwrap_or_default(),
                hint_addrs: old.as_ref().map(|o| o.hint_addrs.clone()).unwrap_or_default(),
                via_mdns: old.as_ref().is_some_and(|o| o.via_mdns) || source == Source::Mdns,
                via_hint: old.as_ref().is_some_and(|o| o.via_hint) || source == Source::Hint,
                expires: None,
            };
            match source {
                Source::Mdns => entry.mdns_addrs = addrs.clone(),
                // A hint without addresses (NsdManager had not resolved yet) keeps the old ones.
                Source::Hint if !addrs.is_empty() => entry.hint_addrs = addrs.clone(),
                Source::Hint => {}
            }
            let before_ips = old.as_ref().map(|o| o.current_ips()).unwrap_or_default();
            let c = Change {
                is_new: old.is_none(),
                // mDNS had reported the device gone, or discovery was rebuilt, and it answers again.
                reappeared: old.as_ref().is_some_and(|o| o.expires.is_some() || (source == Source::Mdns && !o.via_mdns)),
                new_addrs: old.as_ref().is_some_and(|o| all.iter().any(|a| !o.addrs.contains(a))),
                ips_changed: entry.current_ips() != before_ips,
                old_name: old.as_ref().map(|o| o.name.clone()),
                old_type: old.as_ref().map(|o| o.device_type),
                name,
                device_type,
            };
            nearby.insert(id, entry);
            c
        };
        let paired = self.is_trusted(&id);
        let via = if source == Source::Mdns { "mdns" } else { "platform discovery" };
        let visible_changed = c.is_new || c.old_name.as_deref() != Some(c.name.as_str()) || c.old_type != Some(c.device_type);
        // Log changes only: a new device, a changed name or type. A device that was reported
        // gone and answered again within its grace period is not news; neither is a repeat.
        if c.is_new {
            self.ev.info(format!("[nearby] '{}' {} appeared, paired={paired}, via {via}, addrs={addrs:?}", c.name, short(&id)));
        } else if visible_changed {
            self.ev.info(format!(
                "[nearby] {} changed: was '{}' ({}), now '{}' ({})",
                short(&id),
                c.old_name.clone().unwrap_or_default(),
                c.old_type.map(|t| t.as_str()).unwrap_or("?"),
                c.name,
                c.device_type.as_str()
            ));
        } else if c.reappeared {
            self.ev.debug(format!("[nearby] '{}' {} answered again via {via} (still listed)", c.name, short(&id)));
        } else if c.new_addrs {
            self.ev.debug(format!("[nearby] '{}' {} has new addresses via {via}: {addrs:?}", c.name, short(&id)));
        }
        if visible_changed {
            self.emit_nearby();
        }
        if c.ips_changed {
            self.note_addresses_changed(&id);
        }
        if paired && (c.is_new || c.reappeared || c.new_addrs) {
            self.trigger_dial(id, true);
        }
    }

    pub fn add_hint(&self, instance: &str, user_data: &str, addrs: &[String]) -> Result<()> {
        let id = net::id_from_instance_name(instance)
            .ok_or_else(|| CoreError::invalid(format!("not an AxiHub instance name: {instance}")))?;
        let addrs: Vec<SocketAddr> = addrs.iter().filter_map(|a| a.trim().parse().ok()).collect();
        let (name, device_type) = net::parse_advert(user_data);
        self.upsert_nearby(id, name, device_type, addrs, Source::Hint);
        Ok(())
    }

    pub fn nearby_list(&self) -> Vec<NearbyDevice> {
        let entries: Vec<(EndpointId, NearbyEntry)> =
            self.nearby.lock().unwrap().iter().map(|(k, v)| (*k, v.clone())).collect();
        let trust = self.trust.lock().unwrap();
        let mut out: Vec<NearbyDevice> = entries
            .into_iter()
            .map(|(id, e)| {
                let record = trust.get(&id.to_string());
                NearbyDevice {
                    paired: record.is_some(),
                    platform: record.and_then(|r| r.platform),
                    id: id.to_string(),
                    name: e.name,
                    device_type: e.device_type,
                }
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        out
    }

    pub fn is_nearby(&self, id: &EndpointId) -> bool {
        self.nearby.lock().unwrap().get(id).is_some_and(|e| e.expires.is_none())
    }

    pub fn nearby_entry(&self, id: &EndpointId) -> Option<NearbyEntry> {
        self.nearby.lock().unwrap().get(id).cloned()
    }

    pub fn nearby_addrs(&self, id: &EndpointId) -> Vec<SocketAddr> {
        self.nearby.lock().unwrap().get(id).map(|e| e.addrs.clone()).unwrap_or_default()
    }

    /// The IP addresses local discovery currently lists for a device (see
    /// `NearbyEntry::current_ips`).
    pub fn nearby_ips(&self, id: &EndpointId) -> Vec<IpAddr> {
        self.nearby.lock().unwrap().get(id).map(|e| e.current_ips()).unwrap_or_default()
    }

    /// After a failed dial: the cached addresses may be stale (a restarted device on a new
    /// port slowed the first reconnect in spike S2). mDNS fills them in again.
    pub fn forget_nearby_addrs(&self, id: &EndpointId) {
        if let Some(e) = self.nearby.lock().unwrap().get_mut(id) {
            e.addrs.clear();
        }
    }

    /// Drops entries whose grace period ended.
    pub fn sweep_nearby(&self) {
        let removed: Vec<(EndpointId, String)> = {
            let mut nearby = self.nearby.lock().unwrap();
            let now = Instant::now();
            let gone: Vec<EndpointId> =
                nearby.iter().filter(|(_, e)| e.expires.is_some_and(|t| now >= t)).map(|(k, _)| *k).collect();
            gone.into_iter().filter_map(|k| nearby.remove(&k).map(|e| (k, e.name))).collect()
        };
        if !removed.is_empty() {
            for (id, name) in &removed {
                self.ev.info(format!("[nearby] '{name}' {} is gone", short(id)));
            }
            self.emit_nearby();
            for (id, _) in &removed {
                self.note_addresses_changed(id);
            }
        }
    }
}
