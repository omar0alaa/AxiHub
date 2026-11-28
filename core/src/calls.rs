//! The `calls` capability: calls in progress on the phone, shown and controlled from other
//! devices, and the phone's call history. State and control only: call audio never travels
//! through the core (the desktop shell routes it over Bluetooth hands-free or PipeWire).
//!
//! - **Source** (the phone; `HubConfig.calls_source`). The shell reports the full list of calls
//!   in progress with `calls_set` on every change; the core sends it to every sink as
//!   `calls.state {calls}` (and to a sink that connects during a call). The call log is a synced
//!   collection (`"calls"`, live `calls.log`; see `synced.rs`) fed by `call_log_upsert` and
//!   `call_log_removed`. `calls_set_info` names the phone's dialler app (`calls.info`).
//! - **Sink.** `list_calls` shows what each connected phone reported. `calls_changed` carries
//!   the full list and `ring`: true once, when a new incoming call starts ringing, so the shell
//!   shows its incoming-call surface. When the phone disconnects, its calls end here (an empty
//!   list). The phone's dialler notifications are not presented (see `sms.rs` for the rule).
//! - **Control.** `call_action` and `dial` send `calls.action` / `calls.dial` with a request ID;
//!   the phone's shell performs it and answers with `call_request_result`, which comes back as
//!   `calls.result {request_id, ok, error}`. The command returns then, or fails after
//!   `REQUEST_TIMEOUT`.
//! - **Activity.** Sinks record `call_incoming`, `call_answered`, `call_missed` and
//!   `call_outgoing` from the changes of a phone's calls (`transitions`).

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use iroh::EndpointId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::{
    caps::CALLS,
    conn::{parse_id, session::Session},
    error::{CoreError, Result},
    history::Record,
    hub::Inner,
    net::short,
    notifications::cut,
    protocol::{Envelope, msg},
    synced::{self, MAX_BATCH, Spec, storage, valid_key},
    time::now_ms,
    types::*,
};

pub const COLLECTION: &str = "calls";
/// How long `call_action` and `dial` wait for the phone's answer.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_CALLS: usize = 8;
const MAX_NUMBER: usize = 64;
const MAX_NAME: usize = 256;
/// How long the phone remembers which device asked for an action.
const ASKED_KEEP: Duration = Duration::from_secs(120);

/// The encrypted part of a call log entry.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
struct Body {
    #[serde(default)]
    number: Option<String>,
    #[serde(default)]
    contact_name: Option<String>,
    kind: CallKind,
    #[serde(default)]
    duration_s: u32,
    #[serde(default)]
    sim: Option<u32>,
}

/// A call log entry on the wire: a `CallRecord` without `source`.
#[derive(Serialize, Deserialize, Debug, Clone)]
struct LogWire {
    id: String,
    seq: u64,
    #[serde(default)]
    number: Option<String>,
    #[serde(default)]
    contact_name: Option<String>,
    kind: CallKind,
    #[serde(default)]
    time: u64,
    #[serde(default)]
    duration_s: u32,
    #[serde(default)]
    sim: Option<u32>,
}

/// A call in progress on the wire (`calls.state`): a `CallInfo` without `source`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
struct CallWire {
    id: String,
    state: CallState,
    direction: CallDirection,
    #[serde(default)]
    number: Option<String>,
    #[serde(default)]
    contact_name: Option<String>,
    #[serde(default)]
    started_at: u64,
    #[serde(default)]
    connected_at: Option<u64>,
    #[serde(default)]
    sim: Option<u32>,
    #[serde(default)]
    muted: Option<bool>,
}

pub(crate) const SPEC: Spec = Spec { collection: COLLECTION, cap: CALLS, changed: msg::CALLS_LOG, to_wire: log_to_wire, from_wire: log_from_wire };

fn clean(s: &Option<String>, max: usize) -> Option<String> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|s| cut(s, max))
}

fn log_record(source: &str, id: &str, time: u64, b: &Body) -> Record {
    synced::record(source, id, "", time, 0, serde_json::to_vec(b).unwrap_or_default())
}

fn posted_log_record(source: &str, p: &PostedCallRecord) -> Record {
    let b = Body {
        number: clean(&p.number, MAX_NUMBER),
        contact_name: clean(&p.contact_name, MAX_NAME),
        kind: p.kind,
        duration_s: p.duration_s,
        sim: p.sim,
    };
    log_record(source, &p.id, if p.time == 0 { now_ms() } else { p.time }, &b)
}

/// A stored record as the contract's call record (`None` for a tombstone).
pub(crate) fn to_call_record(rec: &Record) -> Option<CallRecord> {
    let b: Body = rec.body.as_ref().and_then(|b| serde_json::from_slice(b).ok())?;
    Some(CallRecord {
        source: rec.source.clone(),
        id: rec.key.clone(),
        seq: rec.seq,
        number: b.number,
        contact_name: b.contact_name,
        kind: b.kind,
        time: rec.time,
        duration_s: b.duration_s,
        sim: b.sim,
    })
}

fn log_to_wire(rec: &Record) -> Option<Value> {
    let c = to_call_record(rec)?;
    serde_json::to_value(LogWire {
        id: c.id,
        seq: c.seq,
        number: c.number,
        contact_name: c.contact_name,
        kind: c.kind,
        time: c.time,
        duration_s: c.duration_s,
        sim: c.sim,
    })
    .ok()
}

fn log_from_wire(source: &str, v: &Value) -> Option<Record> {
    let w: LogWire = serde_json::from_value(v.clone()).ok()?;
    if !valid_key(&w.id) {
        return None;
    }
    let b = Body {
        number: clean(&w.number, MAX_NUMBER),
        contact_name: clean(&w.contact_name, MAX_NAME),
        kind: w.kind,
        duration_s: w.duration_s,
        sim: w.sim,
    };
    let mut rec = log_record(source, &w.id, w.time, &b);
    rec.seq = w.seq;
    Some(rec)
}

fn call_info(source: &str, w: CallWire) -> CallInfo {
    CallInfo {
        source: source.to_string(),
        id: w.id,
        state: w.state,
        direction: w.direction,
        number: clean(&w.number, MAX_NUMBER),
        contact_name: clean(&w.contact_name, MAX_NAME),
        started_at: w.started_at,
        connected_at: w.connected_at,
        sim: w.sim,
        muted: w.muted,
    }
}

fn wire_of(c: &CallInfo) -> CallWire {
    CallWire {
        id: c.id.clone(),
        state: c.state,
        direction: c.direction,
        number: c.number.clone(),
        contact_name: c.contact_name.clone(),
        started_at: c.started_at,
        connected_at: c.connected_at,
        sim: c.sim,
        muted: c.muted,
    }
}

/// What a sink remembers of one phone's calls.
#[derive(Default, Debug)]
pub(crate) struct RemoteCalls {
    pub calls: Vec<CallInfo>,
    /// Incoming calls that already rang here (`ring` is sent once per call).
    rung: HashSet<String>,
    /// Calls that were active at some point, and since when (ms on this device).
    connected: HashMap<String, u64>,
    /// The phone's dialler app (`calls.info`).
    dialer_app: Option<String>,
}

/// One activity entry about a call: its kind, the call, and how long it was connected.
pub(crate) type CallActivity = (&'static str, CallInfo, Option<u64>);

/// What a new list of calls means against the previous one, at `now` (ms): whether to ring, and
/// the activity to record. `call_incoming` when an incoming call appears; when a call ends,
/// `call_missed` (incoming, never connected), `call_answered` (incoming, connected) or
/// `call_outgoing`, the last two with the seconds it was connected. Updates `prev`'s bookkeeping.
pub(crate) fn transitions(prev: &mut RemoteCalls, new: &[CallInfo], now: u64) -> (bool, Vec<CallActivity>) {
    let mut ring = false;
    let mut activity = vec![];
    for c in new {
        let before = prev.calls.iter().find(|p| p.id == c.id);
        if c.direction == CallDirection::Incoming {
            if before.is_none() {
                activity.push(("call_incoming", c.clone(), None));
            }
            if c.state == CallState::Ringing && prev.rung.insert(c.id.clone()) {
                ring = true;
            }
        }
        if matches!(c.state, CallState::Active | CallState::Held) {
            prev.connected.entry(c.id.clone()).or_insert(now);
        }
    }
    for p in &prev.calls {
        if new.iter().any(|c| c.id == p.id) {
            continue;
        }
        let seconds = prev.connected.get(&p.id).map(|t| now.saturating_sub(*t) / 1000);
        match (p.direction, seconds) {
            (CallDirection::Incoming, None) => activity.push(("call_missed", p.clone(), None)),
            (CallDirection::Incoming, Some(s)) => activity.push(("call_answered", p.clone(), Some(s))),
            (CallDirection::Outgoing, s) => activity.push(("call_outgoing", p.clone(), Some(s.unwrap_or(0)))),
        }
    }
    let live: HashSet<&String> = new.iter().map(|c| &c.id).collect();
    prev.rung.retain(|id| live.contains(id));
    prev.connected.retain(|id, _| live.contains(id));
    prev.calls = new.to_vec();
    (ring, activity)
}

/// The facts of a call's activity entry: `name` (the contact's name, else the number), `number`,
/// `contact_name`, `sim` and `seconds` when known.
pub(crate) fn call_detail(c: &CallInfo, seconds: Option<u64>) -> Vec<(&'static str, String)> {
    let mut d = vec![];
    if let Some(n) = c.contact_name.clone().or_else(|| c.number.clone()) {
        d.push(("name", n));
    }
    if let Some(n) = &c.number {
        d.push(("number", n.clone()));
    }
    if let Some(n) = &c.contact_name {
        d.push(("contact_name", n.clone()));
    }
    if let Some(s) = c.sim {
        d.push(("sim", s.to_string()));
    }
    if let Some(s) = seconds {
        d.push(("seconds", s.to_string()));
    }
    d
}

#[derive(Default)]
pub(crate) struct CallsState {
    /// This phone's calls in progress.
    own: Mutex<Vec<CallInfo>>,
    /// This phone's dialler app.
    own_dialer: Mutex<Option<String>>,
    /// As a sink: each connected phone's calls.
    remote: Mutex<HashMap<EndpointId, RemoteCalls>>,
    /// As a sink: requests waiting for the phone's answer.
    waiting: Mutex<HashMap<String, oneshot::Sender<std::result::Result<(), String>>>>,
    /// As the phone: which device asked for each request, and when.
    asked: Mutex<HashMap<String, (EndpointId, Instant)>>,
}

fn new_request_id() -> String {
    data_encoding::HEXLOWER.encode(&rand::random::<[u8; 12]>())
}

impl Inner {
    fn ensure_calls_source(&self) -> Result<()> {
        if self.offers(CALLS, CapabilityRole::Source) {
            Ok(())
        } else {
            Err(CoreError::invalid("this device is not a calls source (start the hub with HubConfig.calls_source = true)"))
        }
    }

    /// This phone's dialler app, as its shell set it.
    pub(crate) fn calls_own_dialer(&self) -> Option<String> {
        self.calls.own_dialer.lock().unwrap().clone()
    }

    /// The dialler app of a phone this device exchanges `calls` with, for the duplicate rule.
    pub fn calls_dialer_of(&self, source: &EndpointId) -> Option<String> {
        if !self.cap_allowed(source, CALLS, CapabilityRole::Sink) {
            return None;
        }
        self.calls.remote.lock().unwrap().get(source).and_then(|r| r.dialer_app.clone())
    }

    // ---------- source commands ----------

    /// The full list of calls in progress on this phone (empty when none).
    pub fn calls_set(&self, calls: Vec<PostedCall>) -> Result<()> {
        self.ensure_running()?;
        self.ensure_calls_source()?;
        if calls.len() > MAX_CALLS {
            return Err(CoreError::invalid(format!("at most {MAX_CALLS} calls")));
        }
        if calls.iter().any(|c| !valid_key(&c.id)) {
            return Err(CoreError::invalid(format!("a call id must be 1 to {} bytes", synced::MAX_KEY)));
        }
        let me = self.id_hex();
        let list: Vec<CallInfo> = calls
            .into_iter()
            .map(|p| {
                call_info(
                    &me,
                    CallWire {
                        id: p.id,
                        state: p.state,
                        direction: p.direction,
                        number: p.number,
                        contact_name: p.contact_name,
                        started_at: if p.started_at == 0 { now_ms() } else { p.started_at },
                        connected_at: p.connected_at,
                        sim: p.sim,
                        muted: p.muted,
                    },
                )
            })
            .collect();
        {
            let mut own = self.calls.own.lock().unwrap();
            if *own == list {
                return Ok(());
            }
            *own = list.clone();
        }
        self.ev.info(format!("[calls] {} call(s) in progress", list.len()));
        let targets = self.sessions_for(CALLS, CapabilityRole::Source);
        self.queue_send(targets, msg::CALLS_STATE, json!({ "calls": list.iter().map(wire_of).collect::<Vec<_>>() }));
        Ok(())
    }

    pub fn calls_set_info(&self, dialer_app_id: Option<String>) -> Result<()> {
        self.ensure_running()?;
        self.ensure_calls_source()?;
        let app = dialer_app_id.map(|a| cut(a.trim(), crate::notifications::MAX_APP_ID)).filter(|a| !a.is_empty());
        let changed = {
            let mut own = self.calls.own_dialer.lock().unwrap();
            let changed = *own != app;
            *own = app.clone();
            changed
        };
        if changed {
            let targets = self.sessions_for(CALLS, CapabilityRole::Source);
            self.queue_send(targets, msg::CALLS_INFO, json!({ "dialer_app_id": app }));
            self.phone_apps_refresh(None);
        }
        Ok(())
    }

    pub fn call_log_upsert(&self, records: Vec<PostedCallRecord>) -> Result<()> {
        self.ensure_running()?;
        self.ensure_calls_source()?;
        if records.len() > MAX_BATCH {
            return Err(CoreError::invalid(format!("at most {MAX_BATCH} records per call")));
        }
        if records.iter().any(|r| !valid_key(&r.id)) {
            return Err(CoreError::invalid(format!("an id must be 1 to {} bytes", synced::MAX_KEY)));
        }
        let me = self.id_hex();
        let stored = self.synced_upsert(&SPEC, records.iter().map(|r| posted_log_record(&me, r)).collect())?;
        if !stored.is_empty() {
            self.ev.emit(HubEvent::CallHistoryChanged(SourceRef { source: me }));
        }
        Ok(())
    }

    pub fn call_log_removed(&self, ids: Vec<String>) -> Result<()> {
        self.ensure_running()?;
        self.ensure_calls_source()?;
        if ids.len() > MAX_BATCH {
            return Err(CoreError::invalid(format!("at most {MAX_BATCH} IDs per call")));
        }
        if !self.synced_remove(&SPEC, &ids)?.is_empty() {
            self.ev.emit(HubEvent::CallHistoryChanged(SourceRef { source: self.id_hex() }));
        }
        Ok(())
    }

    /// The phone's shell performed (or could not perform) an action or a dial another device asked for.
    pub async fn call_request_result(&self, request_id: &str, ok: bool, error: Option<String>) -> Result<()> {
        self.ensure_calls_source()?;
        let asked = self.calls.asked.lock().unwrap().remove(request_id);
        let Some((peer, _)) = asked else {
            return Err(CoreError::not_found("no such request (unknown, answered or expired)"));
        };
        let error = if ok { None } else { Some(cut(error.as_deref().unwrap_or("failed"), 1024)) };
        let s = self.live_session(&peer).ok_or_else(|| CoreError::Unreachable("the device that asked is not connected".into()))?;
        s.send(msg::CALLS_RESULT, json!({ "request_id": request_id, "ok": ok, "error": error }))
            .await
            .map_err(|e| CoreError::Unreachable(format!("{e:#}")))?;
        Ok(())
    }

    // ---------- sink commands ----------

    /// Calls in progress on one phone (this one included), or on every connected one.
    pub fn list_calls(&self, source: Option<&str>) -> Result<Vec<CallInfo>> {
        match source {
            Some(s) => {
                let id = parse_id(s)?;
                if id == self.id {
                    return Ok(self.calls.own.lock().unwrap().clone());
                }
                Ok(self.calls.remote.lock().unwrap().get(&id).map(|r| r.calls.clone()).unwrap_or_default())
            }
            None => Ok(self.calls.remote.lock().unwrap().values().flat_map(|r| r.calls.clone()).collect()),
        }
    }

    /// Asks the phone for an action on a call; returns when it confirms.
    pub async fn call_action(&self, source: &str, call_id: &str, action: CallAction) -> Result<()> {
        if !valid_key(call_id) {
            return Err(CoreError::invalid("bad call id"));
        }
        let s = self.session_for(source, CALLS, CapabilityRole::Sink)?;
        self.call_request(&s, msg::CALLS_ACTION, json!({ "call_id": call_id, "action": action })).await
    }

    /// Asks the phone to place a call; returns when it confirms.
    pub async fn dial(&self, source: &str, number: &str, sim: Option<u32>) -> Result<()> {
        let number = number.trim();
        if number.is_empty() || number.len() > MAX_NUMBER {
            return Err(CoreError::invalid(format!("the number must be 1 to {MAX_NUMBER} bytes")));
        }
        let s = self.session_for(source, CALLS, CapabilityRole::Sink)?;
        self.call_request(&s, msg::CALLS_DIAL, json!({ "number": number, "sim": sim })).await
    }

    async fn call_request(&self, s: &Session, ty: &str, mut body: Value) -> Result<()> {
        let id = new_request_id();
        body["request_id"] = json!(id);
        let (tx, rx) = oneshot::channel();
        self.calls.waiting.lock().unwrap().insert(id.clone(), tx);
        if let Err(e) = s.send(ty, body).await {
            self.calls.waiting.lock().unwrap().remove(&id);
            return Err(CoreError::Unreachable(format!("{e:#}")));
        }
        let r = tokio::time::timeout(REQUEST_TIMEOUT, rx).await;
        self.calls.waiting.lock().unwrap().remove(&id);
        match r {
            Ok(Ok(Ok(()))) => Ok(()),
            Ok(Ok(Err(why))) => Err(CoreError::Failed(why)),
            Ok(Err(_)) => Err(CoreError::Failed("the request was dropped".into())),
            Err(_) => Err(CoreError::Failed(format!("the phone did not answer within {} s", REQUEST_TIMEOUT.as_secs()))),
        }
    }

    /// A phone's call history (this one's included), newest first, with a `(time, id)` cursor.
    pub fn list_call_history(
        &self,
        source: &str,
        before_time: Option<u64>,
        before_id: Option<&str>,
        limit: u32,
        query: Option<&str>,
    ) -> Result<Vec<CallRecord>> {
        let source = parse_id(source)?.to_string();
        let limit = if limit == 0 { 50 } else { limit.min(500) } as usize;
        let q = query.map(|q| q.trim().to_lowercase()).filter(|q| !q.is_empty());
        let before = before_time.map(|t| (t, before_id.unwrap_or("")));
        let rows = self
            .history
            .one(|t| {
                t.by_time(COLLECTION, &source, None, before, limit, |r| match &q {
                    None => true,
                    Some(q) => to_call_record(r).is_some_and(|c| {
                        c.number.as_deref().is_some_and(|n| n.to_lowercase().contains(q))
                            || c.contact_name.as_deref().is_some_and(|n| n.to_lowercase().contains(q))
                    }),
                })
            })
            .map_err(storage)?;
        Ok(rows.iter().filter_map(to_call_record).collect())
    }

    // ---------- sessions ----------

    /// As the phone: a sink that just connected learns the dialler app and the calls in progress.
    pub async fn calls_on_ready(&self, s: &Arc<Session>) {
        if !self.cap_allowed(&s.peer, CALLS, CapabilityRole::Source) {
            return;
        }
        let dialer = self.calls.own_dialer.lock().unwrap().clone();
        if dialer.is_some() {
            let _ = s.send(msg::CALLS_INFO, json!({ "dialer_app_id": dialer })).await;
        }
        let own = self.calls.own.lock().unwrap().clone();
        if !own.is_empty() {
            let _ = s.send(msg::CALLS_STATE, json!({ "calls": own.iter().map(wire_of).collect::<Vec<_>>() })).await;
        }
    }

    /// As a sink: catch up with the phone's call history.
    pub async fn calls_log_on_ready(&self, s: &Arc<Session>) {
        match self.synced_backfill(s, &SPEC, 0).await {
            Ok(Some((_, true))) => self.ev.emit(HubEvent::CallHistoryChanged(SourceRef { source: s.peer.to_string() })),
            Ok(_) => {}
            Err(e) => self.ev.info(format!("[calls] call history backfill from {} failed: {e:#}", short(&s.peer))),
        }
    }

    /// The connection to a phone ended: its calls end here. Its dialler app is kept, as SMS keeps
    /// the messaging app (both are what `get_phone_apps` reports).
    pub fn calls_peer_lost(&self, peer: &EndpointId) {
        let had = {
            let mut remote = self.calls.remote.lock().unwrap();
            match remote.remove(peer) {
                Some(r) => {
                    if r.dialer_app.is_some() {
                        remote.insert(*peer, RemoteCalls { dialer_app: r.dialer_app, ..Default::default() });
                    }
                    !r.calls.is_empty()
                }
                None => false,
            }
        };
        if had {
            self.ev.emit(HubEvent::CallsChanged(CallsChanged { source: peer.to_string(), calls: vec![], ring: false }));
        }
        // Requests the phone can no longer answer.
        self.calls.asked.lock().unwrap().retain(|_, (p, at)| p != peer && at.elapsed() < ASKED_KEEP);
    }

    // ---------- receiving ----------

    pub async fn calls_message(self: &Arc<Self>, s: &Arc<Session>, m: Envelope) {
        let tag = short(&s.peer);
        let from_source = matches!(m.ty.as_str(), msg::CALLS_STATE | msg::CALLS_INFO | msg::CALLS_LOG | msg::CALLS_RESULT);
        let my_role = if from_source { CapabilityRole::Sink } else { CapabilityRole::Source };
        if !self.cap_allowed(&s.peer, CALLS, my_role) {
            self.ev.debug(format!("[calls] ignored {} from {tag} (not allowed)", m.ty));
            return;
        }
        match m.ty.as_str() {
            msg::CALLS_STATE => self.on_calls_state(s, &m),
            msg::CALLS_INFO => {
                let app = m.body.get("dialer_app_id").and_then(Value::as_str).map(|a| cut(a, crate::notifications::MAX_APP_ID));
                self.calls.remote.lock().unwrap().entry(s.peer).or_default().dialer_app = app;
                self.phone_apps_refresh(Some(&s.peer));
            }
            msg::CALLS_LOG => match self.synced_received(s, &SPEC, &m, 0) {
                Ok(Some(changes)) if !changes.is_empty() => {
                    self.ev.emit(HubEvent::CallHistoryChanged(SourceRef { source: s.peer.to_string() }));
                }
                Ok(_) => {}
                Err(e) => self.ev.warn(format!("[calls] handling {} from {tag} failed: {e:#}", m.ty)),
            },
            msg::CALLS_RESULT => {
                let id = m.str("request_id");
                let ok = m.bool("ok");
                let error = m.body.get("error").and_then(Value::as_str).map(|e| cut(e, 1024)).unwrap_or_else(|| "the phone refused".into());
                if let Some(tx) = self.calls.waiting.lock().unwrap().remove(id) {
                    let _ = tx.send(if ok { Ok(()) } else { Err(error) });
                }
            }
            msg::CALLS_ACTION | msg::CALLS_DIAL => self.on_call_request(s, &m).await,
            other => self.ev.debug(format!("[{tag}] ignoring {other}")),
        }
    }

    fn on_calls_state(&self, s: &Arc<Session>, m: &Envelope) {
        let src = s.peer.to_string();
        let wires: Vec<CallWire> = m
            .body
            .get("calls")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect())
            .unwrap_or_default();
        let calls: Vec<CallInfo> = wires.into_iter().filter(|w| valid_key(&w.id)).take(MAX_CALLS).map(|w| call_info(&src, w)).collect();
        let (ring, activity) = {
            let mut remote = self.calls.remote.lock().unwrap();
            let r = remote.entry(s.peer).or_default();
            if r.calls == calls {
                return;
            }
            transitions(r, &calls, now_ms())
        };
        for (kind, c, seconds) in activity {
            self.record_activity(kind, Some(&s.peer), &call_detail(&c, seconds));
        }
        if ring {
            self.ev.info(format!("[calls] incoming call on {}", short(&s.peer)));
        }
        self.ev.emit(HubEvent::CallsChanged(CallsChanged { source: src, calls, ring }));
    }

    /// As the phone: another device asks for an action on a call, or to place one.
    async fn on_call_request(&self, s: &Arc<Session>, m: &Envelope) {
        let request_id = m.str("request_id").to_string();
        if request_id.is_empty() || request_id.len() > 64 {
            return;
        }
        let refuse = |why: &str| json!({ "request_id": request_id, "ok": false, "error": why });
        let event = if m.ty == msg::CALLS_ACTION {
            let call_id = m.str("call_id").to_string();
            match serde_json::from_value::<CallAction>(m.body.get("action").cloned().unwrap_or_default()) {
                Ok(action) if valid_key(&call_id) => {
                    HubEvent::CallActionRequested(CallActionRequest { request_id: request_id.clone(), call_id, action, from: s.peer.to_string() })
                }
                _ => {
                    let _ = s.send(msg::CALLS_RESULT, refuse("unknown action or call")).await;
                    return;
                }
            }
        } else {
            let number = m.str("number").trim().to_string();
            if number.is_empty() || number.len() > MAX_NUMBER {
                let _ = s.send(msg::CALLS_RESULT, refuse("bad number")).await;
                return;
            }
            let sim = m.body.get("sim").and_then(Value::as_u64).map(|v| v as u32);
            HubEvent::DialRequested(DialRequest { request_id: request_id.clone(), number, sim, from: s.peer.to_string() })
        };
        {
            let mut asked = self.calls.asked.lock().unwrap();
            asked.retain(|_, (_, at)| at.elapsed() < ASKED_KEEP);
            asked.insert(request_id, (s.peer, Instant::now()));
        }
        self.ev.info(format!("[calls] {} asks: {}", short(&s.peer), m.ty));
        self.ev.emit(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::HistoryStore;

    const ME: &str = "aa00000000000000000000000000000000000000000000000000000000000000";

    fn call(id: &str, state: CallState, direction: CallDirection) -> CallInfo {
        CallInfo {
            source: ME.into(),
            id: id.into(),
            state,
            direction,
            number: Some("+15550100".into()),
            contact_name: None,
            started_at: 1,
            connected_at: None,
            sim: None,
            muted: None,
        }
    }

    fn kinds(a: &[CallActivity]) -> Vec<&'static str> {
        a.iter().map(|(k, _, _)| *k).collect()
    }

    #[test]
    fn ring_is_true_once_per_incoming_call() {
        let mut r = RemoteCalls::default();
        let ringing = call("c1", CallState::Ringing, CallDirection::Incoming);
        let (ring, act) = transitions(&mut r, std::slice::from_ref(&ringing), 1_000);
        assert!(ring);
        assert_eq!(kinds(&act), vec!["call_incoming"]);
        // The same call still ringing (its name resolved): no second ring.
        let named = CallInfo { contact_name: Some("Sara".into()), ..ringing.clone() };
        let (ring, act) = transitions(&mut r, std::slice::from_ref(&named), 2_000);
        assert!(!ring && act.is_empty());
        // Answered at 3 s: recorded when it ends, with its length.
        let (ring, act) = transitions(&mut r, &[CallInfo { state: CallState::Active, ..named.clone() }], 3_000);
        assert!(!ring && act.is_empty());
        // A second call rings while the first is active: it rings.
        let second = call("c2", CallState::Ringing, CallDirection::Incoming);
        let (ring, _) = transitions(&mut r, &[CallInfo { state: CallState::Active, ..named.clone() }, second.clone()], 4_000);
        assert!(ring);
        // Both end at 45 s: the first was answered for 42 s, the second missed.
        let (ring, act) = transitions(&mut r, &[], 45_000);
        assert!(!ring);
        assert_eq!(kinds(&act), vec!["call_answered", "call_missed"]);
        assert_eq!((act[0].1.id.as_str(), act[0].2), ("c1", Some(42)));
        assert_eq!((act[1].1.id.as_str(), act[1].2), ("c2", None));
        let d = call_detail(&act[0].1, act[0].2);
        assert!(d.contains(&("name", "Sara".to_string())) && d.contains(&("seconds", "42".to_string())), "{d:?}");
        assert!(call_detail(&act[1].1, None).contains(&("name", "+15550100".to_string())), "the number when there is no name");
        // An outgoing call: recorded when it ends.
        assert!(transitions(&mut r, &[call("c3", CallState::Dialing, CallDirection::Outgoing)], 50_000).1.is_empty());
        assert!(transitions(&mut r, &[call("c3", CallState::Active, CallDirection::Outgoing)], 52_000).1.is_empty());
        let (_, act) = transitions(&mut r, &[], 60_000);
        assert_eq!(kinds(&act), vec!["call_outgoing"]);
        assert_eq!(act[0].2, Some(8));
    }

    #[test]
    fn the_call_log_is_deduplicated_and_ordered_by_time() {
        let s = HistoryStore::in_memory(&[3u8; 32]);
        let entry = |id: &str, time: u64, kind: CallKind| PostedCallRecord {
            id: id.into(),
            number: Some("+15550100".into()),
            contact_name: Some("Sara".into()),
            kind,
            time,
            duration_s: 30,
            sim: None,
        };
        // The shell imports newest first, then reports the same entries again.
        let first: Vec<Record> = [entry("3", 300, CallKind::Missed), entry("2", 200, CallKind::Incoming), entry("1", 100, CallKind::Outgoing)]
            .iter()
            .map(|e| posted_log_record(ME, e))
            .collect();
        assert_eq!(s.batch(|t| synced::upsert_own(t, COLLECTION, first.clone())).unwrap().len(), 3);
        assert!(s.batch(|t| synced::upsert_own(t, COLLECTION, first)).unwrap().is_empty(), "the same entries again: no change");
        let rows = s.one(|t| t.by_time(COLLECTION, ME, None, None, 10, |_| true)).unwrap();
        let list: Vec<CallRecord> = rows.iter().filter_map(to_call_record).collect();
        assert_eq!(list.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), vec!["3", "2", "1"], "newest first, whatever the seq");
        assert_eq!(list[0].kind, CallKind::Missed);
        // Wire round trip.
        let w = log_to_wire(&rows[0]).unwrap();
        assert_eq!(to_call_record(&log_from_wire(ME, &w).unwrap()), Some(list[0].clone()));
        assert!(log_from_wire(ME, &json!({"id": "", "seq": 1, "kind": "missed"})).is_none());
    }
}
