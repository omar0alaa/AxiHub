//! The `sms` capability: the phone's text messages on every device, with a history each device
//! keeps, and sending from any of them through the phone.
//!
//! - **Source** (the phone; `HubConfig.sms_source`). The shell reports new and changed messages
//!   with `sms_upsert` (also for the first import of what the phone holds) and deletions with
//!   `sms_removed`; they are stored in collection `"sms"` of the history store and synced as
//!   described in `synced.rs` (live `sms.changed`, backfill by `history.fetch`). `sms_set_info`
//!   tells the core the phone's messaging app and SIMs, which go to every sink in `sms.info`.
//! - **Sink.** Each device keeps its own encrypted copy, so conversations can be read while the
//!   phone is away. `list_sms_threads` and `list_sms` read it; both order by message time (not by
//!   `seq`, which changes when a message is marked read) and page with a `(time, id)` cursor.
//! - **Sending.** `send_sms` sends `sms.send {request_id, address, body, sim}` to the phone (it
//!   must be connected; nothing is queued for later). The phone answers `sms.send_state
//!   {request_id, state: "sending"}` at once and, after its shell called `sms_send_result`,
//!   `sent` or `failed` with the message's ID or the reason. A request fails when the phone does
//!   not take it within `ANSWER_TIMEOUT` (60 s), or does not report the result within
//!   `RESULT_TIMEOUT` after taking it.
//! - **No duplicates.** A phone's messaging app also posts a notification for each message. A
//!   sink that exchanges `sms` with the phone does not present notifications of the phone's
//!   messaging app (`present: false`; they are still stored), so a message is presented once, as
//!   a message.
//! - **Presenting.** `present` is set for a message that is new here, arrived live (not in a
//!   backfill or a bulk change of more than `BULK` messages, such as the first import), is
//!   incoming and unread, is at most `PRESENT_WINDOW` old, and `show_from_others` is on.
//! - **Unread counts** come from a clear flag on each row (incoming and not read), so the thread
//!   list does not decrypt every message.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use iroh::EndpointId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    caps::SMS,
    conn::{parse_id, session::Session},
    error::{CoreError, Result},
    history::{Record, Tx},
    hub::Inner,
    net::short,
    notifications::cut,
    protocol::{Envelope, msg},
    synced::{self, Change, MAX_BATCH, Spec, storage, valid_key},
    time::now_ms,
    types::*,
};

pub const COLLECTION: &str = "sms";
pub const MAX_BODY: usize = 64 * 1024;
pub const MAX_ADDRESS: usize = 256;
const MAX_NAME: usize = 256;
const MAX_SIMS: usize = 8;
/// A live `sms.changed` with more changes than this (an import) is handled like a backfill: one
/// `sms_history_changed`, no per-message events.
pub const BULK: usize = 50;
/// Only messages at most this old are presented.
pub const PRESENT_WINDOW: Duration = Duration::from_secs(3600);
/// How long the phone has to take a send request (`sending`).
pub const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);
/// How long the phone has to report the result once it took a request.
pub const RESULT_TIMEOUT: Duration = Duration::from_secs(300);
/// How long the phone remembers which device asked for a send.
const ASKED_KEEP: Duration = Duration::from_secs(900);
/// The thread list reads this many recent messages of a conversation for its addresses and name.
const THREAD_SCAN: usize = 50;
const FLAG_UNREAD: u64 = 1;
const DAY_MS: u64 = 86_400_000;

/// The encrypted part of a stored message: everything but the ID, thread and time.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
struct Body {
    address: String,
    #[serde(default)]
    contact_name: Option<String>,
    direction: SmsDirection,
    #[serde(default)]
    body: String,
    #[serde(default)]
    attachments: u32,
    kind: SmsKind,
    #[serde(default)]
    read: bool,
    status: SmsStatus,
    #[serde(default)]
    sim: Option<u32>,
}

/// A message on the wire (`sms.changed`, backfill frames): an `SmsMessage` without `source`.
#[derive(Serialize, Deserialize, Debug, Clone)]
struct Wire {
    id: String,
    seq: u64,
    thread: String,
    #[serde(default)]
    address: String,
    #[serde(default)]
    contact_name: Option<String>,
    direction: SmsDirection,
    #[serde(default)]
    body: String,
    #[serde(default)]
    attachments: u32,
    #[serde(default = "sms_kind")]
    kind: SmsKind,
    #[serde(default)]
    time: u64,
    #[serde(default)]
    read: bool,
    #[serde(default = "received")]
    status: SmsStatus,
    #[serde(default)]
    sim: Option<u32>,
}

fn sms_kind() -> SmsKind {
    SmsKind::Sms
}

fn received() -> SmsStatus {
    SmsStatus::Received
}

pub(crate) const SPEC: Spec = Spec { collection: COLLECTION, cap: SMS, changed: msg::SMS_CHANGED, to_wire, from_wire };

fn flags(direction: SmsDirection, read: bool) -> u64 {
    if direction == SmsDirection::Incoming && !read { FLAG_UNREAD } else { 0 }
}

fn clean_name(n: &Option<String>) -> Option<String> {
    n.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(|n| cut(n, MAX_NAME))
}

fn make_record(source: &str, id: &str, thread: &str, time: u64, b: &Body) -> Record {
    synced::record(source, id, thread, time, flags(b.direction, b.read), serde_json::to_vec(b).unwrap_or_default())
}

fn posted_record(source: &str, p: &PostedSms) -> Record {
    let b = Body {
        address: cut(p.address.trim(), MAX_ADDRESS),
        contact_name: clean_name(&p.contact_name),
        direction: p.direction,
        body: cut(&p.body, MAX_BODY),
        attachments: p.attachments,
        kind: p.kind,
        read: p.read,
        status: p.status,
        sim: p.sim,
    };
    make_record(source, &p.id, &p.thread, if p.time == 0 { now_ms() } else { p.time }, &b)
}

fn body_of(rec: &Record) -> Option<Body> {
    rec.body.as_ref().and_then(|b| serde_json::from_slice(b).ok())
}

/// A stored record as the contract's message (`None` for a tombstone).
pub(crate) fn to_message(rec: &Record) -> Option<SmsMessage> {
    let b = body_of(rec)?;
    Some(SmsMessage {
        source: rec.source.clone(),
        id: rec.key.clone(),
        seq: rec.seq,
        thread: rec.group.clone(),
        address: b.address,
        contact_name: b.contact_name,
        direction: b.direction,
        body: b.body,
        attachments: b.attachments,
        kind: b.kind,
        time: rec.time,
        read: b.read,
        status: b.status,
        sim: b.sim,
    })
}

fn to_wire(rec: &Record) -> Option<Value> {
    let m = to_message(rec)?;
    serde_json::to_value(Wire {
        id: m.id,
        seq: m.seq,
        thread: m.thread,
        address: m.address,
        contact_name: m.contact_name,
        direction: m.direction,
        body: m.body,
        attachments: m.attachments,
        kind: m.kind,
        time: m.time,
        read: m.read,
        status: m.status,
        sim: m.sim,
    })
    .ok()
}

fn from_wire(source: &str, v: &Value) -> Option<Record> {
    let w: Wire = serde_json::from_value(v.clone()).ok()?;
    if !valid_key(&w.id) || !valid_key(&w.thread) {
        return None;
    }
    let b = Body {
        address: cut(&w.address, MAX_ADDRESS),
        contact_name: clean_name(&w.contact_name),
        direction: w.direction,
        body: cut(&w.body, MAX_BODY),
        attachments: w.attachments,
        kind: w.kind,
        read: w.read,
        status: w.status,
        sim: w.sim,
    };
    let mut rec = make_record(source, &w.id, &w.thread, w.time, &b);
    rec.seq = w.seq;
    Some(rec)
}

/// Whether a message that just arrived is presented (see the module documentation).
pub(crate) fn present(m: &SmsMessage, is_new: bool, backfill: bool, show_from_others: bool, now: u64) -> bool {
    is_new
        && !backfill
        && show_from_others
        && m.direction == SmsDirection::Incoming
        && !m.read
        && m.time.saturating_add(PRESENT_WINDOW.as_millis() as u64) >= now
}

/// Whether a message matches a search (lowercase `q`): name, address or text.
fn matches(m: &SmsMessage, q: &str) -> bool {
    m.contact_name.as_deref().is_some_and(|n| n.to_lowercase().contains(q)) || m.address.to_lowercase().contains(q) || m.body.to_lowercase().contains(q)
}

/// What a phone said about itself (`sms_set_info`, `sms.info`).
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
struct SmsInfo {
    #[serde(default)]
    default_app_id: Option<String>,
    #[serde(default)]
    sims: Vec<SimInfo>,
}

/// A send request made on this device, and when it fails if the phone stays silent.
#[derive(Debug, Clone)]
pub(crate) struct Pending {
    pub req: SmsSendRequest,
    pub deadline: Instant,
}

/// Applies the phone's answer to a pending request. Returns whether it changed.
pub(crate) fn advance(p: &mut Pending, state: SmsSendState, error: Option<String>, message_id: Option<String>, now: Instant) -> bool {
    let forward = matches!(
        (p.req.state, state),
        (SmsSendState::Queued, SmsSendState::Sending) | (SmsSendState::Queued | SmsSendState::Sending, SmsSendState::Sent | SmsSendState::Failed)
    );
    if !forward {
        return false;
    }
    p.req.state = state;
    match state {
        SmsSendState::Sending => p.deadline = now + RESULT_TIMEOUT,
        SmsSendState::Failed => p.req.error = Some(error.unwrap_or_else(|| "the phone could not send the message".into())),
        SmsSendState::Sent => p.req.message_id = message_id.filter(|m| valid_key(m)),
        SmsSendState::Queued => {}
    }
    true
}

/// Fails the requests whose deadline passed and takes them out. Returns their final state.
pub(crate) fn expire(sends: &mut HashMap<String, Pending>, now: Instant) -> Vec<SmsSendRequest> {
    let ids: Vec<String> = sends.iter().filter(|(_, p)| now >= p.deadline).map(|(id, _)| id.clone()).collect();
    ids.into_iter()
        .filter_map(|id| sends.remove(&id))
        .map(|mut p| {
            p.req.error = Some(match p.req.state {
                SmsSendState::Queued => format!("the phone did not answer within {} s", ANSWER_TIMEOUT.as_secs()),
                _ => format!("the phone did not report the result within {} s", RESULT_TIMEOUT.as_secs()),
            });
            p.req.state = SmsSendState::Failed;
            p.req
        })
        .collect()
}

#[derive(Default)]
pub(crate) struct SmsState {
    /// What each phone (this one included) said about itself, by device ID.
    info: Mutex<HashMap<String, SmsInfo>>,
    /// Send requests made on this device that have not finished.
    sends: Mutex<HashMap<String, Pending>>,
    /// On the phone: which device asked for each send request, and when.
    asked: Mutex<HashMap<String, (EndpointId, Instant)>>,
    /// What `phone_apps_changed` last reported per source (absent: both unknown).
    phone_apps: Mutex<HashMap<String, PhoneApps>>,
}

fn new_request_id() -> String {
    data_encoding::HEXLOWER.encode(&rand::random::<[u8; 12]>())
}

impl Inner {
    fn ensure_sms_source(&self) -> Result<()> {
        if self.offers(SMS, CapabilityRole::Source) {
            Ok(())
        } else {
            Err(CoreError::invalid("this device is not an SMS source (start the hub with HubConfig.sms_source = true)"))
        }
    }

    /// The oldest time this device keeps other phones' messages from (`keep_days`; 0: all).
    fn sms_cutoff(&self) -> u64 {
        match self.features.lock().unwrap().sms().keep_days {
            0 => 0,
            d => now_ms().saturating_sub(d as u64 * DAY_MS),
        }
    }

    /// The messaging app of a phone this device exchanges `sms` with, for the duplicate rule.
    pub fn sms_app_of(&self, source: &EndpointId) -> Option<String> {
        if !self.cap_allowed(source, SMS, CapabilityRole::Sink) {
            return None;
        }
        self.sms.info.lock().unwrap().get(&source.to_string()).and_then(|i| i.default_app_id.clone())
    }

    /// Emits the events for messages stored on this device (from a phone, or this phone's own).
    fn emit_sms_changes(&self, source: &str, changes: Vec<Change>, own: bool) {
        if changes.len() > BULK {
            self.ev.emit(HubEvent::SmsHistoryChanged(SourceRef { source: source.to_string() }));
            return;
        }
        let show = self.features.lock().unwrap().sms().show_from_others;
        let now = now_ms();
        let mut removed = vec![];
        for c in changes {
            match c {
                Change::Stored { rec, existed } => {
                    if let Some(item) = to_message(&rec) {
                        let present = !own && present(&item, !existed, false, show, now);
                        self.ev.emit(HubEvent::SmsChanged(SmsChanged { item, is_new: !existed, backfill: false, present }));
                    }
                }
                Change::Removed { key } => removed.push(key),
            }
        }
        if !removed.is_empty() {
            self.ev.emit(HubEvent::SmsRemoved(SmsRemoved { source: source.to_string(), ids: removed }));
        }
    }

    // ---------- source commands ----------

    pub fn sms_upsert(&self, messages: Vec<PostedSms>) -> Result<()> {
        self.ensure_running()?;
        self.ensure_sms_source()?;
        if messages.len() > MAX_BATCH {
            return Err(CoreError::invalid(format!("at most {MAX_BATCH} messages per call")));
        }
        if let Some(bad) = messages.iter().find(|m| !valid_key(&m.id) || !valid_key(&m.thread)) {
            return Err(CoreError::invalid(format!(
                "id and thread must be 1 to {} bytes (message '{}')",
                synced::MAX_KEY,
                cut(&bad.id, 40)
            )));
        }
        let me = self.id_hex();
        let recs: Vec<Record> = messages.iter().map(|m| posted_record(&me, m)).collect();
        let stored = self.synced_upsert(&SPEC, recs)?;
        if !stored.is_empty() {
            self.ev.debug(format!("[sms] {} message(s) stored of {} reported", stored.len(), messages.len()));
        }
        let changes = stored.into_iter().map(|(rec, existed)| Change::Stored { rec, existed }).collect();
        self.emit_sms_changes(&me, changes, true);
        Ok(())
    }

    pub fn sms_removed(&self, ids: Vec<String>) -> Result<()> {
        self.ensure_running()?;
        self.ensure_sms_source()?;
        if ids.len() > MAX_BATCH {
            return Err(CoreError::invalid(format!("at most {MAX_BATCH} IDs per call")));
        }
        let gone = self.synced_remove(&SPEC, &ids)?;
        if !gone.is_empty() {
            self.ev.emit(HubEvent::SmsRemoved(SmsRemoved { source: self.id_hex(), ids: gone.into_iter().map(|r| r.key).collect() }));
        }
        Ok(())
    }

    pub fn sms_set_info(&self, default_app_id: Option<String>, sims: Vec<SimInfo>) -> Result<()> {
        self.ensure_running()?;
        self.ensure_sms_source()?;
        let info = SmsInfo {
            default_app_id: default_app_id.map(|a| cut(a.trim(), crate::notifications::MAX_APP_ID)).filter(|a| !a.is_empty()),
            sims: sims.into_iter().take(MAX_SIMS).map(|s| SimInfo { slot: s.slot, label: cut(&s.label, MAX_NAME) }).collect(),
        };
        let changed = self.sms.info.lock().unwrap().insert(self.id_hex(), info.clone()).as_ref() != Some(&info);
        if changed {
            let targets = self.sessions_for(SMS, CapabilityRole::Source);
            self.queue_send(targets, msg::SMS_INFO, serde_json::to_value(&info).unwrap_or_default());
            self.phone_apps_refresh(None);
        }
        Ok(())
    }

    /// The phone's shell sent (or could not send) a message another device asked for.
    pub async fn sms_send_result(&self, request_id: &str, ok: bool, error: Option<String>, message_id: Option<String>) -> Result<()> {
        self.ensure_sms_source()?;
        let asked = self.sms.asked.lock().unwrap().remove(request_id);
        let Some((peer, _)) = asked else {
            return Err(CoreError::not_found("no such send request (unknown, answered or expired)"));
        };
        let body = json!({
            "request_id": request_id,
            "state": if ok { SmsSendState::Sent } else { SmsSendState::Failed },
            "error": if ok { None } else { Some(cut(error.as_deref().unwrap_or("failed"), 1024)) },
            "message_id": message_id,
        });
        match self.live_session(&peer) {
            Some(s) => {
                s.send(msg::SMS_SEND_STATE, body).await.map_err(|e| CoreError::Unreachable(format!("{e:#}")))?;
                Ok(())
            }
            None => Err(CoreError::Unreachable("the device that asked is not connected".into())),
        }
    }

    // ---------- sink commands ----------

    /// Conversations of a phone (this one included), newest first. `before`: the cursor of the
    /// last thread of the previous page (its last message's time and the thread ID).
    pub fn list_sms_threads(
        &self,
        source: &str,
        before_time: Option<u64>,
        before_thread: Option<&str>,
        limit: u32,
        query: Option<&str>,
    ) -> Result<Vec<SmsThread>> {
        let source = parse_id(source)?.to_string();
        let limit = if limit == 0 { 50 } else { limit.min(500) } as usize;
        let q = query.map(|q| q.trim().to_lowercase()).filter(|q| !q.is_empty());
        let threads = self
            .history
            .one(|t| -> anyhow::Result<Vec<SmsThread>> {
                let mut out = vec![];
                let mut cursor: Option<(u64, String)> = before_time.map(|bt| (bt, before_thread.unwrap_or("").to_string()));
                loop {
                    let page = if q.is_some() { 200 } else { limit };
                    let stats = t.group_stats(COLLECTION, &source, cursor.as_ref().map(|(a, b)| (*a, b.as_str())), page)?;
                    let n = stats.len();
                    for st in stats {
                        cursor = Some((st.last_time, st.group.clone()));
                        let recent = t.by_time(COLLECTION, &source, Some(&st.group), None, THREAD_SCAN, |_| true)?;
                        let msgs: Vec<SmsMessage> = recent.iter().filter_map(to_message).collect();
                        let matched = match &q {
                            Some(q) => match thread_match(t, &source, &st.group, &msgs, st.count as usize, q)? {
                                Some(m) => Some(m),
                                None => continue,
                            },
                            None => None,
                        };
                        let Some(last) = msgs.first().cloned() else { continue };
                        let mut addresses: Vec<String> = vec![];
                        for m in &msgs {
                            if !m.address.is_empty() && !addresses.contains(&m.address) {
                                addresses.push(m.address.clone());
                            }
                        }
                        out.push(SmsThread {
                            source: source.clone(),
                            thread: st.group,
                            addresses,
                            contact_name: msgs.iter().find_map(|m| m.contact_name.clone()),
                            last,
                            unread: st.flagged,
                            count: st.count,
                            matched,
                        });
                        if out.len() >= limit {
                            return Ok(out);
                        }
                    }
                    if q.is_none() || n < page {
                        return Ok(out);
                    }
                }
            })
            .map_err(storage)?;
        Ok(threads)
    }

    /// Messages of a conversation, newest first. `before`: the cursor of the last message of the
    /// previous page (its time and ID). `limit` 0 means 50, at most 500.
    pub fn list_sms(&self, source: &str, thread: &str, before_time: Option<u64>, before_id: Option<&str>, limit: u32) -> Result<Vec<SmsMessage>> {
        let source = parse_id(source)?.to_string();
        let limit = if limit == 0 { 50 } else { limit.min(500) } as usize;
        let before = before_time.map(|t| (t, before_id.unwrap_or("")));
        let rows = self.history.one(|t| t.by_time(COLLECTION, &source, Some(thread), before, limit, |_| true)).map_err(storage)?;
        Ok(rows.iter().filter_map(to_message).collect())
    }

    /// Asks the phone to send a message. Returns at once in state `queued`.
    pub async fn send_sms(&self, source: &str, address: &str, body: &str, sim: Option<u32>) -> Result<SmsSendRequest> {
        let address = address.trim();
        if address.is_empty() || address.len() > MAX_ADDRESS {
            return Err(CoreError::invalid(format!("the address must be 1 to {MAX_ADDRESS} bytes")));
        }
        if body.is_empty() || body.len() > MAX_BODY {
            return Err(CoreError::invalid(format!("the message must be 1 to {MAX_BODY} bytes")));
        }
        let s = self.session_for(source, SMS, CapabilityRole::Sink)?;
        let req = SmsSendRequest {
            request_id: new_request_id(),
            source: s.peer.to_string(),
            address: address.to_string(),
            body: body.to_string(),
            sim,
            state: SmsSendState::Queued,
            error: None,
            message_id: None,
            time: now_ms(),
        };
        self.sms.sends.lock().unwrap().insert(
            req.request_id.clone(),
            Pending { req: req.clone(), deadline: Instant::now() + ANSWER_TIMEOUT },
        );
        let wire = json!({ "request_id": req.request_id, "address": req.address, "body": req.body, "sim": sim });
        if let Err(e) = s.send(msg::SMS_SEND, wire).await {
            self.sms.sends.lock().unwrap().remove(&req.request_id);
            return Err(CoreError::Unreachable(format!("{e:#}")));
        }
        self.ev.info(format!("[sms] send request {} to {}", req.request_id, short(&s.peer)));
        self.ev.emit(HubEvent::SmsSendChanged(req.clone()));
        Ok(req)
    }

    /// Marks a conversation read here at once and asks the phone to mark it read.
    pub async fn sms_mark_read(&self, source: &str, thread: &str) -> Result<()> {
        let id = parse_id(source)?;
        if !valid_key(thread) {
            return Err(CoreError::invalid("bad thread"));
        }
        if id == self.id {
            // This phone's own messages change when its shell reports them read.
            self.ev.emit(HubEvent::SmsMarkReadRequested(SmsMarkReadRequest { thread: thread.to_string(), from: self.id_hex() }));
            return Ok(());
        }
        let src = id.to_string();
        let marked = self
            .history
            .batch(|t| {
                let mut n = 0;
                for mut rec in t.group_items(COLLECTION, &src, thread)? {
                    if rec.flags & FLAG_UNREAD == 0 {
                        continue;
                    }
                    let Some(mut b) = body_of(&rec) else { continue };
                    b.read = true;
                    rec.flags = flags(b.direction, b.read);
                    rec.body = Some(serde_json::to_vec(&b).unwrap_or_default());
                    t.put(COLLECTION, &rec)?;
                    n += 1;
                }
                Ok(n)
            })
            .map_err(storage)?;
        if marked > 0 {
            self.ev.emit(HubEvent::SmsHistoryChanged(SourceRef { source: src }));
        }
        if let Ok(s) = self.session_for(source, SMS, CapabilityRole::Sink) {
            let _ = s.send(msg::SMS_MARK_READ, json!({ "thread": thread })).await;
        }
        Ok(())
    }

    /// A phone's messaging and dialler apps, as it announced them (`sms.info`, `calls.info`), so
    /// a sink can leave their own notifications out of the phone's list. Each is `None` while
    /// unknown (not announced since this device started, or a 0.4.0 phone) and while `sms` /
    /// `calls` is off for that phone. For this device itself: what its shell set.
    pub fn get_phone_apps(&self, source: &str) -> Result<PhoneApps> {
        Ok(self.phone_apps_of(&parse_id(source)?))
    }

    fn phone_apps_of(&self, id: &EndpointId) -> PhoneApps {
        let key = id.to_string();
        if key == self.id_hex() {
            let messaging = if self.offers(SMS, CapabilityRole::Source) {
                self.sms.info.lock().unwrap().get(&key).and_then(|i| i.default_app_id.clone())
            } else {
                None
            };
            return PhoneApps { messaging_app_id: messaging, dialer_app_id: self.calls_own_dialer() };
        }
        PhoneApps { messaging_app_id: self.sms_app_of(id), dialer_app_id: self.calls_dialer_of(id) }
    }

    /// Emits `phone_apps_changed` for each source whose `get_phone_apps` answer changed since it
    /// was last reported (`None`: every paired device, this one and those reported before).
    pub(crate) fn phone_apps_refresh(&self, only: Option<&EndpointId>) {
        let ids: Vec<EndpointId> = match only {
            Some(id) => vec![*id],
            None => {
                let mut keys: Vec<String> = self.trust.lock().unwrap().all().iter().map(|d| d.id.clone()).collect();
                keys.extend(self.sms.phone_apps.lock().unwrap().keys().cloned());
                keys.push(self.id_hex());
                keys.sort();
                keys.dedup();
                keys.iter().filter_map(|k| parse_id(k).ok()).collect()
            }
        };
        for id in ids {
            let now = self.phone_apps_of(&id);
            let key = id.to_string();
            let changed = {
                let mut seen = self.sms.phone_apps.lock().unwrap();
                if seen.get(&key).cloned().unwrap_or_default() == now {
                    false
                } else {
                    if now == PhoneApps::default() {
                        seen.remove(&key);
                    } else {
                        seen.insert(key.clone(), now);
                    }
                    true
                }
            };
            if changed {
                self.ev.emit(HubEvent::PhoneAppsChanged(SourceRef { source: key }));
            }
        }
    }

    /// The SIMs a phone reported (empty until it did, or while it is not connected and has not
    /// been since this device started).
    pub fn list_sms_sims(&self, source: &str) -> Result<Vec<SimInfo>> {
        let source = parse_id(source)?.to_string();
        Ok(self.sms.info.lock().unwrap().get(&source).map(|i| i.sims.clone()).unwrap_or_default())
    }

    /// Deletes this device's copy of a phone's messages (or of every phone's). The next backfill
    /// fills it again while `sms` is on for that phone.
    pub fn clear_sms_history(&self, source: Option<&str>) -> Result<()> {
        let me = self.id_hex();
        let sources = match source {
            Some(s) => {
                let s = parse_id(s)?.to_string();
                if s == me {
                    return Err(CoreError::invalid("this phone's own messages are what other devices sync from; they cannot be cleared"));
                }
                vec![s]
            }
            None => self.history.sources(COLLECTION).map_err(storage)?.into_iter().filter(|s| *s != me).collect(),
        };
        for src in sources {
            let n = self.history.batch(|t| t.delete_source(COLLECTION, &src)).map_err(storage)?;
            self.ev.info(format!("[sms] cleared {n} stored message(s) of {}", &src[..10]));
            self.ev.emit(HubEvent::SmsHistoryChanged(SourceRef { source: src }));
        }
        Ok(())
    }

    pub fn get_sms_settings(&self) -> SmsSettings {
        self.features.lock().unwrap().sms()
    }

    pub fn update_sms_settings(&self, patch: &SmsSettingsPatch) -> Result<SmsSettings> {
        let s = self.features.lock().unwrap().update_sms(patch).map_err(CoreError::InvalidArgument)?;
        if patch.keep_days.is_some() {
            self.prune_sms();
        }
        Ok(s)
    }

    /// Deletes other phones' messages older than `keep_days`, and this phone's old tombstones.
    pub fn prune_sms(&self) {
        self.prune_own_tombstones(&SPEC);
        let cutoff = self.sms_cutoff();
        if cutoff == 0 {
            return;
        }
        match self.history.batch(|t| t.prune_older(COLLECTION, &self.id_hex(), cutoff)) {
            Ok(sources) => {
                for source in sources {
                    self.ev.emit(HubEvent::SmsHistoryChanged(SourceRef { source }));
                }
            }
            Err(e) => self.ev.warn(format!("[sms] pruning failed: {e:#}")),
        }
    }

    /// Fails send requests the phone did not answer in time (the manager's tick).
    pub fn sms_sweep(&self) {
        let failed = expire(&mut self.sms.sends.lock().unwrap(), Instant::now());
        for req in failed {
            self.sms_request_finished(req);
        }
    }

    /// The name a sentence uses for an address: the contact name of the newest stored message
    /// from or to it, else the address.
    fn sms_name_for(&self, source: &str, address: &str) -> String {
        let found = self
            .history
            .one(|t| t.by_time(COLLECTION, source, None, None, 1, |r| to_message(r).is_some_and(|m| m.address == address && m.contact_name.is_some())))
            .ok()
            .and_then(|v| v.first().and_then(to_message))
            .and_then(|m| m.contact_name);
        found.unwrap_or_else(|| address.to_string())
    }

    fn sms_request_finished(&self, req: SmsSendRequest) {
        if let Ok(id) = req.source.parse::<EndpointId>() {
            let kind = if req.state == SmsSendState::Sent { "sms_sent" } else { "sms_failed" };
            let mut detail = vec![("address", req.address.clone()), ("name", self.sms_name_for(&req.source, &req.address))];
            if let Some(sim) = req.sim {
                detail.push(("sim", sim.to_string()));
            }
            self.record_activity(kind, Some(&id), &detail);
        }
        self.ev.info(format!("[sms] send request {}: {:?}{}", req.request_id, req.state, req.error.as_ref().map(|e| format!(" ({e})")).unwrap_or_default()));
        self.ev.emit(HubEvent::SmsSendChanged(req));
    }

    // ---------- sessions ----------

    /// As the phone: tell a sink that just connected about the messaging app and SIMs.
    pub async fn sms_on_ready_source(&self, s: &Arc<Session>) {
        if !self.cap_allowed(&s.peer, SMS, CapabilityRole::Source) {
            return;
        }
        let info = self.sms.info.lock().unwrap().get(&self.id_hex()).cloned();
        if let Some(info) = info {
            let _ = s.send(msg::SMS_INFO, serde_json::to_value(&info).unwrap_or_default()).await;
        }
    }

    /// As a sink: catch up with the phone's messages.
    pub async fn sms_on_ready_sink(&self, s: &Arc<Session>) {
        match self.synced_backfill(s, &SPEC, self.sms_cutoff()).await {
            Ok(Some((_, true))) => self.ev.emit(HubEvent::SmsHistoryChanged(SourceRef { source: s.peer.to_string() })),
            Ok(_) => {}
            Err(e) => self.ev.info(format!("[sms] backfill from {} failed: {e:#}", short(&s.peer))),
        }
    }

    // ---------- receiving ----------

    pub async fn sms_message(self: &Arc<Self>, s: &Arc<Session>, m: Envelope) {
        let tag = short(&s.peer);
        let from_source = matches!(m.ty.as_str(), msg::SMS_CHANGED | msg::SMS_INFO | msg::SMS_SEND_STATE);
        let my_role = if from_source { CapabilityRole::Sink } else { CapabilityRole::Source };
        if !self.cap_allowed(&s.peer, SMS, my_role) {
            self.ev.debug(format!("[sms] ignored {} from {tag} (not allowed)", m.ty));
            return;
        }
        let r: anyhow::Result<()> = match m.ty.as_str() {
            msg::SMS_CHANGED => match self.synced_received(s, &SPEC, &m, self.sms_cutoff()) {
                Ok(Some(changes)) => {
                    self.emit_sms_changes(&s.peer.to_string(), changes, false);
                    Ok(())
                }
                Ok(None) => Ok(()),
                Err(e) => Err(e),
            },
            msg::SMS_INFO => {
                let mut info: SmsInfo = serde_json::from_value(m.body.clone()).unwrap_or_default();
                info.default_app_id = info.default_app_id.map(|a| cut(&a, crate::notifications::MAX_APP_ID));
                info.sims.truncate(MAX_SIMS);
                self.sms.info.lock().unwrap().insert(s.peer.to_string(), info);
                self.phone_apps_refresh(Some(&s.peer));
                Ok(())
            }
            msg::SMS_SEND_STATE => {
                self.on_sms_send_state(&m);
                Ok(())
            }
            msg::SMS_SEND => self.on_sms_send_request(s, &m).await,
            msg::SMS_MARK_READ => {
                let thread = m.str("thread");
                if valid_key(thread) {
                    self.ev.emit(HubEvent::SmsMarkReadRequested(SmsMarkReadRequest { thread: thread.to_string(), from: s.peer.to_string() }));
                }
                Ok(())
            }
            other => {
                self.ev.debug(format!("[{tag}] ignoring {other}"));
                Ok(())
            }
        };
        if let Err(e) = r {
            self.ev.warn(format!("[sms] handling {} from {tag} failed: {e:#}", m.ty));
        }
    }

    fn on_sms_send_state(&self, m: &Envelope) {
        let id = m.str("request_id");
        let Ok(state) = serde_json::from_value::<SmsSendState>(m.body.get("state").cloned().unwrap_or_default()) else { return };
        let error = m.body.get("error").and_then(Value::as_str).map(|e| cut(e, 1024));
        let message_id = m.body.get("message_id").and_then(Value::as_str).map(str::to_string);
        let update = {
            let mut sends = self.sms.sends.lock().unwrap();
            let Some(p) = sends.get_mut(id) else { return };
            if !advance(p, state, error, message_id, Instant::now()) {
                return;
            }
            let req = p.req.clone();
            if matches!(req.state, SmsSendState::Sent | SmsSendState::Failed) {
                sends.remove(id);
            }
            req
        };
        if matches!(update.state, SmsSendState::Sent | SmsSendState::Failed) {
            self.sms_request_finished(update);
        } else {
            self.ev.emit(HubEvent::SmsSendChanged(update));
        }
    }

    /// As the phone: another device asks to send a message.
    async fn on_sms_send_request(&self, s: &Arc<Session>, m: &Envelope) -> anyhow::Result<()> {
        let request_id = m.str("request_id").to_string();
        let address = m.str("address").trim().to_string();
        let body = m.str("body").to_string();
        let sim = m.body.get("sim").and_then(Value::as_u64).map(|v| v as u32);
        if request_id.is_empty() || request_id.len() > 64 {
            return Ok(());
        }
        let refuse = if address.is_empty() || address.len() > MAX_ADDRESS {
            Some("bad address")
        } else if body.is_empty() || body.len() > MAX_BODY {
            Some("bad message text")
        } else {
            None
        };
        if let Some(why) = refuse {
            let _ = s.send(msg::SMS_SEND_STATE, json!({ "request_id": request_id, "state": SmsSendState::Failed, "error": why })).await;
            return Ok(());
        }
        {
            let mut asked = self.sms.asked.lock().unwrap();
            asked.retain(|_, (_, at)| at.elapsed() < ASKED_KEEP);
            asked.insert(request_id.clone(), (s.peer, Instant::now()));
        }
        s.send(msg::SMS_SEND_STATE, json!({ "request_id": request_id, "state": SmsSendState::Sending })).await?;
        self.ev.info(format!("[sms] {} asks to send a message ({})", short(&s.peer), request_id));
        self.ev.emit(HubEvent::SmsSendRequested(SmsToSend { request_id, address, body, sim, from: s.peer.to_string() }));
        Ok(())
    }
}

/// The newest message of a conversation matching `q` (name, address or text), if any: the
/// recent ones first, then the rest.
fn thread_match(t: &Tx<'_>, source: &str, thread: &str, recent: &[SmsMessage], count: usize, q: &str) -> anyhow::Result<Option<SmsMessage>> {
    if let Some(m) = recent.iter().find(|m| matches(m, q)) {
        return Ok(Some(m.clone()));
    }
    if count <= recent.len() {
        return Ok(None);
    }
    let Some(oldest) = recent.last() else { return Ok(None) };
    let hit = t.by_time(COLLECTION, source, Some(thread), Some((oldest.time, &oldest.id)), 1, |r| {
        to_message(r).is_some_and(|m| matches(&m, q))
    })?;
    Ok(hit.first().and_then(to_message))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::HistoryStore;

    const ME: &str = "aa00000000000000000000000000000000000000000000000000000000000000";

    fn posted(id: &str, thread: &str, time: u64, body: &str) -> PostedSms {
        PostedSms {
            id: id.into(),
            thread: thread.into(),
            address: "+15550100".into(),
            contact_name: Some("Sara".into()),
            direction: SmsDirection::Incoming,
            body: body.into(),
            attachments: 0,
            kind: SmsKind::Sms,
            time,
            read: false,
            status: SmsStatus::Received,
            sim: None,
        }
    }

    #[test]
    fn records_round_trip_on_the_wire_with_limits() {
        let mut p = posted("1", "t", 10, &"é".repeat(MAX_BODY));
        p.address = "x".repeat(MAX_ADDRESS + 5);
        let mut rec = posted_record(ME, &p);
        assert_eq!(rec.flags, FLAG_UNREAD);
        rec.seq = 3;
        let m = to_message(&rec).unwrap();
        assert!(m.body.len() <= MAX_BODY && m.address.len() == MAX_ADDRESS);
        let w = to_wire(&rec).unwrap();
        assert!(w.get("source").is_none());
        let back = from_wire(ME, &w).unwrap();
        assert_eq!(to_message(&back), Some(m));
        // A read or outgoing message is not unread.
        assert_eq!(posted_record(ME, &PostedSms { read: true, ..posted("2", "t", 1, "x") }).flags, 0);
        assert_eq!(posted_record(ME, &PostedSms { direction: SmsDirection::Outgoing, ..posted("3", "t", 1, "x") }).flags, 0);
        // Malformed or over-long IDs are dropped; a minimal item parses.
        assert!(from_wire(ME, &json!({"id": "", "seq": 1, "thread": "t", "direction": "incoming"})).is_none());
        assert!(from_wire(ME, &json!({"id": "x".repeat(200), "seq": 1, "thread": "t", "direction": "incoming"})).is_none());
        let min = from_wire(ME, &json!({"id": "9", "seq": 4, "thread": "t", "direction": "incoming", "extra": true})).unwrap();
        assert_eq!(to_message(&min).unwrap().status, SmsStatus::Received);
    }

    #[test]
    fn upserts_are_idempotent_and_count_unread_per_thread() {
        let s = HistoryStore::in_memory(&[1u8; 32]);
        let batch: Vec<Record> = (0..10).map(|i| posted_record(ME, &posted(&i.to_string(), if i < 6 { "t1" } else { "t2" }, 1000 + i, "hello"))).collect();
        let first = s.batch(|t| synced::upsert_own(t, COLLECTION, batch.clone())).unwrap();
        assert_eq!(first.len(), 10);
        assert_eq!(s.own_head(COLLECTION).unwrap(), 10);
        // The shell reports the same messages again: no new seq, nothing to send.
        assert!(s.batch(|t| synced::upsert_own(t, COLLECTION, batch)).unwrap().is_empty());
        assert_eq!(s.own_head(COLLECTION).unwrap(), 10);
        // One is read now: one new seq, one fewer unread.
        let read = posted_record(ME, &PostedSms { read: true, ..posted("2", "t1", 1002, "hello") });
        let changed = s.batch(|t| synced::upsert_own(t, COLLECTION, vec![read])).unwrap();
        assert_eq!(changed[0].0.seq, 11);
        let stats = s.one(|t| t.group_stats(COLLECTION, ME, None, 10)).unwrap();
        assert_eq!(stats.iter().map(|g| (g.group.as_str(), g.count, g.flagged)).collect::<Vec<_>>(), vec![("t2", 4, 4), ("t1", 6, 5)]);
    }

    #[test]
    fn presenting_needs_a_new_unread_recent_incoming_message() {
        let now = 10_000_000;
        let rec = posted_record(ME, &posted("1", "t", now - 1000, "hi"));
        let m = to_message(&rec).unwrap();
        assert!(present(&m, true, false, true, now));
        assert!(!present(&m, false, false, true, now), "an update");
        assert!(!present(&m, true, true, true, now), "a backfill");
        assert!(!present(&m, true, false, false, now), "show_from_others off");
        assert!(!present(&SmsMessage { read: true, ..m.clone() }, true, false, true, now), "already read on the phone");
        assert!(!present(&SmsMessage { direction: SmsDirection::Outgoing, ..m.clone() }, true, false, true, now));
        let old = SmsMessage { time: now - PRESENT_WINDOW.as_millis() as u64 - 1, ..m };
        assert!(!present(&old, true, false, true, now), "an old message from the first import");
    }

    #[test]
    fn send_requests_move_forward_and_time_out() {
        let t0 = Instant::now();
        let req = SmsSendRequest {
            request_id: "r1".into(),
            source: ME.into(),
            address: "+15550100".into(),
            body: "hi".into(),
            sim: None,
            state: SmsSendState::Queued,
            error: None,
            message_id: None,
            time: 0,
        };
        let mut sends = HashMap::new();
        sends.insert("r1".to_string(), Pending { req: req.clone(), deadline: t0 + ANSWER_TIMEOUT });
        sends.insert("r2".to_string(), Pending { req: SmsSendRequest { request_id: "r2".into(), ..req.clone() }, deadline: t0 + ANSWER_TIMEOUT });
        // r1: the phone takes it, which gives it the longer deadline for the result.
        let p = sends.get_mut("r1").unwrap();
        assert!(advance(p, SmsSendState::Sending, None, None, t0 + Duration::from_secs(1)));
        assert!(!advance(p, SmsSendState::Queued, None, None, t0), "never backwards");
        assert!(!advance(p, SmsSendState::Sending, None, None, t0), "not twice");
        // 61 s: r2 was never taken and fails; r1 waits for its result.
        let failed = expire(&mut sends, t0 + ANSWER_TIMEOUT + Duration::from_secs(1));
        assert_eq!(failed.len(), 1);
        assert_eq!((failed[0].request_id.as_str(), failed[0].state), ("r2", SmsSendState::Failed));
        assert!(failed[0].error.as_deref().unwrap().contains("did not answer"));
        // r1 succeeds; the message ID it became is kept.
        let p = sends.get_mut("r1").unwrap();
        assert!(advance(p, SmsSendState::Sent, None, Some("m77".into()), t0));
        assert_eq!(p.req.message_id.as_deref(), Some("m77"));
        assert!(!advance(p, SmsSendState::Failed, None, None, t0), "final");
        // A request the phone took but never finished fails after the result timeout.
        let mut late = HashMap::new();
        let mut p3 = Pending { req: SmsSendRequest { request_id: "r3".into(), ..req }, deadline: t0 + ANSWER_TIMEOUT };
        advance(&mut p3, SmsSendState::Sending, None, None, t0);
        late.insert("r3".to_string(), p3);
        assert!(expire(&mut late, t0 + ANSWER_TIMEOUT + Duration::from_secs(1)).is_empty());
        let failed = expire(&mut late, t0 + RESULT_TIMEOUT + Duration::from_secs(1));
        assert!(failed[0].error.as_deref().unwrap().contains("did not report"));
    }

    #[test]
    fn thread_search_looks_past_the_recent_messages() {
        let s = HistoryStore::in_memory(&[2u8; 32]);
        let mut recs: Vec<Record> = (0..80).map(|i| posted_record(ME, &posted(&format!("{i:03}"), "t1", 1000 + i, "nothing"))).collect();
        recs.push(posted_record(ME, &posted("old", "t1", 10, "the needle")));
        s.batch(|t| synced::upsert_own(t, COLLECTION, recs)).unwrap();
        let found = s
            .one(|t| {
                let recent: Vec<SmsMessage> = t.by_time(COLLECTION, ME, Some("t1"), None, THREAD_SCAN, |_| true)?.iter().filter_map(to_message).collect();
                Ok::<_, anyhow::Error>((thread_match(t, ME, "t1", &recent, 81, "needle")?, thread_match(t, ME, "t1", &recent, 81, "absent")?))
            })
            .unwrap();
        assert_eq!(found.0.map(|m| m.id).as_deref(), Some("old"), "the matching message, found past the recent ones");
        assert_eq!(found.1, None);
    }
}
