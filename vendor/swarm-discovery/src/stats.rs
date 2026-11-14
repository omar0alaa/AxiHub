//! AxiHub patch: counters that show whether a discoverer is still sending and receiving.
//!
//! Upstream gives no way to see from the outside that a discoverer has gone quiet: send errors
//! are only traced, and a sender that is held back by the response suppression (or stuck) looks
//! exactly like a healthy one. These counters are cheap atomics updated by the sender, the
//! receivers and the updater, and read by the application through [`Stats::snapshot`].

use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

/// Live counters of one discoverer. Shared between its actors and the application.
#[derive(Debug, Default)]
pub struct Stats {
    queries_sent: AtomicU64,
    responses_sent: AtomicU64,
    forced_responses: AtomicU64,
    suppressed_responses: AtomicU64,
    send_failures: AtomicU64,
    send_timeouts: AtomicU64,
    queries_received: AtomicU64,
    responses_received: AtomicU64,
    own_responses_heard: AtomicU64,
    peers_expired: AtomicU64,
    swarm_size: AtomicUsize,
    muted: AtomicBool,
    receive_loss: AtomicU8,
    times: Mutex<Times>,
}

#[derive(Debug, Default)]
struct Times {
    started: Option<Instant>,
    last_sent: Option<Instant>,
    last_received: Option<Instant>,
    last_error: Option<String>,
    stopped: Option<String>,
}

/// A copy of [`Stats`] at one moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatsSnapshot {
    /// Queries this discoverer sent (counted once per query, whatever the number of interfaces).
    pub queries_sent: u64,
    /// Responses (announcements of this peer) sent.
    pub responses_sent: u64,
    /// Responses sent although enough other peers had answered (the announcement floor).
    pub forced_responses: u64,
    /// Rounds in which this peer stayed quiet because enough other peers had answered.
    pub suppressed_responses: u64,
    /// Messages that could not be sent on any socket.
    pub send_failures: u64,
    /// Socket sends that did not complete within the send timeout.
    pub send_timeouts: u64,
    /// Queries received for this service (including this peer's own, looped back).
    pub queries_received: u64,
    /// Responses from other peers received.
    pub responses_received: u64,
    /// This peer's own responses received back through multicast loopback.
    pub own_responses_heard: u64,
    /// Peers the updater dropped because they had not answered for their grace period.
    pub peers_expired: u64,
    /// Peers currently known to the updater (including this one once it has heard itself).
    pub swarm_size: usize,
    /// Time since the discoverer started.
    pub age: Duration,
    /// Time since the last successful send, if any.
    pub since_last_sent: Option<Duration>,
    /// Time since the last packet for this service was received, if any.
    pub since_last_received: Option<Duration>,
    /// The most recent send error.
    pub last_error: Option<String>,
    /// Set when one of the discoverer's actors stopped; the discoverer no longer works.
    pub stopped: Option<String>,
}

impl Stats {
    pub(crate) fn mark_started(&self) {
        self.times.lock().unwrap().started.get_or_insert_with(Instant::now);
    }

    pub(crate) fn query_sent(&self) {
        self.queries_sent.fetch_add(1, Ordering::Relaxed);
        self.times.lock().unwrap().last_sent = Some(Instant::now());
    }

    pub(crate) fn response_sent(&self, forced: bool) {
        self.responses_sent.fetch_add(1, Ordering::Relaxed);
        if forced {
            self.forced_responses.fetch_add(1, Ordering::Relaxed);
        }
        self.times.lock().unwrap().last_sent = Some(Instant::now());
    }

    pub(crate) fn response_suppressed(&self) {
        self.suppressed_responses.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn send_failed(&self) {
        self.send_failures.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn send_timed_out(&self) {
        self.send_timeouts.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn error(&self, e: String) {
        self.times.lock().unwrap().last_error = Some(e);
    }

    pub(crate) fn query_received(&self) {
        self.queries_received.fetch_add(1, Ordering::Relaxed);
        self.times.lock().unwrap().last_received = Some(Instant::now());
    }

    pub(crate) fn responses_received(&self, others: usize, own: bool) {
        self.responses_received.fetch_add(others as u64, Ordering::Relaxed);
        if own {
            self.own_responses_heard.fetch_add(1, Ordering::Relaxed);
        }
        self.times.lock().unwrap().last_received = Some(Instant::now());
    }

    pub(crate) fn peer_expired(&self) {
        self.peers_expired.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn set_swarm_size(&self, n: usize) {
        self.swarm_size.store(n, Ordering::Relaxed);
    }

    pub(crate) fn stopped(&self, why: String) {
        self.times.lock().unwrap().stopped.get_or_insert(why);
    }

    /// Test hook: while muted, the discoverer sends nothing (as if every send were lost), so
    /// an application can check that it notices a silent discoverer.
    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
    }

    /// Test hook: drop this percentage (0 to 100) of the received answers before they are
    /// processed, to imitate lossy multicast delivery (Wi-Fi power save, access points that
    /// drop multicast). 0, the default, drops nothing.
    pub fn set_receive_loss(&self, percent: u8) {
        self.receive_loss.store(percent.min(100), Ordering::Relaxed);
    }

    pub(crate) fn drops_response(&self) -> bool {
        use rand::RngExt;
        let p = self.receive_loss.load(Ordering::Relaxed);
        p > 0 && rand::rng().random_range(0..100u8) < p
    }

    pub(crate) fn is_muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    pub fn snapshot(&self) -> StatsSnapshot {
        let t = self.times.lock().unwrap();
        let since = |i: Option<Instant>| i.map(|i| i.elapsed());
        StatsSnapshot {
            queries_sent: self.queries_sent.load(Ordering::Relaxed),
            responses_sent: self.responses_sent.load(Ordering::Relaxed),
            forced_responses: self.forced_responses.load(Ordering::Relaxed),
            suppressed_responses: self.suppressed_responses.load(Ordering::Relaxed),
            send_failures: self.send_failures.load(Ordering::Relaxed),
            send_timeouts: self.send_timeouts.load(Ordering::Relaxed),
            queries_received: self.queries_received.load(Ordering::Relaxed),
            responses_received: self.responses_received.load(Ordering::Relaxed),
            own_responses_heard: self.own_responses_heard.load(Ordering::Relaxed),
            peers_expired: self.peers_expired.load(Ordering::Relaxed),
            swarm_size: self.swarm_size.load(Ordering::Relaxed),
            age: since(t.started).unwrap_or_default(),
            since_last_sent: since(t.last_sent),
            since_last_received: since(t.last_received),
            last_error: t.last_error.clone(),
            stopped: t.stopped.clone(),
        }
    }
}
