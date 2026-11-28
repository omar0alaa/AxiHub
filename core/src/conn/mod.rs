//! The connection manager: keeps one live session to every paired device that is reachable.
//!
//! - Every paired device is dialled at start, when it appears on the LAN (or its addresses
//!   change), after `network_changed()`, when the LAN addresses change, and after its session
//!   drops. Failed dials retry with exponential backoff (`backoff`), and drop the device's cached
//!   LAN addresses.
//! - At most one session per device survives: see `tiebreak` for the rule.
//! - A trusted device that closes our connection with code 1 ("not paired") has unpaired this
//!   device while we were apart, so it is removed from the trust list here too.
//! - Sessions close gracefully: finish the stream, wait for the acknowledgement, then close
//!   (spike S1). The dialling side closes the connection.
//! - Liveness: iroh sends a QUIC keep-alive on every path after 5 s without traffic, so a
//!   reachable device produces received packets at least every five seconds or so. On its
//!   existing one-second tick the manager reads each session's receive counter (a local read:
//!   no traffic and no extra timer). After `SILENCE_SUSPECT` with nothing received it sends one
//!   `hub.ping`; if that gets no answer within `SILENCE_CONFIRM` the session is closed and the
//!   device shows offline, at most about 10 s after it went away instead of iroh's 30 s idle
//!   timeout. A quiet but reachable device costs nothing extra; a suspected one costs one ping.

pub mod backoff;
pub mod session;
pub mod tiebreak;

use std::{
    collections::HashMap,
    net::IpAddr,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, anyhow, bail};
use iroh::{
    EndpointId,
    endpoint::{Connection, PathEvent, SendStream, VarInt},
};
use n0_future::StreamExt;
use serde_json::{Value, json};

use self::{
    backoff::Backoff,
    session::{Session, close_description, peer_close_code},
    tiebreak::{Candidate, Keep},
};
use crate::{
    error::{CoreError, Result},
    hub::Inner,
    net::{self, Net, describe_paths, short},
    protocol::{ALPN, Envelope, HelloBody, Reader, WireCapability, close, msg},
    status,
    storage::trust::HelloInfo,
    time::now_ms,
    types::*,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT_LOCAL: Duration = Duration::from_secs(10);
const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
const REDIAL_AFTER_LOSS: Duration = Duration::from_secs(1);
const MANAGER_TICK: Duration = Duration::from_secs(1);
/// Liveness (see the module documentation): how long without any received packet before a
/// ping is sent, and how long that ping may take. The counter is read on `MANAGER_TICK`.
const SILENCE_SUSPECT: Duration = Duration::from_secs(6);
const SILENCE_CONFIRM: Duration = Duration::from_secs(3);
/// A dial shows the device as `connecting` for this many attempts after a trigger (and always
/// while the device is on the LAN); later background retries leave it `offline`.
const VISIBLE_ATTEMPTS: u32 = 3;
/// `paired_changed` caused only by a change of a device's addresses goes out at most this often.
const ADDR_EMIT_INTERVAL: Duration = Duration::from_secs(3);
/// A model name from a hello is cut to this many characters.
const MAX_MODEL: usize = 128;

/// Connection state of one paired device.
#[derive(Default)]
pub(crate) struct PeerState {
    /// Live sessions; more than one only for the moment before the tie-break.
    pub sessions: Vec<Arc<Session>>,
    pub dialing: bool,
    /// Whether the current dial is reported as `connecting`.
    pub connecting_visible: bool,
    pub backoff: Backoff,
    pub next_attempt: Option<Instant>,
    pub last_seen: Option<u64>,
    pub status: Option<DeviceStatus>,
    pub last_path: Option<PathKind>,
    /// The last session was closed because the device stopped answering: background redials
    /// stay invisible (the device shows offline, not connecting) until it is back or the user
    /// asks for it (ping).
    pub went_silent: bool,
    /// The addresses the last `paired_changed` carried for this device.
    pub published_addrs: Vec<String>,
}

impl PeerState {
    fn live(&self) -> Option<Arc<Session>> {
        self.sessions.iter().rev().find(|s| s.is_alive()).cloned()
    }
}

impl Inner {
    // ---------- scheduling ----------

    /// Schedules a dial to a paired device soon, resetting its backoff. `auto` applies the
    /// tie-break delay for the higher device ID.
    pub fn trigger_dial(&self, id: EndpointId, auto: bool) {
        if !self.is_trusted(&id) {
            return;
        }
        let delay = if auto && tiebreak::should_delay_dial(self.id.as_bytes(), id.as_bytes()) {
            tiebreak::HIGHER_ID_DIAL_DELAY
        } else {
            Duration::ZERO
        };
        {
            let mut peers = self.peers.lock().unwrap();
            let pc = peers.entry(id).or_default();
            pc.backoff.reset();
            if !auto {
                pc.went_silent = false;
            }
            let at = Instant::now() + delay;
            pc.next_attempt = Some(pc.next_attempt.map_or(at, |t| t.min(at)));
        }
        self.wake.notify_one();
    }

    pub fn trigger_all_dials(&self, auto: bool) {
        let ids: Vec<EndpointId> =
            self.trust.lock().unwrap().all().iter().filter_map(|d| d.id.parse().ok()).collect();
        for id in ids {
            self.trigger_dial(id, auto);
        }
    }

    pub async fn run_manager(self: Arc<Self>) {
        loop {
            tokio::select! {
                _ = self.wake.notified() => {}
                _ = tokio::time::sleep(MANAGER_TICK) => {}
            }
            if !self.running.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            self.sweep_nearby();
            self.flush_pending_addresses();
            self.sweep_pairing();
            self.check_liveness();
            self.check_network_health();
            self.sms_sweep();
            self.activity_sweep();
            self.screen_sweep().await;
            for id in self.due_dials() {
                tokio::spawn(self.clone().dial_task(id));
            }
        }
    }

    fn due_dials(&self) -> Vec<EndpointId> {
        let trusted: Vec<EndpointId> =
            self.trust.lock().unwrap().all().iter().filter_map(|d| d.id.parse().ok()).collect();
        let now = Instant::now();
        let mut due = vec![];
        let mut peers = self.peers.lock().unwrap();
        for id in trusted {
            let pc = peers.entry(id).or_default();
            if pc.dialing || pc.live().is_some() {
                continue;
            }
            if pc.next_attempt.is_some_and(|t| t <= now) {
                pc.dialing = true;
                pc.next_attempt = None;
                due.push(id);
            }
        }
        due
    }

    async fn dial_task(self: Arc<Self>, id: EndpointId) {
        let nearby = self.is_nearby(&id);
        let visible = {
            let mut peers = self.peers.lock().unwrap();
            let pc = peers.entry(id).or_default();
            pc.connecting_visible = !pc.went_silent && (nearby || pc.backoff.failures() < VISIBLE_ATTEMPTS);
            pc.connecting_visible
        };
        if visible {
            self.emit_paired();
        }
        let started = Instant::now();
        let result = self.connect(id).await;
        let failures = {
            let mut peers = self.peers.lock().unwrap();
            let pc = peers.entry(id).or_default();
            pc.dialing = false;
            pc.connecting_visible = false;
            match &result {
                Ok(_) => {
                    pc.backoff.reset();
                    0
                }
                Err(_) => {
                    let delay = pc.backoff.fail(rand::random::<f64>());
                    pc.next_attempt = Some(Instant::now() + delay);
                    pc.backoff.failures()
                }
            }
        };
        if let Err(e) = result {
            self.forget_nearby_addrs(&id);
            let msg = format!("[conn {}] dial failed after {:.1} s (attempt {failures}): {e}", short(&id), started.elapsed().as_secs_f64());
            if failures <= 1 || nearby { self.ev.info(msg) } else { self.ev.debug(msg) }
            if visible {
                self.emit_paired();
            }
        }
    }

    /// Dials a paired device and runs the hello exchange.
    async fn connect(self: &Arc<Self>, id: EndpointId) -> Result<Arc<Session>> {
        let net = self.net()?;
        let addrs = self.nearby_addrs(&id);
        let limit = if net.local_only { CONNECT_TIMEOUT_LOCAL } else { CONNECT_TIMEOUT };
        let started = Instant::now();
        let conn = tokio::time::timeout(limit, net.ep.connect(net::dial_addr(id, &addrs), ALPN))
            .await
            .map_err(|_| CoreError::Unreachable(format!("no answer within {} s", limit.as_secs())))?
            .map_err(|e| CoreError::Unreachable(format!("{e:#}")))?;
        self.ev.info(format!(
            "[conn {}] connected in {} ms ({} known LAN addresses), paths: {}",
            short(&id),
            started.elapsed().as_millis(),
            addrs.len(),
            describe_paths(&conn)
        ));
        let (send, recv) = conn.open_bi().await.map_err(|e| CoreError::Unreachable(e.to_string()))?;
        Ok(self.run_session(conn, send, Reader::new(recv), None, true).await?)
    }

    // ---------- sessions ----------

    pub fn hello_body(&self) -> Value {
        let mut v = json!({
            "name": self.device_name(),
            "device_type": self.device_type.as_str(),
            "platform": Platform::current().as_str(),
            "app_version": self.app_version,
            "capabilities": self.own_caps().iter().map(WireCapability::from).collect::<Vec<_>>(),
        });
        // 0.6.0: the model, only when known (older cores ignore it either way).
        if let Some(m) = &self.model {
            v["model"] = json!(m);
        }
        v
    }

    /// Runs a hub session on a connection to a paired device: sends hello (and a ping, which
    /// the spike peers expect), starts the reader, waits for the peer's hello, applies the
    /// tie-break and announces the device online.
    pub async fn run_session(
        self: &Arc<Self>,
        conn: Connection,
        send: SendStream,
        r: Reader,
        first: Option<Envelope>,
        outgoing: bool,
    ) -> anyhow::Result<Arc<Session>> {
        let peer = conn.remote_id();
        let tag = short(&peer);
        let (session, hello_rx) = Session::new(conn, send, outgoing);
        let session = Arc::new(session);
        session.send(msg::HELLO, self.hello_body()).await?;
        let (_, _first_pong) = session.send_ping().await?;
        tokio::spawn(self.clone().session_reader(session.clone(), r, first));

        let hello = match tokio::time::timeout(HELLO_TIMEOUT, hello_rx).await {
            Ok(Ok(h)) => h,
            _ => {
                session.close_gracefully(close::OK, "no hello").await;
                bail!("no hub.hello from {tag} within {} s", HELLO_TIMEOUT.as_secs());
            }
        };
        if !self.is_trusted(&peer) {
            session.close_gracefully(close::NOT_PAIRED, "not paired").await;
            bail!("{tag} is not paired");
        }
        self.apply_hello(&peer, &hello);
        let losers = self.register_session(&session);
        for l in losers {
            self.ev.info(format!(
                "[conn {tag}] two connections; closing the {} one (tie-break)",
                if l.outgoing { "outgoing" } else { "incoming" }
            ));
            tokio::spawn(async move { l.close_gracefully(close::DUPLICATE, "duplicate connection").await });
        }
        let path = net::selected_path(&session.conn);
        self.ev.info(format!(
            "[conn {tag}] ONLINE with '{}' ({}, {}), path {}",
            hello.name,
            if outgoing { "outgoing" } else { "incoming" },
            hello.platform.map(|p| p.as_str()).unwrap_or("unknown platform"),
            path.as_ref().map(|(k, a, rtt)| format!("{k:?} {a} {rtt:.1} ms")).unwrap_or_else(|| "none".into())
        ));
        self.watch_paths(&session);
        self.session_ready.notify_waiters();
        self.emit_paired();
        self.send_initial_status(&session).await;
        // Data streams the other device opens (phase 2 capabilities; phase 1 peers open none).
        tokio::spawn(self.clone().accept_streams(session.clone()));
        self.activity_online(&session.peer);
        self.on_session_ready(&session);
        Ok(session)
    }

    fn apply_hello(&self, peer: &EndpointId, hello: &HelloInfo) {
        let changed = match self.trust.lock().unwrap().update_from_hello(&peer.to_string(), hello) {
            Ok(c) => c,
            Err(e) => {
                self.ev.warn(format!("saving hello details failed: {e:#}"));
                false
            }
        };
        if changed {
            self.emit_paired();
            self.phone_apps_refresh(Some(peer));
        }
    }

    /// Adds a ready session and returns the sessions that lost the tie-break.
    fn register_session(&self, s: &Arc<Session>) -> Vec<Arc<Session>> {
        s.mark_ready();
        let mut peers = self.peers.lock().unwrap();
        let pc = peers.entry(s.peer).or_default();
        let mut all: Vec<Arc<Session>> = pc.sessions.drain(..).filter(|x| x.is_alive()).collect();
        all.push(s.clone());
        let mut winner = all.remove(0);
        let mut losers = vec![];
        for cand in all {
            let a = Candidate { dialed_by_me: winner.outgoing, ready_at_ms: winner.ready_at() };
            let b = Candidate { dialed_by_me: cand.outgoing, ready_at_ms: cand.ready_at() };
            match tiebreak::choose(self.id.as_bytes(), s.peer.as_bytes(), a, b) {
                Keep::First => losers.push(cand),
                Keep::Second => losers.push(std::mem::replace(&mut winner, cand)),
            }
        }
        pc.sessions = vec![winner];
        pc.backoff.reset();
        pc.went_silent = false;
        pc.next_attempt = None;
        pc.last_seen = Some(now_ms());
        pc.last_path = net::selected_path(&s.conn).map(|p| p.0);
        losers
    }

    fn watch_paths(self: &Arc<Self>, s: &Arc<Session>) {
        let mut events = s.conn.path_events();
        let inner = self.clone();
        let s = s.clone();
        tokio::spawn(async move {
            while let Some(ev) = events.next().await {
                // Any path event can change the addresses the device is reachable at.
                if !matches!(ev, PathEvent::Selected { .. }) {
                    inner.note_addresses_changed(&s.peer);
                }
                if let PathEvent::Selected { remote_addr, .. } = ev {
                    let kind = if remote_addr.is_relay() { PathKind::Relay } else { PathKind::Direct };
                    inner.ev.debug(format!("[path {}] selected {kind:?} {remote_addr:?}", short(&s.peer)));
                    let changed = {
                        let mut peers = inner.peers.lock().unwrap();
                        match peers.get_mut(&s.peer) {
                            Some(pc) if pc.sessions.iter().any(|x| Arc::ptr_eq(x, &s)) && pc.last_path != Some(kind) => {
                                pc.last_path = Some(kind);
                                true
                            }
                            _ => false,
                        }
                    };
                    if changed {
                        inner.emit_paired();
                    } else {
                        inner.note_addresses_changed(&s.peer);
                    }
                }
            }
        });
    }

    /// Looks for sessions whose device stopped answering (see the module documentation).
    fn check_liveness(self: &Arc<Self>) {
        for s in self.live_sessions() {
            let Some(silent) = s.silent_for() else { continue };
            if silent < SILENCE_SUSPECT || !s.start_probe() {
                continue;
            }
            let inner = self.clone();
            tokio::spawn(async move {
                let tag = short(&s.peer);
                match tokio::time::timeout(SILENCE_CONFIRM, s.ping()).await {
                    Ok(Ok(_)) => {
                        inner.ev.debug(format!("[conn {tag}] quiet for {} s but answered a ping", silent.as_secs()));
                        s.end_probe();
                    }
                    _ if s.is_alive() => {
                        inner.ev.info(format!(
                            "[conn {tag}] nothing received for {} s and no answer to a ping; showing it offline",
                            silent.as_secs() + SILENCE_CONFIRM.as_secs()
                        ));
                        if let Some(pc) = inner.peers.lock().unwrap().get_mut(&s.peer) {
                            pc.went_silent = true;
                        }
                        s.conn.close(VarInt::from_u32(close::OK), b"no answer");
                    }
                    _ => {}
                }
            });
        }
    }
    async fn session_reader(self: Arc<Self>, s: Arc<Session>, mut r: Reader, first: Option<Envelope>) {
        let tag = short(&s.peer);
        let mut pending = first;
        let end: String = loop {
            let m = match pending.take() {
                Some(m) => m,
                None => match r.recv().await {
                    Ok(Some(m)) => m,
                    Ok(None) => break "the other device finished the stream".into(),
                    Err(e) => break format!("{e:#}"),
                },
            };
            if !m.ty.starts_with("pair.") && !self.is_trusted(&s.peer) {
                self.reject_unpaired(&s.conn, &tag, &m.ty);
                break "the device is no longer paired".into();
            }
            if let Some(pc) = self.peers.lock().unwrap().get_mut(&s.peer) {
                pc.last_seen = Some(now_ms());
            }
            match m.ty.as_str() {
                msg::HELLO => {
                    let info = hello_info(&m);
                    self.ev.debug(format!("[{tag}] hub.hello from '{}'", info.name));
                    if !s.deliver_first_hello(info.clone()) {
                        self.apply_hello(&s.peer, &info);
                    }
                }
                msg::PING => {
                    if let Err(e) = s.reply(msg::PONG, json!({}), m.id).await {
                        break format!("sending pong: {e:#}");
                    }
                }
                msg::PONG => {
                    if let Some(re) = m.re {
                        s.pong(re);
                    }
                }
                msg::STATUS_UPDATE => self.on_status_update(&s.peer, &m),
                msg::PAIR_REVOKE => {
                    self.on_revoke(&s.peer);
                    s.close_gracefully(close::OK, "unpaired").await;
                    break "the other device unpaired this one".into();
                }
                other if other.starts_with("pair.") || other.starts_with("hub.") => {
                    self.ev.debug(format!("[{tag}] ignoring {other}"))
                }
                // Capability messages (`<capability>.<action>`): checked and handed to the module.
                _ => self.route(&s, m).await,
            }
        };
        // Close our side cleanly: finish the stream; the dialling side closes the connection.
        if s.is_alive() {
            s.finish_stream().await;
            if s.outgoing {
                s.conn.close(VarInt::from_u32(close::OK), b"done");
            } else {
                let s2 = s.clone();
                tokio::spawn(async move {
                    let _ = tokio::time::timeout(Duration::from_secs(5), s2.conn.closed()).await;
                    s2.conn.close(VarInt::from_u32(close::OK), b"done");
                });
            }
        }
        self.on_session_end(&s, &end);
    }

    fn on_session_end(&self, s: &Arc<Session>, end: &str) {
        let tag = short(&s.peer);
        let reason = format!("{end}; {}", close_description(&s.conn));
        if peer_close_code(&s.conn) == Some(close::NOT_PAIRED) && self.is_trusted(&s.peer) {
            self.ev.warn(format!("[conn {tag}] the other device no longer has this device paired; removing it"));
            self.remove_trust(&s.peer);
        }
        let (was_registered, now_offline) = {
            let mut peers = self.peers.lock().unwrap();
            match peers.get_mut(&s.peer) {
                Some(pc) => {
                    let before = pc.sessions.len();
                    pc.sessions.retain(|x| !Arc::ptr_eq(x, s) && x.is_alive());
                    let was = pc.sessions.len() != before || s.ready_at() > 0;
                    let offline = pc.sessions.is_empty();
                    if offline && was {
                        pc.last_seen = Some(now_ms());
                        pc.last_path = None;
                        pc.backoff.reset();
                        let delay = REDIAL_AFTER_LOSS
                            + if tiebreak::should_delay_dial(self.id.as_bytes(), s.peer.as_bytes()) {
                                tiebreak::HIGHER_ID_DIAL_DELAY
                            } else {
                                Duration::ZERO
                            };
                        pc.next_attempt = Some(Instant::now() + delay);
                    }
                    (was, offline)
                }
                None => (false, true),
            }
        };
        if was_registered {
            self.ev.info(format!("[conn {tag}] session ended: {reason}"));
        }
        if was_registered && now_offline {
            self.emit_paired();
            self.wake.notify_one();
            self.on_peer_lost(&s.peer);
            self.activity_offline(&s.peer);
        }
    }

    pub fn live_session(&self, id: &EndpointId) -> Option<Arc<Session>> {
        self.peers.lock().unwrap().get(id).and_then(|pc| pc.live())
    }

    pub fn live_sessions(&self) -> Vec<Arc<Session>> {
        self.peers.lock().unwrap().values().filter_map(|pc| pc.live()).collect()
    }

    pub fn session_count(&self, id: &str) -> usize {
        let Ok(id) = id.parse::<EndpointId>() else { return 0 };
        self.peers.lock().unwrap().get(&id).map(|pc| pc.sessions.iter().filter(|s| s.is_alive()).count()).unwrap_or(0)
    }

    pub async fn close_all_sessions(&self, reason: &str) {
        let all: Vec<Arc<Session>> =
            self.peers.lock().unwrap().values_mut().flat_map(|pc| pc.sessions.drain(..)).collect();
        let mut closing = tokio::task::JoinSet::new();
        for s in all {
            let reason = reason.to_string();
            closing.spawn(async move { s.close_gracefully(close::OK, &reason).await });
        }
        while closing.join_next().await.is_some() {}
    }

    pub async fn send_hello_to_all(&self) {
        let body = self.hello_body();
        for s in self.live_sessions() {
            if let Err(e) = s.send(msg::HELLO, body.clone()).await {
                self.ev.debug(format!("[{}] sending hello failed: {e:#}", short(&s.peer)));
            }
        }
    }

    // ---------- the paired list ----------

    pub fn paired_list(&self) -> Vec<PairedDevice> {
        self.paired_snapshot(false)
    }

    /// The IP addresses the core knows for a paired device right now, as strings: those of the
    /// live connection's paths (not relay) and those local discovery lists for it. IPv4 first,
    /// each family in ascending order, no duplicates. Empty when unknown.
    fn device_addresses(live: Option<&Arc<Session>>, nearby: &[IpAddr]) -> Vec<String> {
        let mut ips: Vec<IpAddr> = nearby.to_vec();
        if let Some(s) = live {
            ips.extend(net::path_ips(&s.conn));
        }
        ips.sort_by_key(|ip| (ip.is_ipv6(), *ip));
        ips.dedup();
        ips.into_iter().map(|ip| ip.to_string()).collect()
    }

    /// The paired list. With `record`, the addresses it carries are remembered as what the
    /// shell holds (the caller is about to emit it).
    pub fn paired_snapshot(&self, record: bool) -> Vec<PairedDevice> {
        let records = self.trust.lock().unwrap().all().to_vec();
        let nearby_ips: HashMap<EndpointId, Vec<IpAddr>> =
            self.nearby.lock().unwrap().iter().map(|(k, e)| (*k, e.current_ips())).collect();
        let mut peers = self.peers.lock().unwrap();
        let mut published: Vec<(EndpointId, Vec<String>)> = vec![];
        let mut out: Vec<PairedDevice> = records
            .into_iter()
            .map(|r| {
                let eid = r.id.parse::<EndpointId>().ok();
                let pc = eid.and_then(|id| peers.get(&id));
                let live = pc.and_then(|pc| pc.live());
                let addresses = Self::device_addresses(
                    live.as_ref(),
                    eid.and_then(|id| nearby_ips.get(&id)).map(|v| v.as_slice()).unwrap_or(&[]),
                );
                if record && let Some(id) = eid {
                    published.push((id, addresses.clone()));
                }
                let path = live.as_ref().and_then(|s| net::selected_path(&s.conn));
                let state = if live.is_some() {
                    ConnectionState::Online
                } else if pc.is_some_and(|pc| pc.dialing && pc.connecting_visible) {
                    ConnectionState::Connecting
                } else {
                    ConnectionState::Offline
                };
                PairedDevice {
                    id: r.id,
                    name: r.name,
                    device_type: r.device_type,
                    platform: r.platform,
                    paired_at: r.paired_at,
                    state,
                    path: live.as_ref().map(|_| path.as_ref().map(|p| p.0).unwrap_or(PathKind::Direct)),
                    rtt_ms: path.as_ref().map(|p| (p.2 * 10.0).round() / 10.0),
                    last_seen: if live.is_some() { Some(now_ms()) } else { pc.and_then(|pc| pc.last_seen) },
                    status: pc.and_then(|pc| pc.status.clone()),
                    capabilities: r.capabilities,
                    disabled_capabilities: r.disabled_capabilities,
                    addresses,
                    model: r.model,
                }
            })
            .collect();
        for (id, addrs) in published {
            peers.entry(id).or_default().published_addrs = addrs;
        }
        out.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        out
    }

    /// A paired device's addresses may have changed (discovery, a path opened or closed). Sends
    /// `paired_changed` with the new ones, but not more often than `ADDR_EMIT_INTERVAL`: a change
    /// that comes too soon is sent by the manager's next tick after the interval.
    pub fn note_addresses_changed(&self, id: &EndpointId) {
        if !self.is_trusted(id) {
            return;
        }
        let nearby = self.nearby_ips(id);
        let live = self.live_session(id);
        let now = Self::device_addresses(live.as_ref(), &nearby);
        let published = self.peers.lock().unwrap().get(id).map(|pc| pc.published_addrs.clone()).unwrap_or_default();
        if now == published {
            return;
        }
        let send_now = {
            let mut at = self.addr_emit.lock().unwrap();
            let due = at.last.is_none_or(|t| t.elapsed() >= ADDR_EMIT_INTERVAL);
            at.pending = !due;
            due
        };
        if send_now {
            self.emit_paired();
        }
    }

    pub fn note_all_addresses_changed(&self) {
        let ids: Vec<EndpointId> =
            self.trust.lock().unwrap().all().iter().filter_map(|d| d.id.parse().ok()).collect();
        for id in ids {
            self.note_addresses_changed(&id);
        }
    }

    /// Sends the `paired_changed` that `note_addresses_changed` held back, once allowed.
    fn flush_pending_addresses(&self) {
        let due = {
            let at = self.addr_emit.lock().unwrap();
            at.pending && at.last.is_none_or(|t| t.elapsed() >= ADDR_EMIT_INTERVAL)
        };
        if due {
            self.emit_paired();
        }
    }

    pub fn set_capability_enabled(&self, device_id: &str, capability: &str, enabled: bool) -> Result<()> {
        let id = parse_id(device_id)?;
        if capability.trim().is_empty() {
            return Err(CoreError::invalid("capability_id must not be empty"));
        }
        let changed = self
            .trust
            .lock()
            .unwrap()
            .set_capability_enabled(&id.to_string(), capability, enabled)
            .map_err(CoreError::storage)?
            .ok_or_else(|| CoreError::not_found("that device is not paired"))?;
        if changed {
            self.ev.info(format!("[{}] capability '{capability}' {}", short(&id), if enabled { "enabled" } else { "disabled" }));
            if !enabled && capability == status::CAPABILITY_ID
                && let Some(pc) = self.peers.lock().unwrap().get_mut(&id)
            {
                pc.status = None;
            }
            self.emit_paired();
            self.phone_apps_refresh(Some(&id));
        }
        Ok(())
    }

    // ---------- ping ----------

    pub async fn ping(self: Arc<Self>, device_id: &str) -> Result<PingResult> {
        let id = parse_id(device_id)?;
        if !self.is_trusted(&id) {
            return Err(CoreError::not_found("that device is not paired"));
        }
        let mut reused = true;
        for attempt in 0..2 {
            let s = match self.live_session(&id) {
                Some(s) => s,
                None => {
                    reused = false;
                    self.trigger_dial(id, false);
                    self.wait_for_session(&id, CONNECT_TIMEOUT + HELLO_TIMEOUT)
                        .await
                        .ok_or_else(|| CoreError::Unreachable("could not connect to the device".into()))?
                }
            };
            match s.ping().await {
                Ok(rtt) => {
                    let path = net::selected_path(&s.conn).map(|p| p.0).unwrap_or(PathKind::Direct);
                    let rtt_ms = (rtt.as_secs_f64() * 10_000.0).round() / 10.0;
                    self.ev.info(format!("[ping {}] {rtt_ms} ms {path:?}{}", short(&id), if reused { "" } else { " (new connection)" }));
                    return Ok(PingResult { rtt_ms, path });
                }
                Err(e) => {
                    self.ev.info(format!("[ping {}] failed: {e:#}", short(&id)));
                    // A reused session can be dead without iroh noticing yet: drop it, redial once.
                    s.conn.close(VarInt::from_u32(close::OK), b"ping failed");
                    if let Some(pc) = self.peers.lock().unwrap().get_mut(&id) {
                        pc.sessions.retain(|x| !Arc::ptr_eq(x, &s));
                    }
                    if !reused || attempt == 1 {
                        return Err(CoreError::Unreachable(format!("{e:#}")));
                    }
                }
            }
        }
        Err(CoreError::Unreachable("no reply".into()))
    }

    async fn wait_for_session(&self, id: &EndpointId, limit: Duration) -> Option<Arc<Session>> {
        let deadline = Instant::now() + limit;
        let mut saw_dial = false;
        loop {
            if let Some(s) = self.live_session(id) {
                return Some(s);
            }
            let dialing = self.peers.lock().unwrap().get(id).is_some_and(|pc| pc.dialing);
            if dialing {
                saw_dial = true;
            } else if saw_dial {
                // The attempt finished; an incoming connection may still have won meanwhile.
                return self.live_session(id);
            }
            if Instant::now() >= deadline {
                return None;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    // ---------- unpairing ----------

    /// Removes a device from the trust list and drops its connection state.
    pub fn remove_trust(&self, id: &EndpointId) -> bool {
        let removed = match self.trust.lock().unwrap().remove(&id.to_string()) {
            Ok(r) => r,
            Err(e) => {
                self.ev.error(format!("saving the paired list failed: {e:#}"));
                false
            }
        };
        if removed {
            self.peers.lock().unwrap().remove(id);
            self.record_activity("unpaired", Some(id), &[]);
            self.emit_paired();
            self.emit_nearby();
            self.phone_apps_refresh(Some(id));
        }
        removed
    }

    fn on_revoke(&self, peer: &EndpointId) {
        if self.remove_trust(peer) {
            self.ev.warn(format!("[{}] the other device unpaired this one (pair.revoke)", short(peer)));
        }
    }

    pub async fn unpair(self: Arc<Self>, device_id: &str) -> Result<()> {
        let id = parse_id(device_id)?;
        let sessions: Vec<Arc<Session>> =
            self.peers.lock().unwrap().get(&id).map(|pc| pc.sessions.clone()).unwrap_or_default();
        if !self.remove_trust(&id) {
            return Err(CoreError::not_found("that device is not paired"));
        }
        self.ev.info(format!("[{}] unpaired", short(&id)));
        let live: Vec<Arc<Session>> = sessions.into_iter().filter(|s| s.is_alive()).collect();
        if live.is_empty() {
            // Tell it when it is reachable now; otherwise it finds out from close code 1 the
            // next time it dials this device.
            tokio::spawn(async move {
                match tokio::time::timeout(Duration::from_secs(10), self.deliver_revoke(id)).await {
                    Ok(Ok(())) => self.ev.info(format!("[{}] pair.revoke delivered", short(&id))),
                    Ok(Err(e)) => self.ev.info(format!("[{}] pair.revoke not delivered now: {e:#}", short(&id))),
                    Err(_) => self.ev.info(format!("[{}] pair.revoke not delivered now: unreachable", short(&id))),
                }
            });
        } else {
            for s in live {
                if let Err(e) = s.send(msg::PAIR_REVOKE, json!({})).await {
                    self.ev.debug(format!("sending pair.revoke failed: {e:#}"));
                }
                s.close_gracefully(close::OK, "unpaired").await;
            }
        }
        Ok(())
    }

    async fn deliver_revoke(&self, id: EndpointId) -> anyhow::Result<()> {
        let net = self.net()?;
        let conn = net.ep.connect(net::dial_addr(id, &self.nearby_addrs(&id)), ALPN).await?;
        let (send, _recv) = conn.open_bi().await?;
        let mut w = crate::protocol::Writer::new(send);
        w.send(msg::PAIR_REVOKE, json!({}), None).await?;
        w.finish().await;
        conn.close(VarInt::from_u32(close::OK), b"unpaired");
        Ok(())
    }

    // ---------- network changes ----------

    pub async fn network_changed(self: Arc<Self>) {
        self.ev.info("network change reported");
        let Ok(net) = self.net() else { return };
        net.ep.network_change().await;
        // Rebuilds mDNS only if the LAN interfaces changed.
        if let Err(e) = self.refresh_lan(&net, "network change reported") {
            self.ev.warn(format!("[mdns] rebuild failed: {e}"));
        }
        // Sessions may have died with the old network: check each with a ping.
        for s in self.live_sessions() {
            let inner = self.clone();
            tokio::spawn(async move {
                if let Err(e) = s.ping().await {
                    inner.ev.info(format!("[conn {}] no answer after the network change ({e:#}); reconnecting", short(&s.peer)));
                    s.close_gracefully(close::OK, "network changed").await;
                }
            });
        }
        self.trigger_all_dials(false);
    }

    // ---------- incoming connections ----------

    pub async fn accept_loop(self: Arc<Self>, net: Arc<Net>) {
        while let Some(incoming) = net.ep.accept().await {
            let inner = self.clone();
            tokio::spawn(async move {
                match incoming.await {
                    Ok(conn) => {
                        if let Err(e) = inner.handle_incoming(conn).await {
                            inner.ev.info(format!("[in] {e:#}"));
                        }
                    }
                    Err(e) => inner.ev.debug(format!("[in] handshake failed: {e:#}")),
                }
            });
        }
    }

    async fn handle_incoming(self: &Arc<Self>, conn: Connection) -> anyhow::Result<()> {
        let peer = conn.remote_id();
        let tag = short(&peer);
        let trusted = self.is_trusted(&peer);
        self.ev.debug(format!("[in {tag}] connection, paired={trusted}, paths: {}", describe_paths(&conn)));
        let (send, recv) = tokio::time::timeout(HELLO_TIMEOUT, conn.accept_bi())
            .await
            .map_err(|_| anyhow!("{tag} opened no stream"))?
            .context("accepting the control stream")?;
        let mut r = Reader::new(recv);
        let first = match tokio::time::timeout(HELLO_TIMEOUT, r.recv()).await {
            Ok(Ok(Some(m))) => m,
            Ok(Ok(None)) => return Ok(()),
            Ok(Err(e)) => return Err(e),
            Err(_) => {
                conn.close(VarInt::from_u32(close::OK), b"no message");
                bail!("{tag} sent nothing");
            }
        };
        if !first.ty.starts_with("pair.") && !trusted {
            self.reject_unpaired(&conn, &tag, &first.ty);
            return Ok(());
        }
        match first.ty.as_str() {
            msg::PAIR_REQUEST => {
                self.clone().pairing_responder(conn, send, r, first).await;
                Ok(())
            }
            msg::PAIR_REVOKE => {
                self.on_revoke(&peer);
                let _ = tokio::time::timeout(Duration::from_secs(5), conn.closed()).await;
                Ok(())
            }
            msg::HELLO => {
                self.run_session(conn, send, r, Some(first), false).await?;
                Ok(())
            }
            other => {
                self.ev.info(format!("[in {tag}] unexpected first message {other}; closing"));
                conn.close(VarInt::from_u32(close::OK), b"unexpected message");
                Ok(())
            }
        }
    }

    fn reject_unpaired(&self, conn: &Connection, tag: &str, ty: &str) {
        self.ev.warn(format!("[in {tag}] refused: an unpaired device sent '{ty}'"));
        conn.close(VarInt::from_u32(close::NOT_PAIRED), b"not paired: only pair.* messages allowed");
    }
}

fn hello_info(m: &Envelope) -> HelloInfo {
    let body: HelloBody = serde_json::from_value(m.body.clone()).unwrap_or(HelloBody {
        name: m.str("name").to_string(),
        device_type: m.str("device_type").to_string(),
        platform: String::new(),
        app_version: String::new(),
        capabilities: vec![],
        model: None,
    });
    HelloInfo {
        name: body.name,
        device_type: DeviceType::parse_lenient(&body.device_type),
        platform: Platform::parse(&body.platform),
        capabilities: body.capabilities.iter().map(|c| c.to_capability()).collect(),
        model: body.model.map(|m| m.trim().chars().take(MAX_MODEL).collect::<String>()).filter(|m| !m.is_empty() && !m.chars().any(char::is_control)),
    }
}

pub(crate) fn parse_id(s: &str) -> Result<EndpointId> {
    let s = s.trim();
    if !crate::storage::trust::is_device_id(s) {
        return Err(CoreError::invalid(format!("not a device ID (64 lowercase hex characters): {s}")));
    }
    s.parse().map_err(|e| CoreError::invalid(format!("not a device ID: {e}")))
}
