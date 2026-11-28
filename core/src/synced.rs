//! History collections synced from a source to its sinks with the machinery notifications use
//! (per-collection sequence numbers and epochs, `history.fetch` backfill, tombstones): SMS
//! (`"sms"`, `sms.rs`) and the call log (`"calls"`, `calls.rs`).
//!
//! - **Source.** The shell reports items in batches (`sms_upsert`, `call_log_upsert`). The core
//!   stores an item and gives it the next sequence number only when something in it changed, so
//!   a shell can report again what it is unsure about; everything of one call happens in one
//!   transaction. Changed items go to every connected sink in the capability's `changed`
//!   message, `{items: [...]}`, in frames of at most 200 items (or about 256 KiB). A deleted item
//!   becomes a tombstone (`{id, seq, removed: true}` on the wire; the row keeps no body), so sinks
//!   that were away learn of it; the source deletes tombstones after `TOMBSTONE_DAYS`.
//! - **Sink.** Items are stored under the device on the other end of the session. A received item
//!   replaces the held one only with a higher `seq`; a tombstone deletes it; an item older than
//!   the sink's own retention is not stored. Live items advance the sync position when they
//!   directly follow it.
//! - **Backfill.** When a session becomes ready, the sink asks `history.fetch {collection,
//!   epoch, since}` as for notifications; the source answers with every item and tombstone after
//!   `since` (no retention on the source: the phone's own store decides what exists) and the sink
//!   applies each frame in one transaction. A different epoch makes the sink start over.
//!
//! Each collection supplies its wire form (`Spec`); the events are its own.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

use anyhow::bail;
use iroh::EndpointId;
use serde_json::{Value, json};

use crate::{
    conn::session::Session,
    error::Result,
    history::{Record, Tx},
    hub::Inner,
    net::short,
    protocol::{Envelope, msg},
    streams::{self, Answer},
    time::now_ms,
    types::CapabilityRole,
};

/// At most this many items per `sms_upsert` / `call_log_upsert` / removal call.
pub const MAX_BATCH: usize = 500;
/// Keys (`id`) and groups (`thread`) are at most this long.
pub const MAX_KEY: usize = 128;
/// A frame (live `changed` message or `history.items`) is flushed at this many items or bytes.
const FRAME_ITEMS: usize = 200;
const FRAME_BYTES: usize = 256 * 1024;
/// The source keeps the tombstone of a deleted item this long, for sinks that were away.
const TOMBSTONE_DAYS: u64 = 180;
const DAY_MS: u64 = 86_400_000;

/// What a synced collection is: its names and its wire form.
pub(crate) struct Spec {
    pub collection: &'static str,
    pub cap: &'static str,
    /// The control message that carries live changes from the source: `{items: [...]}`.
    pub changed: &'static str,
    /// A stored record (not a tombstone) as its wire item, without the tombstone fields.
    pub to_wire: fn(&Record) -> Option<Value>,
    /// A received wire item (not a tombstone) as a record of `source`, with the limits applied;
    /// `None` if it is malformed.
    pub from_wire: fn(&str, &Value) -> Option<Record>,
}

/// A stored record as its wire item: the collection's form, or `{id, seq, removed: true}` for
/// a tombstone.
pub(crate) fn wire_of(spec: &Spec, rec: &Record) -> Value {
    match rec.body.as_ref().and_then(|_| (spec.to_wire)(rec)) {
        Some(v) => v,
        None => json!({ "id": rec.key, "seq": rec.seq, "removed": true }),
    }
}

/// A received wire item as a record of `source` (a tombstone when `removed`).
pub(crate) fn record_of(spec: &Spec, source: &str, v: &Value) -> Option<Record> {
    if v.get("removed").and_then(Value::as_bool).unwrap_or(false) {
        let key = v.get("id")?.as_str()?;
        let seq = v.get("seq")?.as_u64()?;
        return Some(tombstone(source, key, seq, now_ms()));
    }
    (spec.from_wire)(source, v)
}

/// A tombstone row: the key and seq, no body.
pub(crate) fn tombstone(source: &str, key: &str, seq: u64, deleted_at: u64) -> Record {
    Record {
        source: source.to_string(),
        key: key.to_string(),
        seq,
        group: String::new(),
        group_name: String::new(),
        time: 0,
        dismissed_at: Some(deleted_at),
        active: false,
        keep: false,
        icon: None,
        flags: 0,
        body: None,
    }
}

/// A plain record for a synced collection: key, group, time, clear flags and the body.
pub(crate) fn record(source: &str, key: &str, group: &str, time: u64, flags: u64, body: Vec<u8>) -> Record {
    Record {
        source: source.to_string(),
        key: key.to_string(),
        seq: 0,
        group: group.to_string(),
        group_name: String::new(),
        time,
        dismissed_at: None,
        active: true,
        keep: true,
        icon: None,
        flags,
        body: Some(body),
    }
}

pub(crate) fn valid_key(k: &str) -> bool {
    !k.is_empty() && k.len() <= MAX_KEY
}

/// What applying a received record did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Change {
    /// Stored; `existed`: a copy was held before.
    Stored { rec: Record, existed: bool },
    /// A held copy was deleted (the source deleted the item).
    Removed { key: String },
}

/// The source's rule for its own items, in the caller's transaction: each record (its `seq` is
/// ignored) is stored with the next sequence number when it differs from the held one in group,
/// time, flags or body. Returns the stored records, with their new `seq`, and whether a version
/// (not a tombstone) was held before.
pub(crate) fn upsert_own(t: &Tx<'_>, collection: &str, recs: Vec<Record>) -> anyhow::Result<Vec<(Record, bool)>> {
    let mut out = vec![];
    for mut r in recs {
        let held = t.get(collection, &r.source, &r.key)?;
        if held.as_ref().is_some_and(|h| h.body == r.body && h.group == r.group && h.time == r.time && h.flags == r.flags) {
            continue;
        }
        r.seq = t.next_seq(collection)?;
        t.put(collection, &r)?;
        out.push((r, held.is_some_and(|h| h.body.is_some())));
    }
    Ok(out)
}

/// The source's rule for deleted items: each held item (not already a tombstone) becomes one with
/// the next sequence number. Returns the tombstones.
pub(crate) fn remove_own(t: &Tx<'_>, collection: &str, source: &str, keys: &[String]) -> anyhow::Result<Vec<Record>> {
    let mut out = vec![];
    for k in keys {
        match t.get(collection, source, k)? {
            Some(h) if h.body.is_some() => {
                let rec = tombstone(source, k, t.next_seq(collection)?, now_ms());
                t.put(collection, &rec)?;
                out.push(rec);
            }
            _ => {}
        }
    }
    Ok(out)
}

/// The sink's rule for received records of one source, in the caller's transaction (see the
/// module documentation). Records older than `cutoff` (by their time) are not stored. With
/// `live`, the sync position advances over records that directly follow it.
pub(crate) fn apply(t: &Tx<'_>, collection: &str, source: &str, mut recs: Vec<Record>, cutoff: u64, live: bool) -> anyhow::Result<Vec<Change>> {
    recs.sort_by_key(|r| r.seq);
    let mut out = vec![];
    let mut sync = if live { t.sync_state(collection, source)? } else { None };
    for rec in recs {
        if !valid_key(&rec.key) || rec.seq == 0 {
            continue;
        }
        if let Some((_, synced)) = sync.as_mut()
            && rec.seq == *synced + 1
        {
            *synced = rec.seq;
        }
        let held = t.seq_of(collection, source, &rec.key)?;
        if held.is_some_and(|h| h >= rec.seq) {
            continue;
        }
        if rec.body.is_none() {
            if held.is_some() {
                t.delete(collection, source, &rec.key)?;
                out.push(Change::Removed { key: rec.key });
            }
            continue;
        }
        if rec.time < cutoff {
            // Outside this device's retention.
            if held.is_some() {
                t.delete(collection, source, &rec.key)?;
                out.push(Change::Removed { key: rec.key });
            }
            continue;
        }
        t.put(collection, &rec)?;
        out.push(Change::Stored { rec, existed: held.is_some() });
    }
    if let Some((epoch, synced)) = sync {
        t.set_sync_state(collection, source, &epoch, synced)?;
    }
    Ok(out)
}

/// Splits wire items into frames of at most `FRAME_ITEMS` items or about `FRAME_BYTES`.
fn frames(items: Vec<Value>) -> Vec<Vec<Value>> {
    let mut out = vec![];
    let mut cur = vec![];
    let mut bytes = 0usize;
    for v in items {
        bytes += v.to_string().len();
        cur.push(v);
        if cur.len() >= FRAME_ITEMS || bytes >= FRAME_BYTES {
            out.push(std::mem::take(&mut cur));
            bytes = 0;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Sinks being caught up, per collection, so a second ready session does not start another.
#[derive(Default)]
pub(crate) struct SyncedState {
    backfilling: Mutex<HashSet<(EndpointId, &'static str)>>,
}

impl Inner {
    /// Stores this device's changed items in one transaction and sends them to every sink.
    /// Returns the stored records and whether each was held before.
    pub fn synced_upsert(&self, spec: &Spec, recs: Vec<Record>) -> Result<Vec<(Record, bool)>> {
        let stored = self.history.batch(|t| upsert_own(t, spec.collection, recs)).map_err(storage)?;
        let recs: Vec<Record> = stored.iter().map(|(r, _)| r.clone()).collect();
        self.synced_publish(spec, &recs);
        Ok(stored)
    }

    /// Turns this device's items into tombstones and tells every sink. Returns the tombstones.
    pub fn synced_remove(&self, spec: &Spec, keys: &[String]) -> Result<Vec<Record>> {
        let me = self.id_hex();
        let gone = self.history.batch(|t| remove_own(t, spec.collection, &me, keys)).map_err(storage)?;
        self.synced_publish(spec, &gone);
        Ok(gone)
    }

    fn synced_publish(&self, spec: &Spec, recs: &[Record]) {
        if recs.is_empty() {
            return;
        }
        let targets = self.sessions_for(spec.cap, CapabilityRole::Source);
        if targets.is_empty() {
            return;
        }
        for items in frames(recs.iter().map(|r| wire_of(spec, r)).collect()) {
            self.queue_send(targets.clone(), spec.changed, json!({ "items": items }));
        }
    }

    /// A live `changed` message from a source: applies its items. `None` when this device does
    /// not take the capability from that device.
    pub fn synced_received(&self, s: &Session, spec: &Spec, m: &Envelope, cutoff: u64) -> anyhow::Result<Option<Vec<Change>>> {
        if !self.cap_allowed(&s.peer, spec.cap, CapabilityRole::Sink) {
            return Ok(None);
        }
        let src = s.peer.to_string();
        let items = m.body.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        let recs: Vec<Record> = items.iter().filter_map(|v| record_of(spec, &src, v)).collect();
        let changes = self.history.batch(|t| apply(t, spec.collection, &src, recs, cutoff, true))?;
        Ok(Some(changes))
    }

    /// Catches up with a source's collection. Returns how many items arrived and whether this
    /// device's copy changed, or `None` when a backfill from that device already runs or the
    /// capability is not exchanged with it.
    pub async fn synced_backfill(&self, s: &Arc<Session>, spec: &Spec, cutoff: u64) -> anyhow::Result<Option<(usize, bool)>> {
        if !self.cap_allowed(&s.peer, spec.cap, CapabilityRole::Sink) {
            return Ok(None);
        }
        if !self.synced.backfilling.lock().unwrap().insert((s.peer, spec.collection)) {
            return Ok(None);
        }
        let r = self.synced_backfill_inner(s, spec, cutoff).await;
        self.synced.backfilling.lock().unwrap().remove(&(s.peer, spec.collection));
        r.map(Some)
    }

    async fn synced_backfill_inner(&self, s: &Arc<Session>, spec: &Spec, cutoff: u64) -> anyhow::Result<(usize, bool)> {
        let src = s.peer.to_string();
        let store = &self.history;
        let (epoch, since) = store.sync_state(spec.collection, &src)?.unwrap_or_default();
        let mut f = streams::fetch(s, msg::HISTORY_FETCH, json!({ "collection": spec.collection, "epoch": epoch, "since": since })).await?;
        let new_epoch = f.head.get("epoch").and_then(Value::as_str).unwrap_or_default().to_string();
        let head = f.head.get("head").and_then(Value::as_u64).unwrap_or(0);
        let reset = f.head.get("reset").and_then(Value::as_bool).unwrap_or(false);
        let mut changed = false;
        if reset {
            self.ev.info(format!("[{}] {} started its history over; dropping the old copy", spec.cap, short(&s.peer)));
            store.delete_source(spec.collection, &src)?;
            changed = true;
        }
        let (mut count, mut stored) = (0usize, 0usize);
        loop {
            let Some(frame) = f.reader.recv().await? else { bail!("the stream ended before history.end") };
            match frame.ty.as_str() {
                msg::HISTORY_ITEMS => {
                    let items = frame.body.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
                    count += items.len();
                    let recs: Vec<Record> = items.iter().filter_map(|v| record_of(spec, &src, v)).collect();
                    let changes = store.batch(|t| apply(t, spec.collection, &src, recs, cutoff, false))?;
                    stored += changes.iter().filter(|c| matches!(c, Change::Stored { .. })).count();
                    changed |= !changes.is_empty();
                }
                msg::HISTORY_END => break,
                other => bail!("unexpected frame {other}"),
            }
        }
        let synced = if reset || epoch != new_epoch { head } else { since.max(head) };
        store.set_sync_state(spec.collection, &src, &new_epoch, synced)?;
        self.ev.info(format!(
            "[{}] backfill from {}: {count} item(s) received, {stored} stored, now at {synced}",
            spec.cap,
            short(&s.peer)
        ));
        Ok((count, changed))
    }

    /// Answers `history.fetch` for a synced collection: this device's items after `since`.
    pub async fn serve_synced(&self, s: &Session, spec: &Spec, req: &Envelope, a: &mut Answer) -> anyhow::Result<()> {
        if !self.cap_allowed(&s.peer, spec.cap, CapabilityRole::Source) {
            bail!("{} is not shared with this device", spec.cap);
        }
        let store = &self.history;
        let mine = store.own_epoch(spec.collection)?;
        let theirs = req.str("epoch");
        let since = if theirs == mine { req.body.get("since").and_then(Value::as_u64).unwrap_or(0) } else { 0 };
        let reset = !theirs.is_empty() && theirs != mine;
        let head = store.own_head(spec.collection)?;
        let items = store.since(spec.collection, &self.id_hex(), since, 0)?;
        a.ok(json!({ "epoch": mine, "head": head, "reset": reset })).await?;
        let total = items.len();
        for frame in frames(items.iter().map(|r| wire_of(spec, r)).collect()) {
            a.frame(msg::HISTORY_ITEMS, json!({ "items": frame })).await?;
        }
        a.frame(msg::HISTORY_END, json!({ "count": total })).await?;
        self.ev.debug(format!("[{}] served {total} item(s) since {since} to {}", spec.cap, short(&s.peer)));
        Ok(())
    }

    /// Deletes this device's own tombstones older than `TOMBSTONE_DAYS` (hourly, with the
    /// history pruning).
    pub fn prune_own_tombstones(&self, spec: &Spec) {
        let cutoff = now_ms().saturating_sub(TOMBSTONE_DAYS * DAY_MS);
        if let Err(e) = self.history.batch(|t| t.prune_tombstones(spec.collection, &self.id_hex(), cutoff)) {
            self.ev.warn(format!("[{}] pruning tombstones failed: {e:#}", spec.cap));
        }
    }
}

pub(crate) fn storage(e: anyhow::Error) -> crate::error::CoreError {
    crate::error::CoreError::Storage(format!("history: {e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::HistoryStore;

    const C: &str = "sms";
    const SRC: &str = "aa00000000000000000000000000000000000000000000000000000000000000";

    fn rec(key: &str, time: u64, body: &str) -> Record {
        record(SRC, key, "t1", time, 0, body.as_bytes().to_vec())
    }

    #[test]
    fn the_source_gives_a_new_seq_only_to_changes() {
        let s = HistoryStore::in_memory(&[1u8; 32]);
        let first = s.batch(|t| upsert_own(t, C, vec![rec("a", 10, "hi"), rec("b", 20, "there")])).unwrap();
        assert_eq!(first.iter().map(|(r, held)| (r.seq, *held)).collect::<Vec<_>>(), vec![(1, false), (2, false)]);
        // The same again (a shell re-sending what it is unsure about): nothing is stored.
        let again = s.batch(|t| upsert_own(t, C, vec![rec("a", 10, "hi"), rec("b", 20, "there")])).unwrap();
        assert!(again.is_empty());
        assert_eq!(s.own_head(C).unwrap(), 2);
        // A changed flag (read) is a change.
        let mut read = rec("a", 10, "hi");
        read.flags = 1;
        let changed = s.batch(|t| upsert_own(t, C, vec![read, rec("b", 20, "there")])).unwrap();
        assert_eq!(changed.iter().map(|(r, held)| (r.key.as_str(), r.seq, *held)).collect::<Vec<_>>(), vec![("a", 3, true)]);
        // Removal: a tombstone with the next seq; removing again changes nothing.
        let gone = s.batch(|t| remove_own(t, C, SRC, &["b".into(), "unknown".into()])).unwrap();
        assert_eq!(gone.len(), 1);
        assert_eq!((gone[0].seq, gone[0].body.is_none()), (4, true));
        assert!(s.batch(|t| remove_own(t, C, SRC, &["b".into()])).unwrap().is_empty());
        // Re-adding a removed item stores it again, as new.
        assert_eq!(s.batch(|t| upsert_own(t, C, vec![rec("b", 20, "there")])).unwrap()[0].0.seq, 5);
    }

    #[test]
    fn the_sink_applies_by_seq_and_tracks_its_position() {
        let s = HistoryStore::in_memory(&[2u8; 32]);
        s.set_sync_state(C, SRC, "ep", 3).unwrap();
        let mut a = rec("a", 10, "v1");
        a.seq = 4;
        let mut b = rec("b", 10, "v1");
        b.seq = 6;
        let ch = s.batch(|t| apply(t, C, SRC, vec![b.clone(), a.clone()], 0, true)).unwrap();
        assert_eq!(ch.len(), 2);
        assert_eq!(s.sync_state(C, SRC).unwrap(), Some(("ep".into(), 4)), "advances over 4, not over the gap to 6");
        // Older or equal seq: ignored.
        let mut old = rec("a", 10, "v0");
        old.seq = 2;
        assert!(s.batch(|t| apply(t, C, SRC, vec![old, a.clone()], 0, false)).unwrap().is_empty());
        // A tombstone deletes; one for an item never held does nothing.
        let t1 = tombstone(SRC, "a", 7, 1);
        let t2 = tombstone(SRC, "zz", 8, 1);
        assert_eq!(s.batch(|t| apply(t, C, SRC, vec![t1, t2], 0, false)).unwrap(), vec![Change::Removed { key: "a".into() }]);
        assert!(s.get(C, SRC, "a").unwrap().is_none());
        // Outside the retention: not stored, and a held copy goes.
        let mut late = rec("b", 5, "v2");
        late.seq = 9;
        assert_eq!(s.batch(|t| apply(t, C, SRC, vec![late], 8, false)).unwrap(), vec![Change::Removed { key: "b".into() }]);
        let mut fresh = rec("c", 50, "new");
        fresh.seq = 10;
        assert!(matches!(&s.batch(|t| apply(t, C, SRC, vec![fresh], 8, false)).unwrap()[0], Change::Stored { existed: false, .. }));
    }

    #[test]
    fn frames_respect_both_limits() {
        let small: Vec<Value> = (0..450).map(|i| json!({ "id": i })).collect();
        assert_eq!(frames(small).iter().map(Vec::len).collect::<Vec<_>>(), vec![200, 200, 50]);
        let big: Vec<Value> = (0..5).map(|_| json!({ "body": "x".repeat(100_000) })).collect();
        assert_eq!(frames(big).iter().map(Vec::len).collect::<Vec<_>>(), vec![3, 2]);
        assert!(frames(vec![]).is_empty());
    }
}
