//! Pairing sessions, offers and the rules around incoming requests.
//!
//! - Confirmation-code requests are considered only while pairing is open
//!   (`set_pairing_open(true)`, while the shell's pairing screen is visible).
//! - Token requests are considered only while an offer exists (`create_pairing_offer`, valid two
//!   minutes, single use, cancelled after three wrong proofs).
//! - Every incoming request is rate-limited per requesting key (one per 3 s), and at most three
//!   incoming sessions wait for the user at once. Refused requests never reach the user.
//! - Every session ends within 90 s; one nobody answered ends as `expired`.
//! - Each stage change is sent as `pairing_changed` with the whole session.

pub mod crypto;
mod flow;
pub mod ratelimit;

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use iroh::EndpointId;
use tokio::sync::oneshot;

use self::ratelimit::RateLimiter;
use crate::{
    error::{CoreError, Result},
    hub::Inner,
    time::now_secs,
    types::*,
};

pub const SESSION_TIMEOUT: Duration = Duration::from_secs(90);
pub const OFFER_LIFETIME: Duration = Duration::from_secs(120);
pub const RATE_LIMIT: Duration = Duration::from_secs(3);
pub const MAX_PENDING_INCOMING: usize = 3;
const KEEP_FINISHED: Duration = Duration::from_secs(300);

pub(crate) struct Offer {
    pub secret: [u8; 16],
    /// Unix seconds.
    pub expires: u64,
    pub failures: u32,
}

pub(crate) struct PairingEntry {
    pub info: PairingSession,
    /// Both ends of the user's answer exist from the start, so an answer given the moment the
    /// `awaiting_confirmation` event arrives is never lost.
    pub answer: Option<oneshot::Sender<bool>>,
    pub answer_rx: Option<oneshot::Receiver<bool>>,
    /// `cancel_pairing` fires this; the flow takes the receiver when it starts.
    pub cancel: Option<oneshot::Sender<()>>,
    pub cancel_rx: Option<oneshot::Receiver<()>>,
    pub finished_at: Option<Instant>,
}

pub(crate) struct PairingState {
    pub open: bool,
    pub offer: Option<Offer>,
    pub sessions: HashMap<String, PairingEntry>,
    pub limiter: RateLimiter<EndpointId>,
}

impl PairingState {
    pub fn new() -> Self {
        PairingState { open: false, offer: None, sessions: HashMap::new(), limiter: RateLimiter::new(RATE_LIMIT, 256) }
    }

    pub fn pending_incoming(&self) -> usize {
        self.sessions
            .values()
            .filter(|e| e.finished_at.is_none() && e.info.direction == PairingDirection::Incoming)
            .count()
    }
}

impl Inner {
    pub fn set_pairing_open(&self, open: bool) {
        let changed = {
            let mut p = self.pairing.lock().unwrap();
            std::mem::replace(&mut p.open, open) != open
        };
        if changed {
            self.ev.info(format!("[pair] incoming pairing requests {}", if open { "accepted (pairing open)" } else { "refused (pairing closed)" }));
        }
    }

    pub fn create_offer(&self) -> PairingOffer {
        let secret: [u8; 16] = rand::random();
        let expires = now_secs() + OFFER_LIFETIME.as_secs();
        self.pairing.lock().unwrap().offer = Some(Offer { secret, expires, failures: 0 });
        let token = crypto::Token { id: self.id, secret: secret.to_vec(), expires, name: self.device_name() };
        self.ev.info(format!("[pair] pairing offer created, valid {} s", OFFER_LIFETIME.as_secs()));
        PairingOffer { token: token.format(), expires_at: expires * 1000 }
    }

    pub fn cancel_offer(&self) {
        if self.pairing.lock().unwrap().offer.take().is_some() {
            self.ev.info("[pair] pairing offer cancelled");
        }
    }

    /// Registers a new session and announces it.
    pub(crate) fn new_pairing(
        &self,
        peer: PeerInfo,
        direction: PairingDirection,
        method: PairingMethod,
        stage: PairingStage,
    ) -> PairingSession {
        let session_id = crypto::HEX.encode(&rand::random::<[u8; 8]>());
        let expires_at = crate::time::now_ms() + SESSION_TIMEOUT.as_millis() as u64;
        let info = PairingSession {
            session_id: session_id.clone(),
            peer,
            direction,
            method,
            stage,
            code: None,
            error: None,
            expires_at,
        };
        let (tx, rx) = oneshot::channel();
        let (cancel, cancel_rx) = oneshot::channel();
        self.pairing.lock().unwrap().sessions.insert(
            session_id,
            PairingEntry {
                info: info.clone(),
                answer: Some(tx),
                answer_rx: Some(rx),
                cancel: Some(cancel),
                cancel_rx: Some(cancel_rx),
                finished_at: None,
            },
        );
        self.ev.emit(HubEvent::PairingChanged(info.clone()));
        info
    }

    /// Changes a session and announces the new state. Finished sessions do not change again.
    pub(crate) fn update_pairing(&self, session_id: &str, f: impl FnOnce(&mut PairingSession)) {
        let snapshot = {
            let mut p = self.pairing.lock().unwrap();
            let Some(e) = p.sessions.get_mut(session_id) else { return };
            if e.finished_at.is_some() {
                return;
            }
            let before = e.info.clone();
            f(&mut e.info);
            if e.info.stage.is_final() {
                e.finished_at = Some(Instant::now());
                e.answer = None;
                e.answer_rx = None;
                e.cancel = None;
                e.cancel_rx = None;
            }
            if e.info == before {
                return;
            }
            e.info.clone()
        };
        self.ev.emit(HubEvent::PairingChanged(snapshot));
    }

    pub(crate) fn set_stage(&self, session_id: &str, stage: PairingStage) {
        self.update_pairing(session_id, |s| s.stage = stage);
    }

    /// The channel `confirm_pairing` answers on. Taken once per session; a second call gets a
    /// closed channel (read as "declined").
    pub(crate) fn wait_answer(&self, session_id: &str) -> oneshot::Receiver<bool> {
        self.pairing
            .lock()
            .unwrap()
            .sessions
            .get_mut(session_id)
            .and_then(|e| e.answer_rx.take())
            .unwrap_or_else(|| oneshot::channel().1)
    }

    /// Resolves when `cancel_pairing` is called for this session; never otherwise.
    pub(crate) fn cancelled(&self, session_id: &str) -> impl std::future::Future<Output = ()> + use<> {
        let rx = self.pairing.lock().unwrap().sessions.get_mut(session_id).and_then(|e| e.cancel_rx.take());
        async move {
            let fired = match rx {
                Some(rx) => rx.await.is_ok(),
                None => false,
            };
            if !fired {
                std::future::pending::<()>().await;
            }
        }
    }

    /// Stops a running session; it ends as `cancelled`.
    pub fn cancel_pairing(&self, session_id: &str) -> Result<()> {
        let tx = {
            let mut p = self.pairing.lock().unwrap();
            let e = p.sessions.get_mut(session_id).ok_or_else(|| CoreError::not_found("no such pairing session"))?;
            if e.finished_at.is_some() {
                return Err(CoreError::not_found(format!("the pairing session already ended ({:?})", e.info.stage)));
            }
            e.cancel.take()
        };
        if let Some(tx) = tx {
            let _ = tx.send(());
            self.ev.info(format!("[pair] session {session_id} cancelled by the user"));
        }
        Ok(())
    }

    pub fn pairing_open(&self) -> bool {
        self.pairing.lock().unwrap().open
    }

    /// Sessions that have not ended, oldest first.
    pub fn active_pairings(&self) -> Vec<PairingSession> {
        let mut v: Vec<PairingSession> = self
            .pairing
            .lock()
            .unwrap()
            .sessions
            .values()
            .filter(|e| e.finished_at.is_none())
            .map(|e| e.info.clone())
            .collect();
        v.sort_by_key(|s| s.expires_at);
        v
    }

    pub fn confirm_pairing(&self, session_id: &str, accept: bool) -> Result<()> {
        let tx = {
            let mut p = self.pairing.lock().unwrap();
            let e = p.sessions.get_mut(session_id).ok_or_else(|| CoreError::not_found("no such pairing session"))?;
            if e.finished_at.is_some() {
                return Err(CoreError::not_found(format!("the pairing session already ended ({:?})", e.info.stage)));
            }
            if e.info.stage != PairingStage::AwaitingConfirmation {
                return Err(CoreError::invalid(format!("the pairing session is not waiting for an answer ({:?})", e.info.stage)));
            }
            e.answer.take()
        };
        match tx {
            Some(tx) => {
                let _ = tx.send(accept);
                self.ev.info(format!("[pair] user {} session {session_id}", if accept { "accepted" } else { "declined" }));
                Ok(())
            }
            None => Err(CoreError::invalid("the pairing session is not waiting for an answer")),
        }
    }

    /// Forgets sessions that ended a while ago, and an expired offer.
    pub fn sweep_pairing(&self) {
        let mut p = self.pairing.lock().unwrap();
        p.sessions.retain(|_, e| e.finished_at.is_none_or(|t| t.elapsed() < KEEP_FINISHED));
        if p.offer.as_ref().is_some_and(|o| now_secs() > o.expires) {
            p.offer = None;
        }
    }

    pub(crate) fn remember(&self, peer: &EndpointId, name: &str, device_type: DeviceType, method: PairingMethod) -> anyhow::Result<()> {
        self.trust.lock().unwrap().add(&peer.to_string(), name, device_type, method, crate::time::now_ms())?;
        self.ev.info(format!("[pair] PAIRED with '{name}' {peer} ({method:?})"));
        let how = if method == PairingMethod::Code { "code" } else { "token" };
        self.record_activity("paired", Some(peer), &[("method", how.to_string())]);
        self.emit_paired();
        self.emit_nearby();
        Ok(())
    }
}
