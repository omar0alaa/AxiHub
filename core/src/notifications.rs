//! The `notifications` capability: a notification on a source device (the phone) appears on the
//! sinks (tablet, PC), can be answered or dismissed there, and is kept in a history every device
//! can browse, including while the source is unreachable.
//!
//! **Source.** The shell reports notifications with `notification_posted` / `notification_removed`.
//! The core applies the app's mode (`sync`, `no_history`, `off`; default `sync`), gives each
//! change the next per-source sequence number, stores the item (its own history) and forwards it
//! to every connected sink as `notifications.posted` / `notifications.removed`. An `off` app is
//! recorded in the app list and nothing else: it never leaves the device. A `no_history` item is
//! forwarded with `keep: false`; when it is dismissed, its content is dropped everywhere and the
//! source keeps only a tombstone (key, seq, app, times) so devices that were away learn of the
//! dismissal. Icons are stored once by SHA-256 (`<data_dir>/icons/<hash>.png`) and fetched by
//! sinks on a data stream (`notifications.icon`).
//!
//! **Sink.** Items from each source are stored under that source (never under a source named in
//! the message: the source is the device on the other end of the session). An update replaces the
//! stored item only if its `seq` is higher. Actions and replies go to the source
//! (`notifications.action`), which must be connected. A dismissal goes to the source
//! (`notifications.dismiss`) and is also remembered locally until the source confirms it with
//! `notifications.removed`, so it is delivered on reconnect if the source was away and is not
//! undone by an older copy arriving meanwhile. The source then tells every sink, so a dismissal on
//! one sink reaches all.
//!
//! **Backfill.** When a session to a source becomes ready, the sink opens a data stream
//! `history.fetch {collection, epoch, since}`: `since` is the highest sequence number it holds
//! without gaps for that source, `epoch` the source's history ID it last saw. The source answers
//! `stream.ok {epoch, head, reset, policy}` and then `history.items` frames with every item (and
//! tombstone) whose `seq > since` within its retention, and `history.end`. A different epoch means
//! the source's history started over: the sink drops what it held and takes everything. The
//! `policy` lists the source's apps that are not `sync`, and the sink removes what it holds for
//! them (dismissed `no_history` items; everything of an `off` app), so a sink that was away when
//! the user changed a mode still ends up without what it must not keep. A mode change is also sent
//! live as `notifications.policy`. The collection name makes the same messages and storage serve
//! SMS and the call log (`synced.rs`).
//!
//! **Retention.** Each device deletes items whose last change (post or dismissal) is older than
//! its `history_days`, hourly and when the setting changes; a source serves backfill only within
//! its own retention.
//!
//! **Phase 3 (0.6.0, capability version 2).** A sink can list a source's apps and change their
//! modes from afar: data-stream requests `notifications.apps {}` (answer `{apps}`) and
//! `notifications.set_mode {app_id, mode}` (refused unless the source's
//! `allow_remote_app_modes`). A 0.4.0 source refuses both as unsupported. A source sends
//! `notifications.apps_changed {}` when an app appears or a mode changes. And a notification of
//! a phone's messaging or dialler app is not presented on a device that exchanges `sms` or
//! `calls` with that phone (it shows the message or call itself).

use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex, Weak},
    time::Duration,
};

use anyhow::{Context, bail};
use iroh::EndpointId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;

use crate::{
    caps::NOTIFICATIONS,
    conn::{parse_id, session::Session},
    error::{CoreError, Result},
    history::{HistoryStore, ListFilter, Record},
    hub::Inner,
    net::short,
    protocol::{Envelope, msg},
    streams::{self, Answer},
    time::now_ms,
    types::*,
};

/// The history collection of this capability. SMS (`"sms"`) and the call log (`"calls"`) use the same store and
/// backfill messages (`synced.rs`).
pub const COLLECTION: &str = "notifications";
pub const MAX_KEY: usize = 512;
pub const MAX_APP_ID: usize = 256;
pub const MAX_TITLE: usize = 1024;
pub const MAX_TEXT: usize = 32 * 1024;
pub const MAX_ACTIONS: usize = 10;
pub const MAX_ICON: usize = 512 * 1024;
/// A `history.items` frame is flushed at this size (the control framing caps a message at 1 MiB).
const FRAME_BYTES: usize = 256 * 1024;
/// How long a sink waits for a new item's icon before telling the shell about the item.
const ICON_WAIT: Duration = Duration::from_secs(3);
pub const PRUNE_INTERVAL: Duration = Duration::from_secs(3600);
const DAY_MS: u64 = 86_400_000;

/// The encrypted part of a stored notification.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
struct Body {
    #[serde(default)]
    title: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    actions: Vec<NotificationAction>,
}

/// A notification on the wire (posted, and in backfill frames).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub(crate) struct WireItem {
    pub key: String,
    pub seq: u64,
    #[serde(default)]
    pub app_id: String,
    #[serde(default)]
    pub app_name: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub time: u64,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub actions: Vec<NotificationAction>,
    pub state: NotificationState,
    #[serde(default)]
    pub dismissed_at: Option<u64>,
    /// May be kept after dismissal (the app's mode is `sync`).
    #[serde(default = "yes")]
    pub keep: bool,
    /// Dismissed and not to be kept: delete any copy.
    #[serde(default)]
    pub tombstone: bool,
}

fn yes() -> bool {
    true
}

pub(crate) fn is_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `s` cut to at most `max` bytes, at a character boundary.
pub(crate) fn cut(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

fn body_of(rec: &Record) -> Option<Body> {
    rec.body.as_ref().and_then(|b| serde_json::from_slice(b).ok())
}

/// A stored record as the contract's item (`None` for a tombstone).
pub(crate) fn to_item(rec: &Record) -> Option<NotificationItem> {
    let b = body_of(rec)?;
    Some(NotificationItem {
        source: rec.source.clone(),
        key: rec.key.clone(),
        seq: rec.seq,
        app_id: rec.group.clone(),
        app_name: rec.group_name.clone(),
        title: b.title,
        text: b.text,
        time: rec.time,
        icon: rec.icon.clone(),
        actions: b.actions,
        state: if rec.active { NotificationState::Active } else { NotificationState::Dismissed },
        dismissed_at: rec.dismissed_at,
    })
}

pub(crate) fn to_wire(rec: &Record) -> WireItem {
    let b = body_of(rec);
    WireItem {
        key: rec.key.clone(),
        seq: rec.seq,
        app_id: rec.group.clone(),
        app_name: rec.group_name.clone(),
        title: b.as_ref().map(|b| b.title.clone()).unwrap_or_default(),
        text: b.as_ref().map(|b| b.text.clone()).unwrap_or_default(),
        time: rec.time,
        icon: if b.is_some() { rec.icon.clone() } else { None },
        actions: b.map(|b| b.actions).unwrap_or_default(),
        state: if rec.active { NotificationState::Active } else { NotificationState::Dismissed },
        dismissed_at: rec.dismissed_at,
        keep: rec.keep,
        tombstone: rec.body.is_none(),
    }
}

/// A received item as a record of `source`, with the limits applied.
pub(crate) fn from_wire(source: &str, w: &WireItem) -> Record {
    let body = Body {
        title: cut(&w.title, MAX_TITLE),
        text: cut(&w.text, MAX_TEXT),
        actions: w.actions.iter().take(MAX_ACTIONS).cloned().collect(),
    };
    Record {
        source: source.to_string(),
        key: w.key.clone(),
        seq: w.seq,
        group: cut(&w.app_id, MAX_APP_ID),
        group_name: cut(&w.app_name, MAX_APP_ID),
        time: w.time,
        dismissed_at: if w.state == NotificationState::Dismissed { Some(w.dismissed_at.unwrap_or(w.time)) } else { None },
        active: w.state == NotificationState::Active,
        keep: w.keep,
        icon: w.icon.clone().filter(|h| is_hash(h)),
        flags: 0,
        body: Some(serde_json::to_vec(&body).unwrap_or_default()),
    }
}

/// What applying a received item did, for the event.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Applied {
    /// Older than what is held, or nothing to do.
    Unchanged,
    /// Stored. `existed`: an older copy was held. `is_new`: new or posted again with new content.
    Stored { item: NotificationItem, is_new: bool, existed: bool },
    /// A held copy was dismissed or removed.
    Removed { item: Option<NotificationItem> },
}

/// The sink's rules for one received item (live or backfill), on the store alone so they can be
/// tested without a network.
pub(crate) fn apply_received(store: &HistoryStore, source: &str, w: &WireItem, cutoff: u64) -> anyhow::Result<Applied> {
    if w.key.is_empty() || w.key.len() > MAX_KEY {
        return Ok(Applied::Unchanged);
    }
    let existing = store.get(COLLECTION, source, &w.key)?;
    if existing.as_ref().is_some_and(|e| e.seq >= w.seq) {
        return Ok(Applied::Unchanged);
    }
    let dismissed = |e: &Record| {
        let mut item = to_item(e)?;
        item.state = NotificationState::Dismissed;
        item.dismissed_at = Some(w.dismissed_at.or(e.dismissed_at).unwrap_or_else(now_ms));
        Some(item)
    };
    // The source said this app may not leave the device (a late message): drop any copy.
    let policy = store.policy(COLLECTION, source)?;
    if policy.get(&w.app_id).is_some_and(|m| m == "off") {
        return Ok(match existing {
            Some(e) => {
                store.delete(COLLECTION, source, &w.key)?;
                Applied::Removed { item: dismissed(&e) }
            }
            None => Applied::Unchanged,
        });
    }
    let pending = store.pending_time(COLLECTION, source, &w.key)?;
    let mut w = w.clone();
    if policy.get(&w.app_id).is_some_and(|m| m == "no_history") {
        w.keep = false;
    }
    let w = &w;
    // Dismissed and not to be kept: delete any copy.
    if w.tombstone || (w.state == NotificationState::Dismissed && !w.keep) {
        store.remove_pending(COLLECTION, source, &w.key)?;
        return Ok(match existing {
            Some(e) => {
                store.delete(COLLECTION, source, &w.key)?;
                Applied::Removed { item: if e.active { dismissed(&e) } else { None } }
            }
            None => Applied::Unchanged,
        });
    }
    let mut rec = from_wire(source, w);
    if !rec.active {
        store.remove_pending(COLLECTION, source, &w.key)?;
    } else if let Some(t) = pending {
        // Dismissed here while the source was away; it has not confirmed yet.
        rec.active = false;
        rec.dismissed_at = Some(t);
        if !rec.keep {
            if existing.is_some() {
                store.delete(COLLECTION, source, &w.key)?;
            }
            return Ok(Applied::Unchanged);
        }
    }
    if !rec.active && rec.last_time() < cutoff {
        // Outside this device's retention.
        if existing.is_some() {
            store.delete(COLLECTION, source, &w.key)?;
        }
        return Ok(Applied::Unchanged);
    }
    store.put(COLLECTION, &rec)?;
    let item = to_item(&rec).context("encoding the item")?;
    let content_changed = existing.as_ref().and_then(body_of).is_none_or(|old| {
        let new = body_of(&rec).unwrap_or_default();
        old.title != new.title || old.text != new.text
    });
    let was_active = existing.as_ref().is_some_and(|e| e.active);
    let is_new = rec.active && (!was_active || content_changed);
    Ok(Applied::Stored { item, is_new, existed: existing.is_some() })
}

/// Applies a source's policy (its apps that are not `sync`) to what this device holds of it.
/// Returns the active items that were removed (to withdraw) and whether anything changed.
pub(crate) fn apply_policy(store: &HistoryStore, source: &str, modes: &BTreeMap<String, String>) -> anyhow::Result<(Vec<NotificationItem>, bool)> {
    store.set_policy(COLLECTION, source, modes)?;
    let mut withdrawn = vec![];
    let mut changed = false;
    for (app, mode) in modes {
        match mode.as_str() {
            "no_history" => changed |= store.clear_dismissed(COLLECTION, source, Some(app), false)? > 0,
            "off" => {
                for rec in store.group_items(COLLECTION, source, app)? {
                    if rec.active
                        && let Some(mut item) = to_item(&rec)
                    {
                        item.state = NotificationState::Dismissed;
                        item.dismissed_at = Some(now_ms());
                        withdrawn.push(item);
                    }
                    store.delete(COLLECTION, source, &rec.key)?;
                    changed = true;
                }
            }
            _ => {}
        }
    }
    Ok((withdrawn, changed))
}

/// A message to send, in order, to some sessions.
pub(crate) struct Outgoing {
    pub targets: Vec<Arc<Session>>,
    pub ty: &'static str,
    pub body: Value,
}

pub(crate) struct NotifState {
    pub store: Arc<HistoryStore>,
    pub icon_dir: PathBuf,
    backfilling: Mutex<HashSet<EndpointId>>,
    fetching: Mutex<HashSet<String>>,
    out: mpsc::UnboundedSender<Outgoing>,
}

impl NotifState {
    pub fn new(store: Arc<HistoryStore>, icon_dir: PathBuf) -> (Self, mpsc::UnboundedReceiver<Outgoing>) {
        let (out, rx) = mpsc::unbounded_channel();
        (
            NotifState { store, icon_dir, backfilling: Mutex::new(HashSet::new()), fetching: Mutex::new(HashSet::new()), out },
            rx,
        )
    }

    fn icon_path(&self, hash: &str) -> PathBuf {
        self.icon_dir.join(format!("{hash}.png"))
    }

    /// Stores an icon under its hash (atomic; never overwrites).
    fn save_icon(&self, hash: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
        let path = self.icon_path(hash);
        if !path.exists() {
            std::fs::create_dir_all(&self.icon_dir)?;
            let tmp = self.icon_dir.join(format!("{hash}.{}.tmp", rand::random::<u32>()));
            std::fs::write(&tmp, bytes)?;
            std::fs::rename(&tmp, &path)?;
        }
        Ok(path)
    }
}

/// Sends queued messages in order (so a removal never overtakes the post it removes).
pub(crate) async fn run_sender(hub: Weak<Inner>, mut rx: mpsc::UnboundedReceiver<Outgoing>) {
    while let Some(o) = rx.recv().await {
        for s in o.targets {
            if let Err(e) = s.send(o.ty, o.body.clone()).await
                && let Some(inner) = hub.upgrade()
            {
                inner.ev.debug(format!("[notifications] sending {} to {} failed: {e:#}", o.ty, short(&s.peer)));
            }
        }
    }
}

fn storage(e: anyhow::Error) -> CoreError {
    CoreError::Storage(format!("history: {e:#}"))
}

/// A failed request to a source: refused (`failed`, for example an older core that does not
/// know the request) or lost (`unreachable`).
fn remote_error(e: anyhow::Error) -> CoreError {
    match e.downcast_ref::<streams::Refused>() {
        Some(r) if r.0.starts_with("unsupported request") => {
            CoreError::Failed("that device runs an older AxiHub version that cannot do this".into())
        }
        Some(r) => CoreError::Failed(r.0.clone()),
        None => CoreError::Unreachable(format!("{e:#}")),
    }
}

/// Whether a notification is the phone's own copy of a message or call this device shows
/// itself (the SMS and calls duplicate rule): its app is the phone's messaging or dialler app.
pub(crate) fn is_phone_duplicate(app_id: &str, sms_app: Option<&str>, dialer_app: Option<&str>) -> bool {
    sms_app == Some(app_id) || dialer_app == Some(app_id)
}

impl Inner {
    /// Queues a control message for some sessions; queued messages go out in order (shared by the
    /// capabilities that need ordering: notifications, SMS, calls).
    pub(crate) fn queue_send(&self, targets: Vec<Arc<Session>>, ty: &'static str, body: Value) {
        if !targets.is_empty() {
            let _ = self.notif.out.send(Outgoing { targets, ty, body });
        }
    }

    fn notif_broadcast(&self, ty: &'static str, body: Value) {
        self.queue_send(self.sessions_for(NOTIFICATIONS, CapabilityRole::Source), ty, body);
    }

    fn history_cutoff(&self) -> u64 {
        let days = self.features.lock().unwrap().notifications().history_days as u64;
        now_ms().saturating_sub(days * DAY_MS)
    }

    fn app_mode(&self, app_id: &str) -> anyhow::Result<NotificationAppMode> {
        Ok(self
            .notif
            .store
            .group(COLLECTION, app_id)?
            .and_then(|g| NotificationAppMode::parse(&g.mode))
            .unwrap_or(NotificationAppMode::Sync))
    }

    fn policy_map(&self) -> anyhow::Result<BTreeMap<String, String>> {
        Ok(self
            .notif
            .store
            .groups(COLLECTION)?
            .into_iter()
            .filter(|g| g.mode != "sync")
            .map(|g| (g.group, g.mode))
            .collect())
    }

    // ---------- source commands ----------

    fn ensure_source(&self) -> Result<()> {
        if self.notification_source {
            Ok(())
        } else {
            Err(CoreError::invalid(
                "this device is not a notification source (start the hub with HubConfig.notification_source = true)",
            ))
        }
    }

    pub fn notification_posted(&self, p: PostedNotification) -> Result<()> {
        self.ensure_running()?;
        self.ensure_source()?;
        if p.key.is_empty() || p.key.len() > MAX_KEY {
            return Err(CoreError::invalid(format!("key must be 1 to {MAX_KEY} bytes")));
        }
        if p.app_id.trim().is_empty() || p.app_id.len() > MAX_APP_ID {
            return Err(CoreError::invalid(format!("app_id must be 1 to {MAX_APP_ID} bytes")));
        }
        let store = &self.notif.store;
        let now = now_ms();
        let app_name = if p.app_name.trim().is_empty() { p.app_id.clone() } else { cut(&p.app_name, MAX_APP_ID) };
        let new_app = store.group(COLLECTION, &p.app_id).map_err(storage)?.is_none_or(|g| g.name != app_name);
        store.touch_group(COLLECTION, &p.app_id, &app_name, now, "sync").map_err(storage)?;
        if new_app {
            self.notification_apps_changed();
        }
        let mode = self.app_mode(&p.app_id).map_err(storage)?;
        if mode == NotificationAppMode::Off {
            return Ok(());
        }
        let icon = match &p.icon_png {
            Some(png) if !png.is_empty() && png.len() <= MAX_ICON => {
                let hash = data_encoding::HEXLOWER.encode(&Sha256::digest(png));
                self.notif.save_icon(&hash, png)?;
                Some(hash)
            }
            Some(png) if png.len() > MAX_ICON => {
                self.ev.debug(format!("[notifications] icon of {} bytes is over the limit; dropped", png.len()));
                None
            }
            _ => None,
        };
        let body = Body {
            title: cut(&p.title, MAX_TITLE),
            text: cut(&p.text, MAX_TEXT),
            actions: p.actions.into_iter().take(MAX_ACTIONS).collect(),
        };
        let seq = store.next_seq(COLLECTION).map_err(storage)?;
        let rec = Record {
            source: self.id_hex(),
            key: p.key,
            seq,
            group: p.app_id,
            group_name: app_name,
            time: if p.time == 0 { now } else { p.time },
            dismissed_at: None,
            active: true,
            keep: mode == NotificationAppMode::Sync,
            icon,
            flags: 0,
            body: Some(serde_json::to_vec(&body).unwrap_or_default()),
        };
        store.put(COLLECTION, &rec).map_err(storage)?;
        self.notif_broadcast(msg::NOTIF_POSTED, serde_json::to_value(to_wire(&rec)).unwrap_or_default());
        Ok(())
    }

    pub fn notification_removed(&self, key: &str) -> Result<()> {
        self.ensure_running()?;
        self.ensure_source()?;
        self.source_dismiss(key).map_err(storage)?;
        Ok(())
    }

    /// Marks one of this device's notifications dismissed and tells the sinks. False if it was
    /// unknown or already dismissed.
    fn source_dismiss(&self, key: &str) -> anyhow::Result<bool> {
        let store = &self.notif.store;
        let Some(mut rec) = store.get(COLLECTION, &self.id_hex(), key)? else { return Ok(false) };
        if !rec.active {
            return Ok(false);
        }
        rec.seq = store.next_seq(COLLECTION)?;
        rec.active = false;
        rec.dismissed_at = Some(now_ms());
        // The app's mode now decides (it may have changed since the item was posted).
        rec.keep = rec.keep && self.app_mode(&rec.group)? == NotificationAppMode::Sync;
        if !rec.keep {
            rec.body = None;
            rec.icon = None;
        }
        store.put(COLLECTION, &rec)?;
        self.notif_broadcast(msg::NOTIF_REMOVED, removed_body(&rec));
        Ok(true)
    }

    pub fn list_notification_apps(&self) -> Result<Vec<NotificationApp>> {
        Ok(self
            .notif
            .store
            .groups(COLLECTION)
            .map_err(storage)?
            .into_iter()
            .map(|g| NotificationApp {
                app_name: g.name,
                mode: NotificationAppMode::parse(&g.mode).unwrap_or(NotificationAppMode::Sync),
                last_seen: g.last_seen,
                app_id: g.group,
            })
            .collect())
    }

    pub fn set_notification_app_mode(&self, app_id: &str, mode: NotificationAppMode) -> Result<()> {
        if app_id.trim().is_empty() || app_id.len() > MAX_APP_ID {
            return Err(CoreError::invalid(format!("app_id must be 1 to {MAX_APP_ID} bytes")));
        }
        let store = &self.notif.store;
        let me = self.id_hex();
        store.set_group_mode(COLLECTION, app_id, mode.as_str()).map_err(storage)?;
        match mode {
            NotificationAppMode::Sync => {}
            NotificationAppMode::NoHistory => {
                store.clear_dismissed(COLLECTION, &me, Some(app_id), true).map_err(storage)?;
            }
            NotificationAppMode::Off => {
                for mut rec in store.group_items(COLLECTION, &me, app_id).map_err(storage)? {
                    if rec.body.is_none() {
                        continue;
                    }
                    if rec.active {
                        rec.seq = store.next_seq(COLLECTION).map_err(storage)?;
                        rec.active = false;
                        rec.dismissed_at = Some(now_ms());
                    }
                    rec.keep = false;
                    rec.body = None;
                    rec.icon = None;
                    store.put(COLLECTION, &rec).map_err(storage)?;
                }
            }
        }
        self.ev.info(format!("[notifications] app '{app_id}' is now {}", mode.as_str()));
        let policy = self.policy_map().map_err(storage)?;
        self.notif_broadcast(msg::NOTIF_POLICY, json!({ "apps": policy }));
        self.notification_apps_changed();
        Ok(())
    }

    /// This device's app list or a mode changed: its own views and every sink reload
    /// (`remote_notification_apps_changed`).
    fn notification_apps_changed(&self) {
        self.notif_broadcast(msg::NOTIF_APPS_CHANGED, json!({}));
        self.ev.emit(HubEvent::RemoteNotificationAppsChanged(SourceRef { source: self.id_hex() }));
    }

    // ---------- a source's apps, from another device ----------

    /// Asks a notification source for its apps and their modes.
    pub async fn list_remote_notification_apps(&self, source: &str) -> Result<Vec<NotificationApp>> {
        let id = parse_id(source)?;
        if id == self.id {
            return self.list_notification_apps();
        }
        let s = self.session_for(source, NOTIFICATIONS, CapabilityRole::Sink)?;
        let f = streams::fetch(&s, msg::NOTIF_APPS, json!({})).await.map_err(remote_error)?;
        let apps: Vec<NotificationApp> = serde_json::from_value(f.head.get("apps").cloned().unwrap_or_default())
            .map_err(|e| CoreError::Failed(format!("the source sent a bad app list: {e}")))?;
        Ok(apps)
    }

    /// Asks a notification source to change an app's mode, as if set there. Refused when the
    /// source does not allow it (`allow_remote_app_modes`).
    pub async fn set_remote_notification_app_mode(&self, source: &str, app_id: &str, mode: NotificationAppMode) -> Result<()> {
        let id = parse_id(source)?;
        if id == self.id {
            return self.set_notification_app_mode(app_id, mode);
        }
        if app_id.trim().is_empty() || app_id.len() > MAX_APP_ID {
            return Err(CoreError::invalid(format!("app_id must be 1 to {MAX_APP_ID} bytes")));
        }
        let s = self.session_for(source, NOTIFICATIONS, CapabilityRole::Sink)?;
        streams::fetch(&s, msg::NOTIF_SET_MODE, json!({ "app_id": app_id, "mode": mode })).await.map_err(remote_error)?;
        self.ev.info(format!("[notifications] asked {} to set '{app_id}' to {}", short(&id), mode.as_str()));
        Ok(())
    }

    /// Answers `notifications.apps`: this source's apps and modes.
    pub async fn serve_notification_apps(&self, s: &Session, a: &mut Answer) -> anyhow::Result<()> {
        if !self.cap_allowed(&s.peer, NOTIFICATIONS, CapabilityRole::Source) {
            bail!("notifications are not shared with this device");
        }
        let apps = self.list_notification_apps().map_err(|e| anyhow::anyhow!("{e}"))?;
        a.ok(json!({ "apps": apps })).await
    }

    /// Answers `notifications.set_mode`: applies it as if set here, unless refused.
    pub async fn serve_notification_set_mode(&self, s: &Session, req: &Envelope, a: &mut Answer) -> anyhow::Result<()> {
        if !self.cap_allowed(&s.peer, NOTIFICATIONS, CapabilityRole::Source) {
            bail!("notifications are not shared with this device");
        }
        if !self.features.lock().unwrap().notifications().allow_remote_app_modes {
            bail!("this device does not allow other devices to change its apps' modes");
        }
        let app_id = req.str("app_id");
        let mode = NotificationAppMode::parse(req.str("mode")).context("unknown mode")?;
        self.set_notification_app_mode(app_id, mode).map_err(|e| anyhow::anyhow!("{e}"))?;
        self.ev.info(format!("[notifications] {} set '{app_id}' to {}", short(&s.peer), mode.as_str()));
        a.ok(json!({})).await
    }

    // ---------- sink commands ----------

    pub fn list_notifications(
        &self,
        source: &str,
        state: NotificationListState,
        before_seq: Option<u64>,
        limit: u32,
        query: Option<&str>,
        app_id: Option<&str>,
    ) -> Result<Vec<NotificationItem>> {
        let source = parse_id(source)?.to_string();
        let limit = if limit == 0 { 50 } else { limit.min(500) } as usize;
        let q = query.map(|q| q.trim().to_lowercase()).filter(|q| !q.is_empty());
        let f = ListFilter {
            active_only: state == NotificationListState::Active,
            before_seq,
            group: app_id.filter(|a| !a.is_empty()),
            limit,
        };
        let rows = self
            .notif
            .store
            .list(COLLECTION, &source, &f, |rec| match &q {
                None => true,
                Some(q) => {
                    rec.group_name.to_lowercase().contains(q)
                        || body_of(rec).is_some_and(|b| b.title.to_lowercase().contains(q) || b.text.to_lowercase().contains(q))
                }
            })
            .map_err(storage)?;
        Ok(rows.iter().filter_map(to_item).collect())
    }

    pub async fn notification_action(&self, source: &str, key: &str, action_id: &str, text: Option<String>) -> Result<()> {
        let id = parse_id(source)?;
        if id == self.id {
            return Err(CoreError::invalid("that notification belongs to this device"));
        }
        if action_id.is_empty() || key.is_empty() {
            return Err(CoreError::invalid("key and action_id must not be empty"));
        }
        let s = self.session_for(source, NOTIFICATIONS, CapabilityRole::Sink)?;
        let text = text.map(|t| cut(&t, MAX_TEXT));
        s.send(msg::NOTIF_ACTION, json!({ "key": key, "action_id": action_id, "text": text }))
            .await
            .map_err(|e| CoreError::Unreachable(format!("{e:#}")))?;
        self.ev.info(format!("[notifications] action '{action_id}' sent to {}", short(&id)));
        Ok(())
    }

    pub async fn notification_dismiss(&self, source: &str, key: &str) -> Result<()> {
        let id = parse_id(source)?;
        if key.is_empty() || key.len() > MAX_KEY {
            return Err(CoreError::invalid("bad key"));
        }
        if id == self.id {
            self.source_dismiss(key).map_err(storage)?;
            return Ok(());
        }
        let src = id.to_string();
        let store = &self.notif.store;
        let now = now_ms();
        if let Some(mut rec) = store.get(COLLECTION, &src, key).map_err(storage)?
            && rec.active
        {
            let item = to_item(&rec).map(|mut i| {
                i.state = NotificationState::Dismissed;
                i.dismissed_at = Some(now);
                i
            });
            if rec.keep {
                rec.active = false;
                rec.dismissed_at = Some(now);
                store.put(COLLECTION, &rec).map_err(storage)?;
            } else {
                store.delete(COLLECTION, &src, key).map_err(storage)?;
            }
            if let Some(item) = item {
                self.emit_changed(item, false, false, rec.keep);
            }
        }
        store.add_pending(COLLECTION, &src, key, now).map_err(storage)?;
        match self.session_for(source, NOTIFICATIONS, CapabilityRole::Sink) {
            Ok(s) => self.queue_send(vec![s], msg::NOTIF_DISMISS, json!({ "key": key })),
            Err(_) => self.ev.info(format!("[notifications] {} is away; the dismissal is delivered when it is back", short(&id))),
        }
        Ok(())
    }

    pub fn get_notification_icon(self: &Arc<Self>, hash: &str) -> Result<Option<String>> {
        if !is_hash(hash) {
            return Err(CoreError::invalid("not an icon hash"));
        }
        let path = self.notif.icon_path(hash);
        if path.exists() {
            return Ok(Some(path.display().to_string()));
        }
        // Fetch it from a connected source that uses it.
        let sources = self.notif.store.source_with_icon(COLLECTION, hash).map_err(storage)?;
        for src in sources {
            if let Ok(id) = src.parse::<EndpointId>()
                && let Some(s) = self.live_session(&id)
                && self.cap_allowed(&id, NOTIFICATIONS, CapabilityRole::Sink)
            {
                let (inner, hash) = (self.clone(), hash.to_string());
                self.rt.spawn(async move { inner.fetch_icon(&s, &hash).await });
                break;
            }
        }
        Ok(None)
    }

    /// The apps present in this device's stored history of `source`, for a history view's filter.
    pub fn list_notification_history_apps(&self, source: &str) -> Result<Vec<HistoryApp>> {
        let source = parse_id(source)?.to_string();
        Ok(self
            .notif
            .store
            .stored_groups(COLLECTION, &source)
            .map_err(storage)?
            .into_iter()
            .map(|(app_id, app_name, count)| HistoryApp { app_id, app_name, count })
            .collect())
    }

    /// The icon's PNG bytes, or `None` until it has been fetched (as `get_notification_icon`).
    pub fn get_notification_icon_png(self: &Arc<Self>, hash: &str) -> Result<Option<Vec<u8>>> {
        match self.get_notification_icon(hash)? {
            Some(path) => Ok(std::fs::read(path).ok()),
            None => Ok(None),
        }
    }

    pub fn clear_notification_history(&self, source: Option<&str>) -> Result<()> {
        let store = &self.notif.store;
        let me = self.id_hex();
        let sources = match source {
            Some(s) => vec![parse_id(s)?.to_string()],
            None => store.sources(COLLECTION).map_err(storage)?,
        };
        for src in sources {
            // The source keeps tombstones of its own items so devices that were away still learn
            // of the dismissals; other devices delete.
            let n = store.clear_dismissed(COLLECTION, &src, None, src == me).map_err(storage)?;
            self.ev.info(format!("[notifications] cleared {n} stored notification(s) of {}", &src[..10]));
            self.ev.emit(HubEvent::NotificationHistoryChanged(SourceRef { source: src }));
        }
        Ok(())
    }

    pub fn get_notification_settings(&self) -> NotificationSettings {
        self.features.lock().unwrap().notifications()
    }

    pub fn update_notification_settings(&self, patch: &NotificationSettingsPatch) -> Result<NotificationSettings> {
        let s = self.features.lock().unwrap().update_notifications(patch).map_err(CoreError::InvalidArgument)?;
        if patch.history_days.is_some() {
            self.prune_history();
        }
        Ok(s)
    }

    /// Deletes what is older than the retention period.
    pub fn prune_history(&self) {
        let days = self.features.lock().unwrap().notifications().history_days as u64;
        let active_cutoff = now_ms().saturating_sub(3 * days * DAY_MS);
        match self.notif.store.prune(COLLECTION, self.history_cutoff(), active_cutoff) {
            Ok(sources) => {
                for source in sources {
                    self.ev.emit(HubEvent::NotificationHistoryChanged(SourceRef { source }));
                }
            }
            Err(e) => self.ev.warn(format!("[notifications] pruning the history failed: {e:#}")),
        }
        // The other collections of the same store, and the activity record.
        self.prune_activity();
        self.prune_sms();
        self.prune_own_tombstones(&crate::calls::SPEC);
    }

    pub async fn run_history_pruner(self: Arc<Self>) {
        loop {
            self.prune_history();
            tokio::time::sleep(PRUNE_INTERVAL).await;
        }
    }

    // ---------- receiving ----------

    pub async fn notification_message(self: &Arc<Self>, s: &Arc<Session>, m: Envelope) {
        let tag = short(&s.peer);
        let from_source = matches!(m.ty.as_str(), msg::NOTIF_POSTED | msg::NOTIF_REMOVED | msg::NOTIF_POLICY | msg::NOTIF_APPS_CHANGED);
        let my_role = if from_source { CapabilityRole::Sink } else { CapabilityRole::Source };
        if !self.cap_allowed(&s.peer, NOTIFICATIONS, my_role) {
            self.ev.debug(format!("[notifications] ignored {} from {tag} (not allowed)", m.ty));
            return;
        }
        let r = match m.ty.as_str() {
            msg::NOTIF_POSTED => self.on_posted(s, m.body).await,
            msg::NOTIF_REMOVED => self.on_removed(s, &m),
            msg::NOTIF_POLICY => self.on_policy(s, &m),
            msg::NOTIF_APPS_CHANGED => {
                self.ev.emit(HubEvent::RemoteNotificationAppsChanged(SourceRef { source: s.peer.to_string() }));
                Ok(())
            }
            msg::NOTIF_DISMISS => self.on_dismiss_request(s, &m),
            msg::NOTIF_ACTION => {
                let key = m.str("key").to_string();
                let action_id = m.str("action_id").to_string();
                if !key.is_empty() && !action_id.is_empty() {
                    self.ev.info(format!("[notifications] {tag} asks for action '{action_id}'"));
                    let text = m.body.get("text").and_then(Value::as_str).map(|t| cut(t, MAX_TEXT));
                    self.ev.emit(HubEvent::NotificationActionRequested(NotificationActionRequest {
                        key,
                        action_id,
                        text,
                        from: s.peer.to_string(),
                    }));
                }
                Ok(())
            }
            other => {
                self.ev.debug(format!("[{tag}] ignoring {other}"));
                Ok(())
            }
        };
        if let Err(e) = r {
            self.ev.warn(format!("[notifications] handling {} from {tag} failed: {e:#}", m.ty));
        }
    }

    async fn on_posted(self: &Arc<Self>, s: &Arc<Session>, body: Value) -> anyhow::Result<()> {
        let w: WireItem = serde_json::from_value(body).context("bad notifications.posted")?;
        let src = s.peer.to_string();
        let applied = apply_received(&self.notif.store, &src, &w, self.history_cutoff())?;
        self.note_live_seq(&src, w.seq)?;
        match applied {
            Applied::Unchanged => {}
            Applied::Removed { item } => self.emit_removed(item),
            Applied::Stored { item, is_new, .. } => {
                let need_icon = item.icon.as_ref().filter(|h| !self.notif.icon_path(h).exists()).cloned();
                match need_icon {
                    None => self.emit_changed(item, is_new, false, true),
                    Some(hash) => {
                        // Fetch the icon first (briefly), so the shell can show it at once.
                        let (inner, s) = (self.clone(), s.clone());
                        self.rt.spawn(async move {
                            let _ = tokio::time::timeout(ICON_WAIT, inner.fetch_icon(&s, &hash)).await;
                            // Emit the current state: a later message may have changed it.
                            let current = inner.notif.store.get(COLLECTION, &item.source, &item.key).ok().flatten();
                            if let Some(rec) = current
                                && rec.seq == item.seq
                            {
                                inner.emit_changed(item, is_new, false, true);
                            }
                        });
                    }
                }
            }
        }
        Ok(())
    }

    /// Emits `notification_changed`, deciding `present` for the shell. A notification of the
    /// phone's messaging or dialler app is not presented by a device that shows that phone's
    /// messages or calls itself.
    fn emit_changed(&self, item: NotificationItem, is_new: bool, backfill: bool, stored: bool) {
        let s = self.features.lock().unwrap().notifications();
        let mut present = is_new && !backfill && s.show_from_others && !s.silent_devices.contains(&item.source);
        if present && let Ok(src) = item.source.parse::<EndpointId>() {
            present = !is_phone_duplicate(&item.app_id, self.sms_app_of(&src).as_deref(), self.calls_dialer_of(&src).as_deref());
        }
        self.ev.emit(HubEvent::NotificationChanged(NotificationChanged { item, is_new, backfill, stored, present }));
    }

    /// An item was deleted from this device's storage (its state is `dismissed`).
    fn emit_removed(&self, item: Option<NotificationItem>) {
        if let Some(item) = item {
            self.emit_changed(item, false, false, false);
        }
    }

    /// Advances the sync position for a live message that directly follows it.
    fn note_live_seq(&self, src: &str, seq: u64) -> anyhow::Result<()> {
        let store = &self.notif.store;
        if let Some((epoch, synced)) = store.sync_state(COLLECTION, src)?
            && seq == synced + 1
        {
            store.set_sync_state(COLLECTION, src, &epoch, seq)?;
        }
        Ok(())
    }

    fn on_removed(&self, s: &Arc<Session>, m: &Envelope) -> anyhow::Result<()> {
        let src = s.peer.to_string();
        let key = m.str("key");
        let seq = m.body.get("seq").and_then(Value::as_u64).unwrap_or(0);
        let keep = m.body.get("keep").and_then(Value::as_bool).unwrap_or(true);
        let at = m.body.get("dismissed_at").and_then(Value::as_u64).unwrap_or_else(now_ms);
        let store = &self.notif.store;
        store.remove_pending(COLLECTION, &src, key)?;
        if seq > 0 {
            self.note_live_seq(&src, seq)?;
        }
        let Some(mut rec) = store.get(COLLECTION, &src, key)? else { return Ok(()) };
        // seq 0: the source has no such notification showing (an answer to a dismissal).
        if seq > 0 && rec.seq >= seq {
            return Ok(());
        }
        if seq == 0 && !rec.active {
            return Ok(());
        }
        let was_active = rec.active;
        let mut item = to_item(&rec);
        if keep {
            rec.active = false;
            rec.dismissed_at = Some(rec.dismissed_at.unwrap_or(at));
            rec.seq = rec.seq.max(seq);
            store.put(COLLECTION, &rec)?;
        } else {
            store.delete(COLLECTION, &src, key)?;
        }
        if let Some(i) = item.as_mut() {
            i.state = NotificationState::Dismissed;
            i.dismissed_at = rec.dismissed_at.or(Some(at));
            i.seq = rec.seq;
        }
        if (was_active || !keep)
            && let Some(item) = item
        {
            self.emit_changed(item, false, false, keep);
        }
        Ok(())
    }

    fn on_policy(&self, s: &Arc<Session>, m: &Envelope) -> anyhow::Result<()> {
        let src = s.peer.to_string();
        let modes: BTreeMap<String, String> = serde_json::from_value(m.body.get("apps").cloned().unwrap_or_default()).unwrap_or_default();
        let (withdrawn, changed) = apply_policy(&self.notif.store, &src, &modes)?;
        for item in withdrawn {
            self.emit_removed(Some(item));
        }
        if changed {
            self.ev.emit(HubEvent::NotificationHistoryChanged(SourceRef { source: src }));
        }
        Ok(())
    }

    /// A sink dismissed one of this device's notifications.
    fn on_dismiss_request(&self, s: &Arc<Session>, m: &Envelope) -> anyhow::Result<()> {
        let key = m.str("key");
        if key.is_empty() {
            return Ok(());
        }
        if self.source_dismiss(key)? {
            self.ev.info(format!("[notifications] {} dismissed '{key}'", short(&s.peer)));
            self.ev.emit(HubEvent::NotificationDismissRequested(NotificationDismissRequest {
                key: key.to_string(),
                from: s.peer.to_string(),
            }));
            return Ok(());
        }
        // Already dismissed or unknown: answer that sink alone, so it forgets its pending dismissal.
        let body = match self.notif.store.get(COLLECTION, &self.id_hex(), key)? {
            Some(rec) if !rec.active => removed_body(&rec),
            _ => json!({ "key": key, "seq": 0 }),
        };
        self.queue_send(vec![s.clone()], msg::NOTIF_REMOVED, body);
        Ok(())
    }

    // ---------- icons ----------

    async fn fetch_icon(&self, s: &Session, hash: &str) {
        if self.notif.icon_path(hash).exists() || !self.notif.fetching.lock().unwrap().insert(hash.to_string()) {
            return;
        }
        let r: anyhow::Result<()> = async {
            let mut f = streams::fetch(s, msg::NOTIF_ICON, json!({ "hash": hash })).await?;
            let bytes = f.read_all(MAX_ICON).await?;
            if data_encoding::HEXLOWER.encode(&Sha256::digest(&bytes)) != hash {
                bail!("the icon does not match its hash");
            }
            self.notif.save_icon(hash, &bytes)?;
            Ok(())
        }
        .await;
        self.notif.fetching.lock().unwrap().remove(hash);
        if let Err(e) = r {
            self.ev.debug(format!("[notifications] fetching icon {} failed: {e:#}", &hash[..12]));
        }
    }

    pub async fn serve_icon(&self, s: &Session, req: &Envelope, a: &mut Answer) -> anyhow::Result<()> {
        if !self.cap_allowed(&s.peer, NOTIFICATIONS, CapabilityRole::Source) {
            bail!("notifications are not shared with this device");
        }
        let hash = req.str("hash");
        if !is_hash(hash) {
            bail!("bad hash");
        }
        let bytes = tokio::fs::read(self.notif.icon_path(hash)).await.context("unknown icon")?;
        a.ok(json!({ "size": bytes.len() })).await?;
        a.write(&bytes).await
    }

    // ---------- backfill ----------

    /// A session to a device is ready: deliver pending dismissals and catch up with its history.
    pub async fn notifications_on_ready(self: &Arc<Self>, s: &Arc<Session>) {
        if !self.cap_allowed(&s.peer, NOTIFICATIONS, CapabilityRole::Sink) {
            return;
        }
        let src = s.peer.to_string();
        match self.notif.store.pending(COLLECTION, &src) {
            Ok(list) => {
                for (key, _) in list {
                    self.queue_send(vec![s.clone()], msg::NOTIF_DISMISS, json!({ "key": key }));
                }
            }
            Err(e) => self.ev.warn(format!("[notifications] reading pending dismissals failed: {e:#}")),
        }
        if !self.notif.backfilling.lock().unwrap().insert(s.peer) {
            return;
        }
        let r = self.backfill(s).await;
        self.notif.backfilling.lock().unwrap().remove(&s.peer);
        if let Err(e) = r {
            self.ev.info(format!("[notifications] backfill from {} failed: {e:#}", short(&s.peer)));
        }
    }

    async fn backfill(&self, s: &Arc<Session>) -> anyhow::Result<()> {
        let src = s.peer.to_string();
        let store = &self.notif.store;
        let (epoch, since) = store.sync_state(COLLECTION, &src)?.unwrap_or_default();
        let mut f = streams::fetch(s, msg::HISTORY_FETCH, json!({ "collection": COLLECTION, "epoch": epoch, "since": since })).await?;
        let new_epoch = f.head.get("epoch").and_then(Value::as_str).unwrap_or_default().to_string();
        let head = f.head.get("head").and_then(Value::as_u64).unwrap_or(0);
        let reset = f.head.get("reset").and_then(Value::as_bool).unwrap_or(false);
        let modes: BTreeMap<String, String> =
            serde_json::from_value(f.head.get("policy").cloned().unwrap_or_default()).unwrap_or_default();
        let mut changed = false;
        if reset {
            self.ev.info(format!("[notifications] {} started its history over; dropping the old copy", short(&s.peer)));
            store.delete_source(COLLECTION, &src)?;
            changed = true;
        }
        let (withdrawn, policy_changed) = apply_policy(store, &src, &modes)?;
        changed |= policy_changed;
        for item in withdrawn {
            self.emit_removed(Some(item));
        }
        let cutoff = self.history_cutoff();
        let (mut count, mut stored) = (0usize, 0usize);
        loop {
            let Some(frame) = f.reader.recv().await? else { bail!("the stream ended before history.end") };
            match frame.ty.as_str() {
                msg::HISTORY_ITEMS => {
                    let items: Vec<WireItem> = serde_json::from_value(frame.body.get("items").cloned().unwrap_or_default())?;
                    for w in items {
                        count += 1;
                        match apply_received(store, &src, &w, cutoff)? {
                            Applied::Unchanged => {}
                            Applied::Removed { item } => {
                                changed = true;
                                if let Some(item) = item {
                                    self.emit_changed(item, false, true, false);
                                }
                            }
                            Applied::Stored { item, is_new, existed } => {
                                changed = true;
                                stored += 1;
                                // Per-item events only where a view must react: a change to an item
                                // it may show, or an item that is still active. Pure history is
                                // covered by notification_history_changed.
                                if existed || item.state == NotificationState::Active {
                                    self.emit_changed(item, is_new && !existed, true, true);
                                }
                            }
                        }
                    }
                }
                msg::HISTORY_END => break,
                other => bail!("unexpected frame {other}"),
            }
        }
        let synced = if reset || epoch != new_epoch { head } else { since.max(head) };
        store.set_sync_state(COLLECTION, &src, &new_epoch, synced)?;
        self.ev.info(format!(
            "[notifications] backfill from {}: {count} item(s) received, {stored} stored, now at {synced}",
            short(&s.peer)
        ));
        if changed {
            self.ev.emit(HubEvent::NotificationHistoryChanged(SourceRef { source: src }));
        }
        Ok(())
    }

    pub async fn serve_history(&self, s: &Session, req: &Envelope, a: &mut Answer) -> anyhow::Result<()> {
        let collection = req.str("collection");
        match collection {
            COLLECTION => {}
            crate::sms::COLLECTION => return self.serve_synced(s, &crate::sms::SPEC, req, a).await,
            crate::calls::COLLECTION => return self.serve_synced(s, &crate::calls::SPEC, req, a).await,
            _ => bail!("unknown collection '{collection}'"),
        }
        if !self.cap_allowed(&s.peer, NOTIFICATIONS, CapabilityRole::Source) {
            bail!("notifications are not shared with this device");
        }
        let store = &self.notif.store;
        let mine = store.own_epoch(COLLECTION)?;
        let theirs = req.str("epoch");
        let since = if theirs == mine { req.body.get("since").and_then(Value::as_u64).unwrap_or(0) } else { 0 };
        let reset = !theirs.is_empty() && theirs != mine;
        let head = store.own_head(COLLECTION)?;
        let items = store.since(COLLECTION, &self.id_hex(), since, self.history_cutoff())?;
        a.ok(json!({ "epoch": mine, "head": head, "reset": reset, "policy": self.policy_map()? })).await?;
        let mut batch: Vec<Value> = vec![];
        let mut bytes = 0usize;
        for rec in &items {
            let v = serde_json::to_value(to_wire(rec))?;
            bytes += v.to_string().len();
            batch.push(v);
            if bytes >= FRAME_BYTES || batch.len() >= 200 {
                a.frame(msg::HISTORY_ITEMS, json!({ "items": std::mem::take(&mut batch) })).await?;
                bytes = 0;
            }
        }
        if !batch.is_empty() {
            a.frame(msg::HISTORY_ITEMS, json!({ "items": batch })).await?;
        }
        a.frame(msg::HISTORY_END, json!({ "count": items.len() })).await?;
        self.ev.debug(format!("[notifications] served {} item(s) since {since} to {}", items.len(), short(&s.peer)));
        Ok(())
    }
}

fn removed_body(rec: &Record) -> Value {
    json!({ "key": rec.key, "seq": rec.seq, "dismissed_at": rec.dismissed_at, "keep": rec.keep })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "aa00000000000000000000000000000000000000000000000000000000000000";

    fn wire(key: &str, seq: u64, title: &str) -> WireItem {
        WireItem {
            key: key.into(),
            seq,
            app_id: "com.chat".into(),
            app_name: "Chat".into(),
            title: title.into(),
            text: "text".into(),
            time: now_ms(),
            icon: None,
            actions: vec![NotificationAction { id: "reply".into(), label: "Reply".into(), input: true }],
            state: NotificationState::Active,
            dismissed_at: None,
            keep: true,
            tombstone: false,
        }
    }

    fn store() -> HistoryStore {
        HistoryStore::in_memory(&[1u8; 32])
    }

    #[test]
    fn updates_replace_only_with_a_higher_seq() {
        let s = store();
        let a = apply_received(&s, SRC, &wire("k", 5, "Sara"), 0).unwrap();
        assert!(matches!(a, Applied::Stored { is_new: true, existed: false, .. }));
        // The same message again (a backfill overlapping a live message) changes nothing.
        assert_eq!(apply_received(&s, SRC, &wire("k", 5, "Sara"), 0).unwrap(), Applied::Unchanged);
        assert_eq!(apply_received(&s, SRC, &wire("k", 4, "older"), 0).unwrap(), Applied::Unchanged);
        // Posted again with new text: new again.
        let a = apply_received(&s, SRC, &wire("k", 6, "Sara (2 messages)"), 0).unwrap();
        assert!(matches!(a, Applied::Stored { is_new: true, existed: true, .. }));
        // Same content, higher seq: an update, not new.
        let a = apply_received(&s, SRC, &wire("k", 7, "Sara (2 messages)"), 0).unwrap();
        assert!(matches!(a, Applied::Stored { is_new: false, existed: true, .. }));
        let mut d = wire("k", 8, "Sara (2 messages)");
        d.state = NotificationState::Dismissed;
        d.dismissed_at = Some(now_ms());
        match apply_received(&s, SRC, &d, 0).unwrap() {
            Applied::Stored { item, is_new, .. } => {
                assert!(!is_new);
                assert_eq!(item.state, NotificationState::Dismissed);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(s.get(COLLECTION, SRC, "k").unwrap().unwrap().seq, 8);
    }

    #[test]
    fn no_history_items_are_dropped_on_dismissal() {
        let s = store();
        let mut w = wire("k", 1, "OTP 1234");
        w.keep = false;
        assert!(matches!(apply_received(&s, SRC, &w, 0).unwrap(), Applied::Stored { .. }));
        assert!(s.get(COLLECTION, SRC, "k").unwrap().is_some(), "kept while it is showing");
        let mut d = w.clone();
        d.seq = 2;
        d.state = NotificationState::Dismissed;
        match apply_received(&s, SRC, &d, 0).unwrap() {
            Applied::Removed { item: Some(item) } => assert_eq!(item.state, NotificationState::Dismissed),
            other => panic!("{other:?}"),
        }
        assert!(s.get(COLLECTION, SRC, "k").unwrap().is_none(), "nothing kept after dismissal");
        // A tombstone for an item never seen changes nothing.
        let mut t = wire("other", 3, "");
        t.tombstone = true;
        t.keep = false;
        t.state = NotificationState::Dismissed;
        assert_eq!(apply_received(&s, SRC, &t, 0).unwrap(), Applied::Unchanged);
    }

    #[test]
    fn an_off_policy_drops_everything_of_that_app() {
        let s = store();
        apply_received(&s, SRC, &wire("k1", 1, "a"), 0).unwrap();
        let mut bank = wire("b1", 2, "Your code is 9999");
        bank.app_id = "com.bank".into();
        apply_received(&s, SRC, &bank, 0).unwrap();
        let mut old = wire("b0", 3, "old bank message");
        old.app_id = "com.bank".into();
        old.state = NotificationState::Dismissed;
        apply_received(&s, SRC, &old, 0).unwrap();
        let mut modes = BTreeMap::new();
        modes.insert("com.bank".to_string(), "off".to_string());
        let (withdrawn, changed) = apply_policy(&s, SRC, &modes).unwrap();
        assert!(changed);
        assert_eq!(withdrawn.len(), 1, "the active one is withdrawn");
        assert!(s.get(COLLECTION, SRC, "b1").unwrap().is_none() && s.get(COLLECTION, SRC, "b0").unwrap().is_none());
        assert!(s.get(COLLECTION, SRC, "k1").unwrap().is_some());
        // A late message of that app is not stored.
        let mut late = wire("b2", 4, "late");
        late.app_id = "com.bank".into();
        assert_eq!(apply_received(&s, SRC, &late, 0).unwrap(), Applied::Unchanged);
        assert!(s.get(COLLECTION, SRC, "b2").unwrap().is_none());
    }

    #[test]
    fn a_no_history_policy_drops_kept_history_of_that_app() {
        let s = store();
        let mut d = wire("k", 1, "dismissed");
        d.state = NotificationState::Dismissed;
        apply_received(&s, SRC, &d, 0).unwrap();
        apply_received(&s, SRC, &wire("a", 2, "active"), 0).unwrap();
        let mut modes = BTreeMap::new();
        modes.insert("com.chat".to_string(), "no_history".to_string());
        let (withdrawn, changed) = apply_policy(&s, SRC, &modes).unwrap();
        assert!(changed && withdrawn.is_empty());
        assert!(s.get(COLLECTION, SRC, "k").unwrap().is_none());
        assert!(s.get(COLLECTION, SRC, "a").unwrap().is_some(), "still showing: kept until dismissed");
    }

    #[test]
    fn a_pending_dismissal_wins_over_an_older_active_copy() {
        let s = store();
        apply_received(&s, SRC, &wire("k", 1, "hi"), 0).unwrap();
        s.add_pending(COLLECTION, SRC, "k", 1234).unwrap();
        // The source reposts it (it has not seen the dismissal yet).
        match apply_received(&s, SRC, &wire("k", 2, "hi"), 0).unwrap() {
            Applied::Stored { item, is_new, .. } => {
                assert_eq!(item.state, NotificationState::Dismissed);
                assert_eq!(item.dismissed_at, Some(1234));
                assert!(!is_new);
            }
            other => panic!("{other:?}"),
        }
        // The source confirms the dismissal: the pending entry goes.
        let mut d = wire("k", 3, "hi");
        d.state = NotificationState::Dismissed;
        apply_received(&s, SRC, &d, 0).unwrap();
        assert_eq!(s.pending_time(COLLECTION, SRC, "k").unwrap(), None);
    }

    #[test]
    fn backfilled_history_outside_retention_is_not_stored() {
        let s = store();
        let mut old = wire("k", 1, "old");
        old.time = 1000;
        old.state = NotificationState::Dismissed;
        old.dismissed_at = Some(2000);
        assert_eq!(apply_received(&s, SRC, &old, 5000).unwrap(), Applied::Unchanged);
        assert!(s.get(COLLECTION, SRC, "k").unwrap().is_none());
        // Active items are kept regardless: they are still showing on the source.
        let mut active = wire("a", 2, "still showing");
        active.time = 1000;
        assert!(matches!(apply_received(&s, SRC, &active, 5000).unwrap(), Applied::Stored { .. }));
    }

    #[test]
    fn the_phones_messaging_and_dialler_notifications_are_duplicates() {
        // Only when this device exchanges sms/calls with that phone does it know the apps
        // (`sms_app_of` / `calls_dialer_of` return None otherwise), so nothing is hidden then.
        assert!(is_phone_duplicate("com.messages", Some("com.messages"), None));
        assert!(is_phone_duplicate("com.dialer", Some("com.messages"), Some("com.dialer")));
        assert!(!is_phone_duplicate("com.chat", Some("com.messages"), Some("com.dialer")));
        assert!(!is_phone_duplicate("com.messages", None, None), "sms not exchanged: presented as before");
    }

    #[test]
    fn wire_round_trip_and_limits() {
        let mut w = wire("k", 1, &"t".repeat(MAX_TITLE + 10));
        w.text = "é".repeat(MAX_TEXT);
        w.icon = Some("../../etc".into());
        let rec = from_wire(SRC, &w);
        let item = to_item(&rec).unwrap();
        assert_eq!(item.title.len(), MAX_TITLE);
        assert!(item.text.len() <= MAX_TEXT);
        assert_eq!(item.icon, None, "an icon that is not a hash is dropped");
        assert_eq!(item.source, SRC);
        let back = to_wire(&rec);
        assert_eq!(back.title, item.title);
        assert!(!back.tombstone);
        let mut t = rec.clone();
        t.body = None;
        assert!(to_wire(&t).tombstone);
        assert!(to_item(&t).is_none());
        // A minimal or future message parses.
        let v = json!({"key": "k", "seq": 3, "state": "active", "extra": 1});
        let w: WireItem = serde_json::from_value(v).unwrap();
        assert!(w.keep);
    }
}
