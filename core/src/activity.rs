//! The activity record: what happened between devices, kept by the core so every shell shows
//! the same thing and it survives restarts.
//!
//! - Entries live in `history.db` (table `activity`), with `detail` encrypted like notification
//!   text (see `history`); the time, the device and the kind are clear. They are kept for
//!   `NotificationSettings.history_days` and pruned with the history, hourly.
//! - `detail` holds small facts for the sentence a shell writes (`kind`, `size`, `count`,
//!   `first_name`, `address`, `seconds`), never content: no clipboard text, message body or link.
//! - Kinds the core records: `paired`, `unpaired`, `connected`, `disconnected`,
//!   `clipboard_sent`, `clipboard_received`, `files_sent`, `files_received`, `files_failed`,
//!   `link_sent`, `link_received`, `ring_sent`, `ring_received`, `sms_sent`, `sms_failed`,
//!   `call_incoming`, `call_missed`, `call_answered`, `call_outgoing`. A shell adds its own with
//!   `add_activity` (for example `screen_viewed` for an adb session, which the core does not see).
//! - **Connections.** `connected` is recorded when a device comes online and the record does not
//!   already show it connected. When its last session ends, `disconnected` is recorded only if
//!   it is still offline `DISCONNECT_GRACE` later (time: when it went offline; `detail.seconds`:
//!   how long it was connected), so reconnects after a network change and failed dials leave no
//!   trace.

use std::{
    collections::{BTreeMap, HashMap},
    sync::Mutex,
    time::{Duration, Instant},
};

use iroh::EndpointId;

use crate::{
    conn::parse_id,
    error::{CoreError, Result},
    hub::Inner,
    synced::storage,
    time::now_ms,
    types::*,
};

/// A device offline for less than this between two sessions is not recorded as disconnected.
pub const DISCONNECT_GRACE: Duration = Duration::from_secs(30);
const DAY_MS: u64 = 86_400_000;
const MAX_KIND: usize = 64;
const MAX_DETAIL_ENTRIES: usize = 16;
const MAX_DETAIL_KEY: usize = 64;
const MAX_DETAIL_VALUE: usize = 1024;

/// Which devices the record shows as connected.
#[derive(Default)]
pub(crate) struct ActivityState {
    inner: Mutex<Connections>,
}

#[derive(Default)]
struct Connections {
    /// Shown as connected, since when (ms).
    online: HashMap<EndpointId, u64>,
    /// Went offline (ms, and when, for the grace) and not back yet.
    going: HashMap<EndpointId, (u64, Instant)>,
}

/// Checks a kind: 1 to 64 bytes of lowercase letters, digits and `_`.
fn valid_kind(kind: &str) -> bool {
    !kind.is_empty() && kind.len() <= MAX_KIND && kind.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Checks and trims a detail map from a shell.
fn checked_detail(detail: HashMap<String, String>) -> Result<BTreeMap<String, String>> {
    if detail.len() > MAX_DETAIL_ENTRIES {
        return Err(CoreError::invalid(format!("at most {MAX_DETAIL_ENTRIES} detail entries")));
    }
    let mut out = BTreeMap::new();
    for (k, v) in detail {
        if k.is_empty() || k.len() > MAX_DETAIL_KEY || v.len() > MAX_DETAIL_VALUE {
            return Err(CoreError::invalid(format!(
                "detail keys are 1 to {MAX_DETAIL_KEY} bytes and values at most {MAX_DETAIL_VALUE}"
            )));
        }
        out.insert(k, v);
    }
    Ok(out)
}

fn entry(row: crate::history::ActivityRow) -> ActivityEntry {
    let detail: HashMap<String, String> = row.detail.and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    ActivityEntry { id: row.id, time: row.time, device: row.device, kind: row.kind, detail }
}

impl Inner {
    /// Appends an entry and emits `activity_added`. Failures are logged, never returned: the
    /// record must not break what it records.
    pub fn record_activity(&self, kind: &str, device: Option<&EndpointId>, detail: &[(&str, String)]) {
        self.record_activity_at(now_ms(), kind, device.map(|d| d.to_string()), detail.iter().map(|(k, v)| (k.to_string(), v.clone())).collect());
    }

    fn record_activity_at(&self, time: u64, kind: &str, device: Option<String>, detail: BTreeMap<String, String>) -> Option<ActivityEntry> {
        let plain = serde_json::to_vec(&detail).unwrap_or_default();
        match self.history.batch(|t| t.activity_add(time, device.as_deref(), kind, &plain)) {
            Ok(id) => {
                let e = ActivityEntry { id, time, device, kind: kind.to_string(), detail: detail.into_iter().collect() };
                self.ev.emit(HubEvent::ActivityAdded(e.clone()));
                Some(e)
            }
            Err(e) => {
                self.ev.warn(format!("[activity] recording '{kind}' failed: {e:#}"));
                None
            }
        }
    }

    // ---------- commands ----------

    /// A shell's own entry (for example `screen_viewed` for an adb session).
    pub fn add_activity(&self, kind: &str, device_id: Option<&str>, detail: HashMap<String, String>) -> Result<ActivityEntry> {
        if !valid_kind(kind) {
            return Err(CoreError::invalid(format!("kind must be 1 to {MAX_KIND} bytes of a-z, 0-9 and _")));
        }
        let device = device_id.map(|d| parse_id(d).map(|id| id.to_string())).transpose()?;
        let detail = checked_detail(detail)?;
        self.record_activity_at(now_ms(), kind, device, detail)
            .ok_or_else(|| CoreError::Storage("the activity record could not be written".into()))
    }

    /// Entries of one device (or all), newest first. `limit` 0 means 100, at most 500.
    pub fn list_activity(&self, device_id: Option<&str>, before_id: Option<u64>, limit: u32) -> Result<Vec<ActivityEntry>> {
        let device = device_id.map(|d| parse_id(d).map(|id| id.to_string())).transpose()?;
        let limit = if limit == 0 { 100 } else { limit.min(500) } as usize;
        let rows = self.history.batch(|t| t.activity_list(device.as_deref(), before_id, limit)).map_err(storage)?;
        Ok(rows.into_iter().map(entry).collect())
    }

    /// Deletes the entries of one device (or all). Returns how many.
    pub fn clear_activity(&self, device_id: Option<&str>) -> Result<u32> {
        let device = device_id.map(|d| parse_id(d).map(|id| id.to_string())).transpose()?;
        let n = self.history.batch(|t| t.activity_clear(device.as_deref())).map_err(storage)?;
        self.ev.info(format!("[activity] cleared {n} entr{}", if n == 1 { "y" } else { "ies" }));
        Ok(n as u32)
    }

    /// Deletes entries older than `history_days` (with the hourly history pruning).
    pub fn prune_activity(&self) {
        let days = self.features.lock().unwrap().notifications().history_days as u64;
        let cutoff = now_ms().saturating_sub(days * DAY_MS);
        if let Err(e) = self.history.batch(|t| t.activity_prune(cutoff)) {
            self.ev.warn(format!("[activity] pruning failed: {e:#}"));
        }
    }

    // ---------- connections ----------

    /// A session to a device became ready.
    pub fn activity_online(&self, peer: &EndpointId) {
        let new = {
            let mut st = self.activity.inner.lock().unwrap();
            st.going.remove(peer);
            match st.online.get(peer) {
                Some(_) => false,
                None => {
                    st.online.insert(*peer, now_ms());
                    true
                }
            }
        };
        if new {
            self.record_activity("connected", Some(peer), &[]);
        }
    }

    /// The last session to a device ended: `disconnected` follows unless it is back within the
    /// grace (`activity_sweep`).
    pub fn activity_offline(&self, peer: &EndpointId) {
        let mut st = self.activity.inner.lock().unwrap();
        if st.online.contains_key(peer) {
            st.going.insert(*peer, (now_ms(), Instant::now()));
        }
    }

    /// Records `disconnected` for devices offline for longer than the grace (the manager's tick).
    pub fn activity_sweep(&self) {
        let due: Vec<(EndpointId, u64, u64)> = {
            let mut st = self.activity.inner.lock().unwrap();
            let gone: Vec<(EndpointId, u64)> =
                st.going.iter().filter(|(_, (_, at))| at.elapsed() >= self.timing.disconnect_grace).map(|(p, (went, _))| (*p, *went)).collect();
            let mut due = vec![];
            for (p, went) in gone {
                st.going.remove(&p);
                if self.live_session(&p).is_none()
                    && let Some(since) = st.online.remove(&p)
                {
                    due.push((p, since, went));
                }
            }
            due
        };
        for (peer, since, went) in due {
            let seconds = went.saturating_sub(since) / 1000;
            let detail = BTreeMap::from([("seconds".to_string(), seconds.to_string())]);
            self.record_activity_at(went, "disconnected", Some(peer.to_string()), detail);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_and_details_are_checked() {
        assert!(valid_kind("screen_viewed") && valid_kind("x1"));
        assert!(!valid_kind("") && !valid_kind("Screen") && !valid_kind("a b") && !valid_kind(&"a".repeat(65)));
        let ok = HashMap::from([("seconds".to_string(), "12".to_string())]);
        assert_eq!(checked_detail(ok).unwrap().get("seconds").map(String::as_str), Some("12"));
        let many: HashMap<String, String> = (0..17).map(|i| (format!("k{i}"), String::new())).collect();
        assert!(checked_detail(many).is_err());
        assert!(checked_detail(HashMap::from([(String::new(), "v".into())])).is_err());
        assert!(checked_detail(HashMap::from([("k".into(), "v".repeat(MAX_DETAIL_VALUE + 1))])).is_err());
    }
}
