//! The two pairing methods, in both roles. Wire messages and derivations are those of spikes
//! S1/S2 (`docs/04-protocol.md`), so the S2 test app can pair with this core.
//!
//! Confirmation code (initiator I, responder R):
//! 1. I → R `pair.request {method:"code", name, device_type}`
//! 2. R → I `pair.commit {name, device_type, commit: SHA256(Nr)}`
//! 3. I → R `pair.nonce {Ni}`; R → I `pair.nonce {Nr}`; I checks Nr against the commitment
//! 4. both show the code; each sends `pair.confirm {ok}` once its user answered
//! 5. both store the other's key when both said yes. I closes the connection.
//!
//! Token: I → R `pair.request {method:"token", name, device_type, proof}`; R checks the proof
//! against its offer, asks its user, and answers `pair.result {ok, name, device_type}` or
//! `pair.reject {reason}`.

use std::{sync::Arc, time::Instant};

use anyhow::{Context, anyhow, bail};
use iroh::{
    EndpointId, PublicKey,
    endpoint::{Connection, SendStream, Side, VarInt},
};
use serde_json::json;

use super::{MAX_PENDING_INCOMING, SESSION_TIMEOUT, crypto};
use crate::{
    conn::parse_id,
    error::{CoreError, Result},
    hub::Inner,
    net::{self, short},
    protocol::{ALPN, Envelope, Reader, Rejected, Writer, close, msg, reject},
    time::now_secs,
    types::*,
};

const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Paired,
    Declined { by_peer: bool },
}

/// How a flow ended.
enum FlowEnd {
    Done(anyhow::Result<Outcome>),
    Expired,
    Cancelled,
}

/// Closes the pairing connection with code 2 if the flow ends without closing it (an error or
/// the 90-second timeout dropping the future).
struct PairConn {
    conn: Connection,
    closed: bool,
}

impl PairConn {
    async fn close(&mut self, w: &mut Writer, ok: bool) {
        if self.conn.close_reason().is_none() {
            w.finish().await;
        }
        let code = if ok { close::OK } else { close::PAIRING_FAILED };
        self.conn.close(VarInt::from_u32(code), b"done");
        self.closed = true;
    }
}

impl Drop for PairConn {
    fn drop(&mut self) {
        if !self.closed {
            self.conn.close(VarInt::from_u32(close::PAIRING_FAILED), b"pairing ended");
        }
    }
}

/// (initiator, responder) keys of a connection.
fn roles(me: PublicKey, conn: &Connection) -> (PublicKey, PublicKey) {
    match conn.side() {
        Side::Client => (me, conn.remote_id()),
        Side::Server => (conn.remote_id(), me),
    }
}

fn hex_field(m: &Envelope, key: &str) -> anyhow::Result<Vec<u8>> {
    crypto::HEX.decode(m.str(key).as_bytes()).map_err(|e| anyhow!("bad '{key}' in {}: {e}", m.ty))
}

impl Inner {
    // ---------- initiator ----------

    pub fn pair_with_nearby(self: Arc<Self>, device_id: &str) -> Result<PairingSession> {
        let id = parse_id(device_id)?;
        if id == self.id {
            return Err(CoreError::invalid("cannot pair with this device itself"));
        }
        let entry = self.nearby_entry(&id).ok_or_else(|| CoreError::not_found("that device is not on the local network"))?;
        let peer = PeerInfo { id: id.to_string(), name: entry.name, device_type: entry.device_type };
        let session = self.new_pairing(peer, PairingDirection::Outgoing, PairingMethod::Code, PairingStage::Connecting);
        self.ev.info(format!("[pair] pairing by code with '{}' {}", session.peer.name, short(&id)));
        let sid = session.session_id.clone();
        tokio::spawn(async move {
            let end = self.run_limited(&sid, self.code_initiator(&sid, id)).await;
            self.finish_flow(&sid, id, end);
        });
        Ok(session)
    }

    pub fn accept_token(self: Arc<Self>, token: &str) -> Result<PairingSession> {
        let token = crypto::parse_token(token).map_err(|e| CoreError::invalid(format!("{e:#}")))?;
        if token.id == self.id {
            return Err(CoreError::invalid("this is this device's own pairing token"));
        }
        if token.is_expired(now_secs()) {
            return Err(CoreError::invalid("the pairing token has expired"));
        }
        let device_type = self.nearby_entry(&token.id).map(|e| e.device_type).unwrap_or(DeviceType::Desktop);
        let peer = PeerInfo { id: token.id.to_string(), name: token.name.clone(), device_type };
        let session = self.new_pairing(peer, PairingDirection::Outgoing, PairingMethod::Token, PairingStage::Connecting);
        self.ev.info(format!("[pair] pairing by token with '{}' {}", token.name, short(&token.id)));
        let sid = session.session_id.clone();
        let id = token.id;
        tokio::spawn(async move {
            let end = self.run_limited(&sid, self.token_initiator(&sid, token)).await;
            self.finish_flow(&sid, id, end);
        });
        Ok(session)
    }

    async fn open_pairing(&self, id: EndpointId) -> anyhow::Result<(PairConn, Writer, Reader)> {
        let net = self.net()?;
        let addrs = self.nearby_addrs(&id);
        let started = Instant::now();
        let conn = tokio::time::timeout(CONNECT_TIMEOUT, net.ep.connect(net::dial_addr(id, &addrs), ALPN))
            .await
            .map_err(|_| anyhow!("could not reach the device within {} s", CONNECT_TIMEOUT.as_secs()))?
            .context("connecting")?;
        self.ev.info(format!(
            "[pair] connected to {} in {} ms, paths: {}",
            short(&id),
            started.elapsed().as_millis(),
            net::describe_paths(&conn)
        ));
        let (send, recv) = conn.open_bi().await?;
        Ok((PairConn { conn, closed: false }, Writer::new(send), Reader::new(recv)))
    }

    async fn code_initiator(&self, sid: &str, id: EndpointId) -> anyhow::Result<Outcome> {
        let (mut pc, mut w, mut r) = self.open_pairing(id).await?;
        let result = async {
            let (ini, resp) = roles(self.id, &pc.conn);
            let exp = crypto::exporter(&pc.conn)?;
            let body = json!({"method": "code", "name": self.device_name(), "device_type": self.device_type.as_str()});
            w.send(msg::PAIR_REQUEST, body, None).await?;
            let commit_msg = r.expect(msg::PAIR_COMMIT).await?;
            let commit = hex_field(&commit_msg, "commit")?;
            let peer_name = commit_msg.str("name").to_string();
            let peer_type = DeviceType::parse_lenient(commit_msg.str("device_type"));
            self.update_pairing(sid, |s| {
                if !peer_name.is_empty() {
                    s.peer.name = peer_name.clone();
                }
                s.peer.device_type = peer_type;
            });
            let n_i: [u8; 16] = rand::random();
            w.send(msg::PAIR_NONCE, json!({"nonce": crypto::HEX.encode(&n_i)}), None).await?;
            let n_r = hex_field(&r.expect(msg::PAIR_NONCE).await?, "nonce")?;
            if crypto::commitment(&n_r) != commit {
                bail!("the other device's nonce does not match its commitment");
            }
            let code = crypto::six_digit_code(&exp, &ini, &resp, &n_i, &n_r);
            self.ev.info(format!("[pair] code {code} for '{peer_name}' {}", short(&id)));
            self.update_pairing(sid, |s| {
                s.code = Some(code.clone());
                s.stage = PairingStage::AwaitingConfirmation;
            });
            let outcome = self.confirm_exchange(sid, &mut w, &mut r).await?;
            if outcome == Outcome::Paired {
                self.remember(&id, &peer_name, peer_type, PairingMethod::Code)?;
            }
            Ok(outcome)
        }
        .await;
        pc.close(&mut w, matches!(result, Ok(Outcome::Paired))).await;
        result
    }

    async fn token_initiator(&self, sid: &str, token: crypto::Token) -> anyhow::Result<Outcome> {
        let id = token.id;
        let (mut pc, mut w, mut r) = self.open_pairing(id).await?;
        let result = async {
            let (ini, resp) = roles(self.id, &pc.conn);
            let proof = crypto::token_proof(&token.secret, &crypto::exporter(&pc.conn)?, &ini, &resp);
            let body = json!({"method": "token", "name": self.device_name(), "device_type": self.device_type.as_str(),
                              "proof": crypto::HEX.encode(&proof)});
            w.send(msg::PAIR_REQUEST, body, None).await?;
            self.set_stage(sid, PairingStage::WaitingForPeer);
            let res = r.expect(msg::PAIR_RESULT).await?;
            let name = match res.str("name") {
                "" => token.name.clone(),
                n => n.to_string(),
            };
            let device_type = DeviceType::parse_lenient(res.str("device_type"));
            self.update_pairing(sid, |s| {
                s.peer.name = name.clone();
                s.peer.device_type = device_type;
            });
            self.remember(&id, &name, device_type, PairingMethod::Token)?;
            Ok(Outcome::Paired)
        }
        .await;
        pc.close(&mut w, matches!(result, Ok(Outcome::Paired))).await;
        result
    }

    /// Both users answer; each side sends its `pair.confirm` as soon as its user has answered
    /// and stops early if the other side declines.
    async fn confirm_exchange(&self, sid: &str, w: &mut Writer, r: &mut Reader) -> anyhow::Result<Outcome> {
        let mut answer = self.wait_answer(sid);
        let peer_confirm = r.expect(msg::PAIR_CONFIRM);
        tokio::pin!(peer_confirm);
        let mut local: Option<bool> = None;
        let mut remote: Option<bool> = None;
        loop {
            tokio::select! {
                a = &mut answer, if local.is_none() => {
                    let ok = a.unwrap_or(false);
                    local = Some(ok);
                    w.send(msg::PAIR_CONFIRM, json!({"ok": ok}), None).await?;
                    if !ok {
                        return Ok(Outcome::Declined { by_peer: false });
                    }
                    if remote.is_none() {
                        self.set_stage(sid, PairingStage::WaitingForPeer);
                    }
                }
                m = &mut peer_confirm, if remote.is_none() => {
                    let ok = m?.bool("ok");
                    remote = Some(ok);
                    if !ok {
                        if local.is_none() {
                            let _ = w.send(msg::PAIR_CONFIRM, json!({"ok": false}), None).await;
                        }
                        return Ok(Outcome::Declined { by_peer: true });
                    }
                }
            }
            if local == Some(true) && remote == Some(true) {
                return Ok(Outcome::Paired);
            }
        }
    }

    /// Runs a flow until it finishes, the 90 s limit passes, or `cancel_pairing` stops it.
    /// A stopped flow is dropped; its `PairConn` closes the connection with code 2.
    async fn run_limited(&self, sid: &str, flow: impl std::future::Future<Output = anyhow::Result<Outcome>>) -> FlowEnd {
        let cancelled = self.cancelled(sid);
        tokio::select! {
            r = tokio::time::timeout(SESSION_TIMEOUT, flow) => match r {
                Ok(done) => FlowEnd::Done(done),
                Err(_) => FlowEnd::Expired,
            },
            _ = cancelled => FlowEnd::Cancelled,
        }
    }

    /// Ends a session with the stage its result calls for.
    fn finish_flow(&self, sid: &str, peer: EndpointId, end: FlowEnd) {
        let (stage, error) = match end {
            FlowEnd::Done(Ok(Outcome::Paired)) => (PairingStage::Paired, None),
            FlowEnd::Done(Ok(Outcome::Declined { by_peer: true })) => {
                (PairingStage::Declined, Some("declined on the other device".to_string()))
            }
            FlowEnd::Done(Ok(Outcome::Declined { by_peer: false })) => (PairingStage::Declined, None),
            FlowEnd::Done(Err(e)) => classify(&e),
            FlowEnd::Expired => (PairingStage::Expired, Some("nobody answered within 90 seconds".to_string())),
            FlowEnd::Cancelled => (PairingStage::Cancelled, None),
        };
        match &error {
            Some(e) if stage != PairingStage::Paired => self.ev.info(format!("[pair] {} with {}: {:?}: {e}", sid, short(&peer), stage)),
            _ => self.ev.info(format!("[pair] {} with {}: {:?}", sid, short(&peer), stage)),
        }
        self.update_pairing(sid, |s| {
            s.stage = stage;
            s.error = error;
        });
        if stage == PairingStage::Paired {
            self.trigger_dial(peer, true);
        }
    }

    // ---------- responder ----------

    pub async fn pairing_responder(self: Arc<Self>, conn: Connection, send: SendStream, mut r: Reader, req: Envelope) {
        let peer = conn.remote_id();
        let tag = short(&peer);
        let mut w = Writer::new(send);
        let method = match req.str("method") {
            "code" => Some(PairingMethod::Code),
            "token" => Some(PairingMethod::Token),
            _ => None,
        };
        let gate: std::result::Result<PairingMethod, &str> = {
            let mut p = self.pairing.lock().unwrap();
            match method {
                None => Err(reject::UNKNOWN_METHOD),
                Some(PairingMethod::Code) if !p.open => Err(reject::NOT_ACCEPTING),
                Some(PairingMethod::Token) if p.offer.is_none() => Err(reject::NO_OFFER),
                Some(m) => {
                    if !p.limiter.check(&peer, Instant::now()) {
                        Err(reject::RATE_LIMITED)
                    } else if p.pending_incoming() >= MAX_PENDING_INCOMING {
                        Err(reject::BUSY)
                    } else {
                        Ok(m)
                    }
                }
            }
        };
        // A token request with a wrong proof is refused before the user sees anything.
        let gate = match gate {
            Ok(PairingMethod::Token) => self.check_token(&conn, &req).map(|_| PairingMethod::Token),
            other => other,
        };
        let method = match gate {
            Ok(m) => m,
            Err(reason) => {
                self.ev.info(format!("[pair] refused a request from {tag} ('{}'): {reason}", req.str("name")));
                let _ = w.send(msg::PAIR_REJECT, json!({"reason": reason}), Some(req.id)).await;
                w.finish().await;
                let _ = tokio::time::timeout(std::time::Duration::from_secs(2), conn.closed()).await;
                conn.close(VarInt::from_u32(close::PAIRING_FAILED), b"pairing refused");
                return;
            }
        };
        let peer_info = PeerInfo {
            id: peer.to_string(),
            name: req.str("name").to_string(),
            device_type: DeviceType::parse_lenient(req.str("device_type")),
        };
        self.ev.info(format!("[pair] request from '{}' {tag} ({method:?})", peer_info.name));
        let first_stage = if method == PairingMethod::Code { PairingStage::Connecting } else { PairingStage::AwaitingConfirmation };
        let session = self.new_pairing(peer_info.clone(), PairingDirection::Incoming, method, first_stage);
        let sid = session.session_id;

        let flow = async {
            match method {
                PairingMethod::Code => self.code_responder(&sid, &conn, &mut w, &mut r, &req, &peer_info).await,
                PairingMethod::Token => self.token_responder(&sid, &conn, &mut w, &req, &peer_info).await,
            }
        };
        let end = self.run_limited(&sid, flow).await;
        let paired = matches!(end, FlowEnd::Done(Ok(Outcome::Paired)));
        match end {
            FlowEnd::Expired => {
                let _ = w.send(msg::PAIR_REJECT, json!({"reason": reject::EXPIRED}), Some(req.id)).await;
            }
            FlowEnd::Cancelled => {
                let _ = w.send(msg::PAIR_REJECT, json!({"reason": reject::CANCELLED}), Some(req.id)).await;
            }
            FlowEnd::Done(_) => {}
        }
        self.finish_flow(&sid, peer, end);
        // The initiator closes the connection; give our last messages time to arrive.
        w.finish().await;
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), conn.closed()).await;
        if !paired {
            conn.close(VarInt::from_u32(close::PAIRING_FAILED), b"pairing failed");
        }
    }

    async fn code_responder(
        &self,
        sid: &str,
        conn: &Connection,
        w: &mut Writer,
        r: &mut Reader,
        req: &Envelope,
        peer: &PeerInfo,
    ) -> anyhow::Result<Outcome> {
        let (ini, resp) = roles(self.id, conn);
        let exp = crypto::exporter(conn)?;
        let n_r: [u8; 16] = rand::random();
        let body = json!({"name": self.device_name(), "device_type": self.device_type.as_str(),
                          "commit": crypto::HEX.encode(&crypto::commitment(&n_r))});
        w.send(msg::PAIR_COMMIT, body, Some(req.id)).await?;
        let n_i = hex_field(&r.expect(msg::PAIR_NONCE).await?, "nonce")?;
        w.send(msg::PAIR_NONCE, json!({"nonce": crypto::HEX.encode(&n_r)}), None).await?;
        let code = crypto::six_digit_code(&exp, &ini, &resp, &n_i, &n_r);
        self.ev.info(format!("[pair] code {code} for '{}' {}", peer.name, short(&conn.remote_id())));
        self.update_pairing(sid, |s| {
            s.code = Some(code.clone());
            s.stage = PairingStage::AwaitingConfirmation;
        });
        let outcome = self.confirm_exchange(sid, w, r).await?;
        if outcome == Outcome::Paired {
            self.remember(&conn.remote_id(), &peer.name, peer.device_type, PairingMethod::Code)?;
        }
        Ok(outcome)
    }

    /// Checks a token request's proof against the current offer. A good proof uses the offer
    /// up; three bad ones cancel it.
    fn check_token(&self, conn: &Connection, req: &Envelope) -> std::result::Result<(), &'static str> {
        let (ini, resp) = roles(self.id, conn);
        let exp = crypto::exporter(conn).map_err(|_| reject::BAD_PROOF)?;
        let proof = hex_field(req, "proof").map_err(|_| reject::BAD_PROOF)?;
        let mut p = self.pairing.lock().unwrap();
        match p.offer.as_mut() {
            None => Err(reject::NO_OFFER),
            Some(o) if now_secs() > o.expires => {
                p.offer = None;
                Err(reject::OFFER_EXPIRED)
            }
            Some(o) => {
                if crypto::verify_token_proof(&o.secret, &exp, &ini, &resp, &proof) {
                    p.offer = None; // single use
                    Ok(())
                } else {
                    o.failures += 1;
                    if o.failures >= 3 {
                        p.offer = None;
                    }
                    Err(reject::BAD_PROOF)
                }
            }
        }
    }

    async fn token_responder(
        &self,
        sid: &str,
        conn: &Connection,
        w: &mut Writer,
        req: &Envelope,
        peer: &PeerInfo,
    ) -> anyhow::Result<Outcome> {
        let answer = self.wait_answer(sid);
        let ok = tokio::select! {
            a = answer => a.unwrap_or(false),
            _ = conn.closed() => bail!("the other device gave up"),
        };
        if !ok {
            w.send(msg::PAIR_REJECT, json!({"reason": reject::DECLINED}), Some(req.id)).await?;
            return Ok(Outcome::Declined { by_peer: false });
        }
        self.remember(&conn.remote_id(), &peer.name, peer.device_type, PairingMethod::Token)?;
        let body = json!({"ok": true, "name": self.device_name(), "device_type": self.device_type.as_str()});
        w.send(msg::PAIR_RESULT, body, Some(req.id)).await?;
        Ok(Outcome::Paired)
    }
}

/// Maps a failed flow to a stage and a message for the user.
fn classify(e: &anyhow::Error) -> (PairingStage, Option<String>) {
    if let Some(Rejected(reason)) = e.downcast_ref::<Rejected>() {
        let text = match reason.as_str() {
            reject::DECLINED => return (PairingStage::Declined, Some("declined on the other device".into())),
            reject::EXPIRED => return (PairingStage::Expired, Some("nobody answered within 90 seconds".into())),
            reject::CANCELLED => return (PairingStage::Declined, Some("cancelled on the other device".into())),
            reject::NOT_ACCEPTING => "the other device is not accepting pairing requests: open its pairing screen and try again".into(),
            reject::RATE_LIMITED => "too many attempts: wait a few seconds and try again".into(),
            reject::BUSY => "the other device has too many pairing requests open".into(),
            reject::NO_OFFER | reject::OFFER_EXPIRED => "the pairing code was cancelled or has expired on the other device".into(),
            reject::BAD_PROOF => "the pairing code does not match".into(),
            other => format!("the other device refused: {other}"),
        };
        return (PairingStage::Failed, Some(text));
    }
    (PairingStage::Failed, Some(format!("{e:#}")))
}
