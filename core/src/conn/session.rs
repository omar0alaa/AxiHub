//! A hub session: one QUIC connection to a paired device with its long-lived control stream.

use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Result, bail};
use iroh::{
    EndpointId,
    endpoint::{Connection, ConnectionError, SendStream, VarInt},
};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::{
    protocol::{Writer, msg},
    storage::trust::HelloInfo,
    time::now_ms,
};

pub const PING_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) struct Session {
    pub conn: Connection,
    pub peer: EndpointId,
    /// This device dialled the connection.
    pub outgoing: bool,
    /// When the hello completed (ms); 0 until then. Used by the tie-break.
    ready_at: AtomicU64,
    writer: tokio::sync::Mutex<Writer>,
    pongs: Mutex<HashMap<u64, oneshot::Sender<()>>>,
    hello_tx: Mutex<Option<oneshot::Sender<HelloInfo>>>,
    /// Liveness: the connection's received-datagram count when last read, and since when it
    /// has had that value.
    rx_seen: Mutex<(u64, Instant)>,
    /// A liveness ping is in flight.
    probing: AtomicBool,
}

impl Session {
    pub fn new(conn: Connection, send: SendStream, outgoing: bool) -> (Self, oneshot::Receiver<HelloInfo>) {
        let (tx, rx) = oneshot::channel();
        let peer = conn.remote_id();
        let s = Session {
            conn,
            peer,
            outgoing,
            ready_at: AtomicU64::new(0),
            writer: tokio::sync::Mutex::new(Writer::new(send)),
            pongs: Mutex::new(HashMap::new()),
            hello_tx: Mutex::new(Some(tx)),
            rx_seen: Mutex::new((0, Instant::now())),
            probing: AtomicBool::new(false),
        };
        (s, rx)
    }

    pub fn is_alive(&self) -> bool {
        self.conn.close_reason().is_none()
    }

    /// How long the connection has received nothing, based on its datagram counter. Reads the
    /// counter (cheap and local); `None` while something was received since the last call.
    pub fn silent_for(&self) -> Option<Duration> {
        let rx = self.conn.stats().udp_rx.datagrams;
        let mut seen = self.rx_seen.lock().unwrap();
        if rx != seen.0 {
            *seen = (rx, Instant::now());
            return None;
        }
        Some(seen.1.elapsed())
    }

    /// Marks a liveness ping as started; false if one is already running.
    pub fn start_probe(&self) -> bool {
        !self.probing.swap(true, Ordering::SeqCst)
    }

    /// The liveness ping was answered: start counting silence afresh.
    pub fn end_probe(&self) {
        let rx = self.conn.stats().udp_rx.datagrams;
        *self.rx_seen.lock().unwrap() = (rx, Instant::now());
        self.probing.store(false, Ordering::SeqCst);
    }

    pub fn ready_at(&self) -> u64 {
        self.ready_at.load(Ordering::Relaxed)
    }

    pub fn mark_ready(&self) {
        self.ready_at.store(now_ms(), Ordering::Relaxed);
    }

    /// Delivers the first hello to whoever waits for it. Returns false for later hellos.
    pub fn deliver_first_hello(&self, info: HelloInfo) -> bool {
        match self.hello_tx.lock().unwrap().take() {
            Some(tx) => {
                let _ = tx.send(info);
                true
            }
            None => false,
        }
    }

    pub async fn send(&self, ty: &str, body: Value) -> Result<u64> {
        self.writer.lock().await.send(ty, body, None).await
    }

    pub async fn reply(&self, ty: &str, body: Value, re: u64) -> Result<u64> {
        self.writer.lock().await.send(ty, body, Some(re)).await
    }

    /// Sends `hub.ping`; the receiver fires when the matching `hub.pong` arrives.
    pub async fn send_ping(&self) -> Result<(Instant, oneshot::Receiver<()>)> {
        let mut w = self.writer.lock().await;
        let (tx, rx) = oneshot::channel();
        let id = w.peek_id();
        self.pongs.lock().unwrap().insert(id, tx);
        let at = Instant::now();
        w.send(msg::PING, json!({ "t_ms": now_ms() }), None).await?;
        Ok((at, rx))
    }

    pub fn pong(&self, re: u64) {
        if let Some(tx) = self.pongs.lock().unwrap().remove(&re) {
            let _ = tx.send(());
        }
    }

    pub async fn ping(&self) -> Result<Duration> {
        let (at, rx) = self.send_ping().await?;
        match tokio::time::timeout(PING_TIMEOUT, rx).await {
            Ok(Ok(())) => Ok(at.elapsed()),
            Ok(Err(_)) => bail!("the session ended before the reply"),
            Err(_) => bail!("no reply within {} s", PING_TIMEOUT.as_secs()),
        }
    }

    /// Finishes the control stream, waits for the acknowledgement, then closes the connection.
    /// Closing straight after a send can lose the last message (spike S1).
    pub async fn close_gracefully(&self, code: u32, reason: &str) {
        if self.is_alive() {
            self.writer.lock().await.finish().await;
        }
        self.conn.close(VarInt::from_u32(code), reason.as_bytes());
    }

    /// Finishes our side of the stream without closing the connection (used when the peer
    /// ended the session and is the one to close).
    pub async fn finish_stream(&self) {
        if self.is_alive() {
            self.writer.lock().await.finish().await;
        }
    }
}

/// The application close code the *peer* sent, if it closed the connection.
pub fn peer_close_code(conn: &Connection) -> Option<u32> {
    match conn.close_reason()? {
        ConnectionError::ApplicationClosed(ac) => u32::try_from(ac.error_code.into_inner()).ok(),
        _ => None,
    }
}

/// A short description of why the connection closed.
pub fn close_description(conn: &Connection) -> String {
    match conn.close_reason() {
        None => "open".into(),
        Some(ConnectionError::ApplicationClosed(ac)) => {
            format!("closed by the other device (code {}, {})", ac.error_code, String::from_utf8_lossy(&ac.reason))
        }
        Some(ConnectionError::LocallyClosed) => "closed by this device".into(),
        Some(ConnectionError::TimedOut) => "timed out (no answer for the idle timeout)".into(),
        Some(e) => e.to_string(),
    }
}
