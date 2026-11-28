//! The `media` capability: what plays on a device, shown and controlled from the others.
//!
//! - **Source** (`HubConfig.media_source`). The shell reports the full state with `media_set`
//!   on every real change (not on every tick of the position): the sessions, the one the device
//!   treats as current first, and the media volume. The core sends it to every sink as
//!   `media.state {sessions, volume, updated_at}`, at most four times a second (`MIN_INTERVAL`;
//!   changes in between are merged and the newest goes out), and to a sink that connects.
//! - **Pictures.** The shell names a session's picture with its own cheap `art_key`. The core
//!   asks for the picture once per key (`media_art_requested`); the shell answers with
//!   `media_art` (PNG or JPEG, at most 512 KiB), and from then on the session carries the
//!   picture's SHA-256 as `art`. Sinks fetch pictures they lack on a data stream (`media.art
//!   {hash}`) and send `media_changed` again once one arrives. Pictures live in `<data_dir>/art/`
//!   by hash; the newest `KEEP_ART` are kept.
//! - **Commands.** `media_command` and `set_media_volume` send `media.command {session_id,
//!   action, position_ms}` / `media.volume {level}`; the source's shell gets
//!   `media_command_requested` / `media_volume_requested`. No answer: the next state shows the
//!   effect.
//! - Nothing is stored: when a source disconnects its sessions end here (`media_changed` with
//!   none).

use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    time::Duration,
};

use anyhow::{Context, bail};
use iroh::EndpointId;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::watch;

use crate::{
    caps::MEDIA,
    conn::{parse_id, session::Session},
    error::{CoreError, Result},
    hub::Inner,
    net::short,
    notifications::{cut, is_hash},
    protocol::{Envelope, msg},
    streams::{self, Answer},
    time::now_ms,
    types::*,
};

/// At most four updates a second go to sinks.
pub const MIN_INTERVAL: Duration = Duration::from_millis(250);
pub const MAX_ART: usize = 512 * 1024;
/// Pictures kept in `<data_dir>/art/`.
pub const KEEP_ART: usize = 64;
const MAX_SESSIONS: usize = 16;
const MAX_TEXT: usize = 1024;
const MAX_KEY: usize = 512;

/// The picture's file extension from its first bytes: PNG or JPEG only.
pub(crate) fn image_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        Some("png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("jpg")
    } else {
        None
    }
}

/// Where a picture is, if this device has it.
fn art_path(dir: &Path, hash: &str) -> Option<PathBuf> {
    ["png", "jpg"].iter().map(|e| dir.join(format!("{hash}.{e}"))).find(|p| p.exists())
}

/// Stores a picture under its hash (atomically) and keeps the newest `KEEP_ART`. Returns the hash.
pub(crate) fn save_art(dir: &Path, bytes: &[u8]) -> anyhow::Result<String> {
    if bytes.is_empty() || bytes.len() > MAX_ART {
        bail!("a picture must be 1 byte to {MAX_ART} bytes");
    }
    let ext = image_ext(bytes).context("the picture is neither PNG nor JPEG")?;
    let hash = data_encoding::HEXLOWER.encode(&Sha256::digest(bytes));
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{hash}.{ext}"));
    if path.exists() {
        // Seen again: it counts as new for the trimming.
        let _ = std::fs::File::options().append(true).open(&path).and_then(|f| f.set_modified(std::time::SystemTime::now()));
    } else {
        let tmp = dir.join(format!("{hash}.{}.tmp", rand::random::<u32>()));
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, &path)?;
    }
    trim_art(dir, KEEP_ART);
    Ok(hash)
}

/// Deletes all but the `keep` most recently written pictures.
pub(crate) fn trim_art(dir: &Path, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "png" || x == "jpg"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if files.len() <= keep {
        return;
    }
    files.sort();
    for (_, p) in files.iter().take(files.len() - keep) {
        let _ = std::fs::remove_file(p);
    }
}

/// Calls `send` when `rx` changes, at most once per `interval`; changes in between are merged
/// (the newest state is read when it is sent). Ends when the sender is dropped.
pub(crate) async fn paced<F, Fut>(mut rx: watch::Receiver<u64>, interval: Duration, mut send: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    loop {
        if rx.changed().await.is_err() {
            return;
        }
        rx.borrow_and_update();
        if !send().await {
            return;
        }
        tokio::time::sleep(interval).await;
    }
}

/// This device's own media, as its shell reported it.
#[derive(Default)]
struct Own {
    posted: Vec<PostedMediaSession>,
    volume: Option<MediaVolume>,
    /// The shell's art keys and the picture hash each stands for, newest last.
    art: VecDeque<(String, String)>,
    /// Keys asked for (`media_art_requested`) and not yet answered.
    requested: HashSet<String>,
    state: Option<MediaState>,
}

pub(crate) struct MediaHub {
    pub art_dir: PathBuf,
    own: Mutex<Own>,
    /// Bumped on every change of the own state; `run_media_sender` sends it, paced.
    changed: watch::Sender<u64>,
    remote: Mutex<HashMap<EndpointId, MediaState>>,
    fetching: Mutex<HashSet<String>>,
}

impl MediaHub {
    pub fn new(art_dir: PathBuf) -> (Self, watch::Receiver<u64>) {
        let (changed, rx) = watch::channel(0);
        (
            MediaHub { art_dir, own: Mutex::new(Own::default()), changed, remote: Mutex::new(HashMap::new()), fetching: Mutex::new(HashSet::new()) },
            rx,
        )
    }
}

/// Sends this device's media state to its sinks whenever it changes, paced (see `paced`).
pub(crate) async fn run_media_sender(hub: Weak<Inner>, rx: watch::Receiver<u64>) {
    paced(rx, MIN_INTERVAL, || {
        let hub = hub.clone();
        async move {
            let Some(inner) = hub.upgrade() else { return false };
            inner.media_publish().await;
            true
        }
    })
    .await
}

fn clean_session(s: MediaSession) -> MediaSession {
    let mut actions = vec![];
    for a in s.actions {
        if !actions.contains(&a) {
            actions.push(a);
        }
    }
    MediaSession {
        id: cut(&s.id, MAX_KEY),
        app_id: cut(&s.app_id, MAX_KEY),
        app_name: cut(&s.app_name, MAX_TEXT),
        title: cut(&s.title, MAX_TEXT),
        artist: cut(&s.artist, MAX_TEXT),
        album: cut(&s.album, MAX_TEXT),
        rate: if s.rate.is_finite() { s.rate.clamp(-16.0, 16.0) } else { 1.0 },
        art: s.art.filter(|h| is_hash(h)),
        actions,
        ..s
    }
}

impl Inner {
    fn ensure_media_source(&self) -> Result<()> {
        if self.offers(MEDIA, CapabilityRole::Source) {
            Ok(())
        } else {
            Err(CoreError::invalid("this device is not a media source (start the hub with HubConfig.media_source = true)"))
        }
    }

    // ---------- source commands ----------

    /// The full current state of what plays here.
    pub fn media_set(&self, sessions: Vec<PostedMediaSession>, volume: Option<MediaVolume>) -> Result<()> {
        self.ensure_running()?;
        self.ensure_media_source()?;
        if sessions.len() > MAX_SESSIONS {
            return Err(CoreError::invalid(format!("at most {MAX_SESSIONS} sessions")));
        }
        if sessions.iter().any(|s| s.id.is_empty() || s.id.len() > MAX_KEY) {
            return Err(CoreError::invalid(format!("a session id must be 1 to {MAX_KEY} bytes")));
        }
        let ask = {
            let mut own = self.media.own.lock().unwrap();
            own.posted = sessions;
            own.volume = volume;
            self.media_rebuild(&mut own)
        };
        for art_key in ask {
            self.ev.emit(HubEvent::MediaArtRequested(MediaArtRequest { art_key }));
        }
        Ok(())
    }

    /// The picture for an `art_key` the core asked for.
    pub fn media_art(&self, art_key: &str, image: Vec<u8>) -> Result<()> {
        self.ensure_running()?;
        self.ensure_media_source()?;
        if art_key.is_empty() || art_key.len() > MAX_KEY {
            return Err(CoreError::invalid(format!("art_key must be 1 to {MAX_KEY} bytes")));
        }
        let hash = save_art(&self.media.art_dir, &image).map_err(|e| CoreError::invalid(format!("{e:#}")))?;
        let ask = {
            let mut own = self.media.own.lock().unwrap();
            own.requested.remove(art_key);
            own.art.retain(|(k, _)| k != art_key);
            own.art.push_back((art_key.to_string(), hash));
            while own.art.len() > KEEP_ART {
                own.art.pop_front();
            }
            self.media_rebuild(&mut own)
        };
        for art_key in ask {
            self.ev.emit(HubEvent::MediaArtRequested(MediaArtRequest { art_key }));
        }
        Ok(())
    }

    /// Turns what the shell posted into the state sinks see; marks it for sending when it
    /// changed. Returns the art keys to ask the shell for.
    fn media_rebuild(&self, own: &mut Own) -> Vec<String> {
        let mut ask = vec![];
        let sessions: Vec<MediaSession> = own
            .posted
            .iter()
            .map(|p| {
                let art = p.art_key.as_ref().and_then(|k| {
                    let hash = own.art.iter().rev().find(|(key, _)| key == k).map(|(_, h)| h.clone());
                    let hash = hash.filter(|h| art_path(&self.media.art_dir, h).is_some());
                    if hash.is_none() && !k.is_empty() && k.len() <= MAX_KEY && own.requested.insert(k.clone()) {
                        ask.push(k.clone());
                    }
                    hash
                });
                clean_session(MediaSession {
                    id: p.id.clone(),
                    app_id: p.app_id.clone(),
                    app_name: p.app_name.clone(),
                    title: p.title.clone(),
                    artist: p.artist.clone(),
                    album: p.album.clone(),
                    duration_ms: p.duration_ms,
                    position_ms: p.position_ms,
                    position_at: if p.position_at == 0 { now_ms() } else { p.position_at },
                    rate: p.rate,
                    state: p.state,
                    art,
                    actions: p.actions.clone(),
                })
            })
            .collect();
        let same = own.state.as_ref().is_some_and(|s| s.sessions == sessions && s.volume == own.volume);
        if !same {
            own.state = Some(MediaState { source: self.id_hex(), sessions, volume: own.volume.clone(), updated_at: now_ms() });
            self.media.changed.send_modify(|v| *v += 1);
        }
        ask
    }

    /// Sends the current own state to every sink (the paced sender).
    async fn media_publish(&self) {
        let Some(state) = self.media.own.lock().unwrap().state.clone() else { return };
        let body = state_body(&state);
        for s in self.sessions_for(MEDIA, CapabilityRole::Source) {
            if let Err(e) = s.send(msg::MEDIA_STATE, body.clone()).await {
                self.ev.debug(format!("[media] sending to {} failed: {e:#}", short(&s.peer)));
            }
        }
    }

    // ---------- sink commands ----------

    /// What plays on every connected source that reported.
    pub fn list_media(&self) -> Vec<MediaState> {
        let mut all: Vec<MediaState> = self.media.remote.lock().unwrap().values().cloned().collect();
        all.sort_by(|a, b| a.source.cmp(&b.source));
        all
    }

    /// What plays on one source (this device's own included); `None` until it reported.
    pub fn get_media(&self, source: &str) -> Result<Option<MediaState>> {
        let id = parse_id(source)?;
        if id == self.id {
            return Ok(self.media.own.lock().unwrap().state.clone());
        }
        Ok(self.media.remote.lock().unwrap().get(&id).cloned())
    }

    pub async fn media_command(&self, source: &str, session_id: &str, action: MediaAction, position_ms: Option<u64>) -> Result<()> {
        if session_id.is_empty() || session_id.len() > MAX_KEY {
            return Err(CoreError::invalid("bad session id"));
        }
        if action == MediaAction::Seek && position_ms.is_none() {
            return Err(CoreError::invalid("seek needs position_ms"));
        }
        let s = self.session_for(source, MEDIA, CapabilityRole::Sink)?;
        s.send(msg::MEDIA_COMMAND, json!({ "session_id": session_id, "action": action, "position_ms": position_ms }))
            .await
            .map_err(|e| CoreError::Unreachable(format!("{e:#}")))?;
        Ok(())
    }

    pub async fn set_media_volume(&self, source: &str, level: u32) -> Result<()> {
        let s = self.session_for(source, MEDIA, CapabilityRole::Sink)?;
        s.send(msg::MEDIA_VOLUME, json!({ "level": level })).await.map_err(|e| CoreError::Unreachable(format!("{e:#}")))?;
        Ok(())
    }

    /// Path of a picture, or `None` until it has been fetched (a fetch starts if a connected
    /// source shows it).
    pub fn get_media_art(self: &Arc<Self>, hash: &str) -> Result<Option<String>> {
        if !is_hash(hash) {
            return Err(CoreError::invalid("not a picture hash"));
        }
        if let Some(p) = art_path(&self.media.art_dir, hash) {
            return Ok(Some(p.display().to_string()));
        }
        let holder = self.media.remote.lock().unwrap().iter().find(|(_, st)| st.sessions.iter().any(|s| s.art.as_deref() == Some(hash))).map(|(id, _)| *id);
        if let Some(id) = holder
            && let Some(s) = self.live_session(&id)
        {
            let (inner, hash) = (self.clone(), hash.to_string());
            self.rt.spawn(async move { inner.fetch_art(&s, &hash).await });
        }
        Ok(None)
    }

    /// The picture's bytes (PNG or JPEG), or `None` until it has been fetched.
    pub fn get_media_art_bytes(self: &Arc<Self>, hash: &str) -> Result<Option<Vec<u8>>> {
        Ok(self.get_media_art(hash)?.and_then(|p| std::fs::read(p).ok()))
    }

    // ---------- sessions ----------

    /// As a source: a sink that just connected gets the current state.
    pub async fn media_on_ready(&self, s: &Arc<Session>) {
        if !self.cap_allowed(&s.peer, MEDIA, CapabilityRole::Source) {
            return;
        }
        let state = self.media.own.lock().unwrap().state.clone();
        if let Some(st) = state.filter(|st| !st.sessions.is_empty() || st.volume.is_some()) {
            let _ = s.send(msg::MEDIA_STATE, state_body(&st)).await;
        }
    }

    /// The connection to a source ended: nothing plays there as far as this device knows.
    pub fn media_peer_lost(&self, peer: &EndpointId) {
        if self.media.remote.lock().unwrap().remove(peer).is_some() {
            self.ev.emit(HubEvent::MediaChanged(MediaState { source: peer.to_string(), sessions: vec![], volume: None, updated_at: now_ms() }));
        }
    }

    // ---------- receiving ----------

    pub async fn media_message(self: &Arc<Self>, s: &Arc<Session>, m: Envelope) {
        let tag = short(&s.peer);
        let my_role = if m.ty == msg::MEDIA_STATE { CapabilityRole::Sink } else { CapabilityRole::Source };
        if !self.cap_allowed(&s.peer, MEDIA, my_role) {
            self.ev.debug(format!("[media] ignored {} from {tag} (not allowed)", m.ty));
            return;
        }
        match m.ty.as_str() {
            msg::MEDIA_STATE => self.on_media_state(s, &m),
            msg::MEDIA_COMMAND => {
                let session_id = m.str("session_id");
                let action = serde_json::from_value::<MediaAction>(m.body.get("action").cloned().unwrap_or_default());
                if let Ok(action) = action
                    && !session_id.is_empty()
                    && session_id.len() <= MAX_KEY
                {
                    let position_ms = m.body.get("position_ms").and_then(Value::as_u64);
                    self.ev.emit(HubEvent::MediaCommandRequested(MediaCommandRequest {
                        session_id: session_id.to_string(),
                        action,
                        position_ms,
                        from: s.peer.to_string(),
                    }));
                }
            }
            msg::MEDIA_VOLUME => {
                if let Some(level) = m.body.get("level").and_then(Value::as_u64) {
                    self.ev.emit(HubEvent::MediaVolumeRequested(MediaVolumeRequest { level: level.min(u32::MAX as u64) as u32, from: s.peer.to_string() }));
                }
            }
            other => self.ev.debug(format!("[{tag}] ignoring {other}")),
        }
    }

    fn on_media_state(self: &Arc<Self>, s: &Arc<Session>, m: &Envelope) {
        let sessions: Vec<MediaSession> = m
            .body
            .get("sessions")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|v| serde_json::from_value::<MediaSession>(v.clone()).ok()).take(MAX_SESSIONS).map(clean_session).collect())
            .unwrap_or_default();
        let volume: Option<MediaVolume> = m.body.get("volume").and_then(|v| serde_json::from_value(v.clone()).ok());
        let now = now_ms();
        let at = m.body.get("updated_at").and_then(Value::as_u64).filter(|t| *t > 0 && *t <= now).unwrap_or(now);
        let state = MediaState { source: s.peer.to_string(), sessions, volume, updated_at: at };
        let missing: Vec<String> = state
            .sessions
            .iter()
            .filter_map(|x| x.art.clone())
            .filter(|h| art_path(&self.media.art_dir, h).is_none())
            .collect();
        self.media.remote.lock().unwrap().insert(s.peer, state.clone());
        self.ev.emit(HubEvent::MediaChanged(state));
        for hash in missing {
            let (inner, s) = (self.clone(), s.clone());
            self.rt.spawn(async move {
                if inner.fetch_art(&s, &hash).await {
                    // Views read the picture now: send the current state again.
                    let current = inner.media.remote.lock().unwrap().get(&s.peer).cloned();
                    if let Some(st) = current.filter(|st| st.sessions.iter().any(|x| x.art.as_deref() == Some(hash.as_str()))) {
                        inner.ev.emit(HubEvent::MediaChanged(st));
                    }
                }
            });
        }
    }

    /// Fetches a picture from a source. Returns whether it was fetched now.
    async fn fetch_art(&self, s: &Session, hash: &str) -> bool {
        if art_path(&self.media.art_dir, hash).is_some() || !self.media.fetching.lock().unwrap().insert(hash.to_string()) {
            return false;
        }
        let r: anyhow::Result<()> = async {
            let mut f = streams::fetch(s, msg::MEDIA_ART, json!({ "hash": hash })).await?;
            let bytes = f.read_all(MAX_ART).await?;
            if data_encoding::HEXLOWER.encode(&Sha256::digest(&bytes)) != hash {
                bail!("the picture does not match its hash");
            }
            save_art(&self.media.art_dir, &bytes)?;
            Ok(())
        }
        .await;
        self.media.fetching.lock().unwrap().remove(hash);
        match r {
            Ok(()) => true,
            Err(e) => {
                self.ev.debug(format!("[media] fetching picture {} failed: {e:#}", &hash[..12]));
                false
            }
        }
    }

    pub async fn serve_media_art(&self, s: &Session, req: &Envelope, a: &mut Answer) -> anyhow::Result<()> {
        if !self.cap_allowed(&s.peer, MEDIA, CapabilityRole::Source) {
            bail!("media is not shared with this device");
        }
        let hash = req.str("hash");
        if !is_hash(hash) {
            bail!("bad hash");
        }
        let path = art_path(&self.media.art_dir, hash).context("unknown picture")?;
        let bytes = tokio::fs::read(path).await.context("unknown picture")?;
        a.ok(json!({ "size": bytes.len() })).await?;
        a.write(&bytes).await
    }
}

fn state_body(st: &MediaState) -> Value {
    json!({ "sessions": st.sessions, "volume": st.volume, "updated_at": st.updated_at })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn png(n: u8) -> Vec<u8> {
        let mut v = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        v.extend(std::iter::repeat_n(n, 100));
        v
    }

    #[test]
    fn pictures_are_checked_stored_by_hash_and_trimmed() {
        let dir = crate::storage::test_dir("art");
        assert_eq!(image_ext(&png(1)), Some("png"));
        assert_eq!(image_ext(&[0xff, 0xd8, 0xff, 0xe0]), Some("jpg"));
        assert!(save_art(&dir, b"GIF89a....").is_err(), "only PNG and JPEG");
        assert!(save_art(&dir, &vec![0xff; MAX_ART + 1]).is_err(), "at most 512 KiB");
        let h = save_art(&dir, &png(1)).unwrap();
        assert_eq!(h, data_encoding::HEXLOWER.encode(&Sha256::digest(png(1))));
        assert_eq!(art_path(&dir, &h), Some(dir.join(format!("{h}.png"))));
        assert_eq!(save_art(&dir, &png(1)).unwrap(), h, "the same picture again");
        for i in 2..=10 {
            save_art(&dir, &png(i)).unwrap();
            std::thread::sleep(Duration::from_millis(15));
        }
        trim_art(&dir, 4);
        let left = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(left, 4, "the newest four");
        assert!(art_path(&dir, &data_encoding::HEXLOWER.encode(&Sha256::digest(png(10)))).is_some());
        assert!(art_path(&dir, &h).is_none(), "the oldest went");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn updates_are_paced_and_the_newest_goes_out() {
        let (tx, rx) = watch::channel(0u64);
        let sent = Arc::new(AtomicUsize::new(0));
        let last = Arc::new(Mutex::new(0u64));
        let (sent2, last2, rx2) = (sent.clone(), last.clone(), tx.subscribe());
        let task = tokio::spawn(paced(rx, Duration::from_millis(250), move || {
            let (sent, last, rx) = (sent2.clone(), last2.clone(), rx2.clone());
            async move {
                sent.fetch_add(1, Ordering::SeqCst);
                *last.lock().unwrap() = *rx.borrow();
                true
            }
        }));
        // Twenty changes within 100 ms.
        for i in 1..=20u64 {
            tx.send(i).unwrap();
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        tokio::time::sleep(Duration::from_millis(600)).await;
        let n = sent.load(Ordering::SeqCst);
        assert!((1..=3).contains(&n), "at most four a second: {n} sends");
        assert_eq!(*last.lock().unwrap(), 20, "the newest state went out last");
        drop(tx);
        tokio::time::timeout(Duration::from_secs(2), task).await.unwrap().unwrap();
    }

    #[test]
    fn sessions_are_cleaned() {
        let s = MediaSession {
            id: "s".into(),
            app_id: "a".into(),
            app_name: "x".repeat(5000),
            title: "t".into(),
            artist: String::new(),
            album: String::new(),
            duration_ms: None,
            position_ms: None,
            position_at: 1,
            rate: f64::NAN,
            state: MediaPlayback::Playing,
            art: Some("../etc".into()),
            actions: vec![MediaAction::Play, MediaAction::Play, MediaAction::Pause],
        };
        let c = clean_session(s);
        assert_eq!(c.app_name.len(), MAX_TEXT);
        assert_eq!(c.rate, 1.0);
        assert_eq!(c.art, None);
        assert_eq!(c.actions, vec![MediaAction::Play, MediaAction::Pause]);
    }
}
