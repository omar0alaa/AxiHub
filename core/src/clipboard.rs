//! The `clipboard` capability: copy on one device, paste on the others.
//!
//! - The shell reports every local change with `clipboard_local_changed`; the core drops it when
//!   it is marked sensitive, when it is the echo of content the core itself just delivered, or
//!   when `auto_send` is off (it is still remembered for `send_clipboard`).
//! - **Echo prevention.** Content is identified by the SHA-256 of its bytes (text with line
//!   endings normalised to `\n`). Content that arrived from another device is remembered (the
//!   last 16 hashes), and a local change with one of those hashes is the shell writing what it
//!   received: it is not announced again, so nothing echoes around the hub. Images are also
//!   re-encoded by some clipboards, which changes their bytes, so a local image change within 3 s
//!   of applying a received image counts as its echo too.
//! - **Newest wins.** Each device has an outbox holding only the newest content (a `watch`
//!   channel): changes made while an earlier one is still being sent replace it. The receiver
//!   ignores updates older than the newest it has seen from that device, including images whose
//!   download finishes after a newer update arrived.
//! - Text up to 64 KiB travels inline in `clipboard.update`; images and longer text are fetched by
//!   the receiver on a data stream (`clipboard.data {hash}`), up to the receiver's
//!   `max_image_bytes`. The sender also refuses content above its own limit.
//! - Received content is never announced onwards: every device sends its own copies to every
//!   device directly.
//! - Per device (0.6.0): the last content sent to or received from each device is kept for this
//!   run (`get_last_clipboard_for`) and reported with `clipboard_exchanged` and an activity
//!   entry (`clipboard_sent` / `clipboard_received`, with the kind and size, never the text).

use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

use anyhow::{Context, bail};
use iroh::EndpointId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::watch;

use crate::{
    caps::CLIPBOARD,
    conn::session::Session,
    error::{CoreError, Result},
    hub::Inner,
    net::short,
    protocol::{Envelope, msg},
    storage::features::MAX_CLIPBOARD_BYTES,
    streams::{self, Answer},
    time::now_ms,
    types::*,
};

pub const INLINE_TEXT_MAX: usize = 64 * 1024;
const ECHO_MEMORY: usize = 16;
pub const IMAGE_ECHO_WINDOW: Duration = Duration::from_secs(3);
const KEEP_FILES: usize = 8;

/// Hex SHA-256 of content as the clipboard module identifies it.
pub fn content_hash(bytes: &[u8]) -> String {
    data_encoding::HEXLOWER.encode(&Sha256::digest(bytes))
}

/// Text as it is hashed and sent: line endings normalised to `\n`.
pub fn normalize_text(t: &str) -> String {
    t.replace("\r\n", "\n")
}

/// Remembers what arrived from other devices, to recognise its echo.
#[derive(Default)]
pub(crate) struct EchoGuard {
    received: VecDeque<String>,
    image_applied_at: Option<Instant>,
}

impl EchoGuard {
    pub fn note_received(&mut self, hash: &str, kind: ClipboardKind, applied: bool, now: Instant) {
        if !self.received.iter().any(|h| h == hash) {
            if self.received.len() == ECHO_MEMORY {
                self.received.pop_front();
            }
            self.received.push_back(hash.to_string());
        }
        if applied && kind == ClipboardKind::Image {
            self.image_applied_at = Some(now);
        }
    }

    /// Whether a local change is the shell writing received content back to the clipboard.
    pub fn is_echo(&self, hash: &str, kind: ClipboardKind, now: Instant) -> bool {
        self.received.iter().any(|h| h == hash)
            || (kind == ClipboardKind::Image
                && self.image_applied_at.is_some_and(|t| now.saturating_duration_since(t) < IMAGE_ECHO_WINDOW))
    }
}

/// Per sending device, the newest update number seen: older ones are dropped.
#[derive(Default)]
pub(crate) struct Newest {
    seen: HashMap<EndpointId, u64>,
}

impl Newest {
    /// Records an update; false if a newer (or the same) one was already seen.
    pub fn accept(&mut self, from: EndpointId, seq: u64) -> bool {
        match self.seen.get(&from) {
            Some(&n) if n >= seq => false,
            _ => {
                self.seen.insert(from, seq);
                true
            }
        }
    }

    /// Whether `seq` is still the newest from that device (an image finished downloading).
    pub fn is_newest(&self, from: &EndpointId, seq: u64) -> bool {
        self.seen.get(from) == Some(&seq)
    }
}

struct Local {
    content: ClipboardContent,
    hash: String,
}

#[derive(Default)]
struct ClipInner {
    guard: EchoGuard,
    newest: Newest,
    local: Option<Local>,
    last: Option<ClipboardContent>,
    seq: u64,
    /// Content this device can hand out by hash (images and long text), newest last.
    files: VecDeque<(String, PathBuf)>,
    outbox: HashMap<EndpointId, watch::Sender<Option<Value>>>,
    /// The last content exchanged with each device, either way (`get_last_clipboard_for`).
    per_device: HashMap<EndpointId, ClipboardRecord>,
}

pub(crate) struct ClipState {
    dir: PathBuf,
    inner: Mutex<ClipInner>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
struct UpdateBody {
    seq: u64,
    origin: String,
    kind: ClipboardKind,
    mime: String,
    size: u64,
    hash: String,
    #[serde(default)]
    time: u64,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    stream: bool,
}

fn ext_for(mime: &str, kind: ClipboardKind) -> &'static str {
    match (kind, mime) {
        (ClipboardKind::Text, _) => "txt",
        (_, "image/png") => "png",
        (_, "image/jpeg") => "jpg",
        (_, "image/gif") => "gif",
        (_, "image/webp") => "webp",
        (_, "image/bmp") => "bmp",
        _ => "bin",
    }
}

fn is_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl ClipState {
    pub fn new(data_dir: &Path) -> Self {
        let dir = data_dir.join("clipboard");
        // Start empty: these files only serve the current run.
        let _ = std::fs::remove_dir_all(&dir);
        ClipState { dir, inner: Mutex::new(ClipInner { seq: now_ms(), ..Default::default() }) }
    }

    /// Stores content under its hash (a copy the core owns) and forgets the oldest copies.
    fn keep_file(&self, hash: &str, ext: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(format!("{hash}.{ext}"));
        if !path.exists() {
            let tmp = self.dir.join(format!("{hash}.tmp"));
            std::fs::write(&tmp, bytes)?;
            std::fs::rename(&tmp, &path)?;
        }
        let mut inner = self.inner.lock().unwrap();
        inner.files.retain(|(h, _)| h != hash);
        inner.files.push_back((hash.to_string(), path.clone()));
        while inner.files.len() > KEEP_FILES {
            if let Some((_, old)) = inner.files.pop_front() {
                let _ = std::fs::remove_file(old);
            }
        }
        Ok(path)
    }

    fn file_for(&self, hash: &str) -> Option<PathBuf> {
        self.inner.lock().unwrap().files.iter().find(|(h, _)| h == hash).map(|(_, p)| p.clone())
    }
}

impl Inner {
    // ---------- commands ----------

    pub fn clipboard_local_changed(self: &Arc<Self>, content: Option<ClipboardContent>, sensitive: bool) -> Result<()> {
        self.ensure_running()?;
        if sensitive {
            // Never sent, not even by a later send_clipboard: forget the previous content too.
            self.clip.inner.lock().unwrap().local = None;
            self.ev.debug("[clipboard] local change marked sensitive: not sent");
            return Ok(());
        }
        let content = content.ok_or_else(|| CoreError::invalid("content may be left out only for sensitive content"))?;
        let settings = self.features.lock().unwrap().clipboard();
        let limit = settings.max_image_bytes.min(MAX_CLIPBOARD_BYTES);
        let (hash, size, text, data_path) = match content.kind {
            ClipboardKind::Text => {
                let t = normalize_text(content.text.as_deref().ok_or_else(|| CoreError::invalid("text content without text"))?);
                if t.is_empty() {
                    return Ok(());
                }
                let size = t.len() as u64;
                if size > limit.max(INLINE_TEXT_MAX as u64) {
                    return Err(CoreError::invalid(format!("the text is {size} bytes; the limit is {limit}")));
                }
                let hash = content_hash(t.as_bytes());
                if t.len() > INLINE_TEXT_MAX {
                    // Long text is fetched by hash, like an image.
                    self.clip.keep_file(&hash, "txt", t.as_bytes())?;
                }
                (hash, size, Some(t), None)
            }
            ClipboardKind::Image => {
                let src = content.data_path.as_deref().ok_or_else(|| CoreError::invalid("image content without data_path"))?;
                let meta = std::fs::metadata(src).map_err(|e| CoreError::invalid(format!("{src}: {e}")))?;
                if meta.len() > limit {
                    return Err(CoreError::invalid(format!(
                        "the image is {} bytes; the limit (max_image_bytes) is {limit}",
                        meta.len()
                    )));
                }
                let bytes = std::fs::read(src).map_err(|e| CoreError::invalid(format!("{src}: {e}")))?;
                let hash = content_hash(&bytes);
                let path = self.clip.keep_file(&hash, ext_for(&content.mime, ClipboardKind::Image), &bytes)?;
                (hash, bytes.len() as u64, None, Some(path.display().to_string()))
            }
        };
        let now = Instant::now();
        let local = ClipboardContent {
            kind: content.kind,
            mime: if content.mime.is_empty() { "text/plain".into() } else { content.mime.clone() },
            text,
            data_path,
            size,
            origin: self.id_hex(),
            time: if content.time == 0 { now_ms() } else { content.time },
        };
        {
            let mut inner = self.clip.inner.lock().unwrap();
            if inner.guard.is_echo(&hash, content.kind, now) {
                drop(inner);
                self.ev.debug("[clipboard] local change is content this device just received: not announced again");
                return Ok(());
            }
            if inner.local.as_ref().is_some_and(|l| l.hash == hash) {
                return Ok(()); // the same content reported again
            }
            inner.local = Some(Local { content: local.clone(), hash: hash.clone() });
        }
        if !settings.auto_send {
            return Ok(());
        }
        let peers: Vec<EndpointId> = self.sessions_for(CLIPBOARD, CapabilityRole::Source).iter().map(|s| s.peer).collect();
        if !peers.is_empty() {
            self.clipboard_send_to(&peers, &local, &hash);
        }
        Ok(())
    }

    pub async fn send_clipboard(self: &Arc<Self>, device_id: Option<&str>) -> Result<()> {
        let (content, hash) = {
            let inner = self.clip.inner.lock().unwrap();
            let l = inner.local.as_ref().ok_or_else(|| CoreError::not_found("there is no clipboard content to send"))?;
            (l.content.clone(), l.hash.clone())
        };
        let peers: Vec<EndpointId> = match device_id {
            Some(d) => vec![self.session_for(d, CLIPBOARD, CapabilityRole::Source)?.peer],
            None => self.sessions_for(CLIPBOARD, CapabilityRole::Source).iter().map(|s| s.peer).collect(),
        };
        if peers.is_empty() {
            return Err(CoreError::Unreachable("no device that takes the clipboard is connected".into()));
        }
        self.clipboard_send_to(&peers, &content, &hash);
        Ok(())
    }

    pub fn get_last_clipboard(&self) -> Option<ClipboardContent> {
        self.clip.inner.lock().unwrap().last.clone()
    }

    /// The most recent content exchanged with one device, either way (this run only).
    pub fn get_last_clipboard_for(&self, device_id: &str) -> Result<Option<ClipboardRecord>> {
        let id = crate::conn::parse_id(device_id)?;
        Ok(self.clip.inner.lock().unwrap().per_device.get(&id).cloned())
    }

    /// Remembers content exchanged with a device and reports it (`clipboard_exchanged`, activity).
    fn clipboard_exchanged(&self, peer: EndpointId, direction: ClipboardDirection, c: &ClipboardContent) {
        let rec = ClipboardRecord { device: peer.to_string(), direction, content: c.clone(), time: now_ms() };
        self.clip.inner.lock().unwrap().per_device.insert(peer, rec.clone());
        self.ev.emit(HubEvent::ClipboardExchanged(rec));
        let kind = if direction == ClipboardDirection::Sent { "clipboard_sent" } else { "clipboard_received" };
        let what = if c.kind == ClipboardKind::Text { "text" } else { "image" };
        self.record_activity(kind, Some(&peer), &[("kind", what.to_string()), ("size", c.size.to_string())]);
    }

    fn clipboard_send_to(self: &Arc<Self>, peers: &[EndpointId], c: &ClipboardContent, hash: &str) {
        let seq = {
            let mut inner = self.clip.inner.lock().unwrap();
            inner.seq += 1;
            inner.last = Some(c.clone());
            inner.seq
        };
        for p in peers {
            self.clipboard_exchanged(*p, ClipboardDirection::Sent, c);
        }
        let inline = c.kind == ClipboardKind::Text && c.text.as_ref().is_some_and(|t| t.len() <= INLINE_TEXT_MAX);
        let body = UpdateBody {
            seq,
            origin: c.origin.clone(),
            kind: c.kind,
            mime: c.mime.clone(),
            size: c.size,
            hash: hash.to_string(),
            time: c.time,
            text: if inline { c.text.clone() } else { None },
            stream: !inline,
        };
        let body = serde_json::to_value(&body).unwrap_or_default();
        self.ev.info(format!(
            "[clipboard] sending {} ({} bytes) to {} device(s)",
            if c.kind == ClipboardKind::Text { "text" } else { "an image" },
            c.size,
            peers.len()
        ));
        for p in peers {
            self.clipboard_enqueue(*p, body.clone());
        }
    }

    /// Puts the newest update in a device's outbox; its sender sends only the newest.
    fn clipboard_enqueue(self: &Arc<Self>, peer: EndpointId, body: Value) {
        let mut inner = self.clip.inner.lock().unwrap();
        if let Some(tx) = inner.outbox.get(&peer)
            && tx.send(Some(body.clone())).is_ok()
        {
            return;
        }
        let (tx, rx) = watch::channel(Some(body));
        inner.outbox.insert(peer, tx);
        self.rt.spawn(clipboard_sender(Arc::downgrade(self), peer, rx));
    }

    // ---------- settings ----------

    pub fn get_clipboard_settings(&self) -> ClipboardSettings {
        self.features.lock().unwrap().clipboard()
    }

    pub fn update_clipboard_settings(&self, patch: &ClipboardSettingsPatch) -> Result<ClipboardSettings> {
        self.features.lock().unwrap().update_clipboard(patch).map_err(CoreError::InvalidArgument)
    }

    // ---------- receiving ----------

    pub async fn clipboard_message(self: &Arc<Self>, s: &Arc<Session>, m: Envelope) {
        if m.ty != msg::CLIPBOARD_UPDATE {
            return;
        }
        let tag = short(&s.peer);
        if !self.cap_allowed(&s.peer, CLIPBOARD, CapabilityRole::Sink) {
            self.ev.debug(format!("[clipboard] ignored an update from {tag} (not allowed)"));
            return;
        }
        let b: UpdateBody = match serde_json::from_value(m.body) {
            Ok(b) => b,
            Err(e) => {
                self.ev.debug(format!("[clipboard] bad update from {tag}: {e}"));
                return;
            }
        };
        if !is_hash(&b.hash) {
            return;
        }
        {
            let mut inner = self.clip.inner.lock().unwrap();
            if !inner.newest.accept(s.peer, b.seq) {
                return;
            }
            if inner.local.as_ref().is_some_and(|l| l.hash == b.hash) {
                return; // this device already holds it
            }
        }
        let settings = self.features.lock().unwrap().clipboard();
        if !b.stream {
            let Some(text) = b.text.clone() else { return };
            if content_hash(text.as_bytes()) != b.hash {
                self.ev.debug(format!("[clipboard] update from {tag} does not match its hash; ignored"));
                return;
            }
            self.clipboard_deliver(s.peer, &b, Some(text), None, settings.auto_apply);
            return;
        }
        let limit = settings.max_image_bytes.min(MAX_CLIPBOARD_BYTES);
        if b.size > limit {
            self.ev.info(format!("[clipboard] {tag} offered {} bytes; this device takes at most {limit}", b.size));
            return;
        }
        let (inner, s, b) = (self.clone(), s.clone(), b.clone());
        self.rt.spawn(async move {
            match inner.clipboard_fetch(&s, &b, limit).await {
                Ok((text, path)) => {
                    if inner.clip.inner.lock().unwrap().newest.is_newest(&s.peer, b.seq) {
                        inner.clipboard_deliver(s.peer, &b, text, path, settings.auto_apply);
                    } else {
                        inner.ev.debug("[clipboard] a newer update arrived while this one downloaded; dropped");
                    }
                }
                Err(e) => inner.ev.info(format!("[clipboard] fetching content from {} failed: {e:#}", short(&s.peer))),
            }
        });
    }

    async fn clipboard_fetch(&self, s: &Session, b: &UpdateBody, limit: u64) -> anyhow::Result<(Option<String>, Option<String>)> {
        let mut f = streams::fetch(s, msg::CLIPBOARD_DATA, json!({ "hash": b.hash })).await?;
        let bytes = f.read_all(limit as usize).await?;
        if content_hash(&bytes) != b.hash {
            bail!("the content does not match its hash");
        }
        match b.kind {
            ClipboardKind::Text => Ok((Some(String::from_utf8(bytes).context("text is not UTF-8")?), None)),
            ClipboardKind::Image => {
                let path = self.clip.keep_file(&b.hash, ext_for(&b.mime, ClipboardKind::Image), &bytes)?;
                Ok((None, Some(path.display().to_string())))
            }
        }
    }

    fn clipboard_deliver(&self, from: EndpointId, b: &UpdateBody, text: Option<String>, path: Option<String>, apply: bool) {
        let content = ClipboardContent {
            kind: b.kind,
            mime: b.mime.clone(),
            size: text.as_ref().map(|t| t.len() as u64).unwrap_or(b.size),
            text,
            data_path: path,
            origin: if crate::storage::trust::is_device_id(&b.origin) { b.origin.clone() } else { from.to_string() },
            time: if b.time == 0 { now_ms() } else { b.time },
        };
        {
            let mut inner = self.clip.inner.lock().unwrap();
            inner.guard.note_received(&b.hash, b.kind, apply, Instant::now());
            inner.last = Some(content.clone());
            if apply {
                inner.local = Some(Local { content: content.clone(), hash: b.hash.clone() });
            }
        }
        self.ev.info(format!("[clipboard] received {} ({} bytes) from {}", if b.kind == ClipboardKind::Text { "text" } else { "an image" }, content.size, short(&from)));
        self.clipboard_exchanged(from, ClipboardDirection::Received, &content);
        self.ev.emit(HubEvent::ClipboardReceived(ClipboardReceived { from: from.to_string(), content, apply }));
    }

    pub async fn serve_clipboard_data(&self, s: &Session, req: &Envelope, a: &mut Answer) -> anyhow::Result<()> {
        if !self.cap_allowed(&s.peer, CLIPBOARD, CapabilityRole::Source) {
            bail!("clipboard is not shared with this device");
        }
        let hash = req.str("hash");
        let path = self.clip.file_for(hash);
        let bytes = match path {
            Some(p) => tokio::fs::read(&p).await?,
            None => {
                // Long text that is the current local content.
                let inner = self.clip.inner.lock().unwrap();
                match inner.local.as_ref() {
                    Some(l) if l.hash == hash => l.content.text.clone().unwrap_or_default().into_bytes(),
                    _ => bail!("that content is no longer available"),
                }
            }
        };
        a.ok(json!({ "size": bytes.len() })).await?;
        a.write(&bytes).await?;
        Ok(())
    }
}

/// Sends the newest update in a device's outbox whenever it changes. Ends with the hub.
async fn clipboard_sender(hub: Weak<Inner>, peer: EndpointId, mut rx: watch::Receiver<Option<Value>>) {
    loop {
        let body = rx.borrow_and_update().clone();
        let Some(inner) = hub.upgrade() else { return };
        if let Some(body) = body
            && let Some(s) = inner.live_session(&peer)
            && inner.cap_allowed(&peer, CLIPBOARD, CapabilityRole::Source)
            && let Err(e) = s.send(msg::CLIPBOARD_UPDATE, body).await
        {
            inner.ev.debug(format!("[clipboard] sending to {} failed: {e:#}", short(&peer)));
        }
        drop(inner);
        if rx.changed().await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(n: u8) -> EndpointId {
        iroh::SecretKey::from_bytes(&[n; 32]).public()
    }

    #[test]
    fn received_content_is_not_announced_again() {
        let mut g = EchoGuard::default();
        let t0 = Instant::now();
        let h = content_hash(normalize_text("hello\r\nworld").as_bytes());
        assert_eq!(h, content_hash(b"hello\nworld"), "line endings do not change the hash");
        assert!(!g.is_echo(&h, ClipboardKind::Text, t0));
        g.note_received(&h, ClipboardKind::Text, true, t0);
        assert!(g.is_echo(&h, ClipboardKind::Text, t0 + Duration::from_secs(60)), "the shell writing it back is an echo");
        assert!(!g.is_echo(&content_hash(b"new copy"), ClipboardKind::Text, t0), "a new copy is not");
        // Only the last 16 received hashes are remembered.
        for i in 0..ECHO_MEMORY {
            g.note_received(&content_hash(format!("x{i}").as_bytes()), ClipboardKind::Text, true, t0);
        }
        assert!(!g.is_echo(&h, ClipboardKind::Text, t0));
    }

    #[test]
    fn a_reencoded_image_right_after_applying_one_is_an_echo() {
        let mut g = EchoGuard::default();
        let t0 = Instant::now();
        g.note_received(&content_hash(b"png"), ClipboardKind::Image, true, t0);
        let reencoded = content_hash(b"png, re-encoded by the clipboard");
        assert!(g.is_echo(&reencoded, ClipboardKind::Image, t0 + Duration::from_secs(1)));
        assert!(!g.is_echo(&reencoded, ClipboardKind::Image, t0 + IMAGE_ECHO_WINDOW));
        assert!(!g.is_echo(&reencoded, ClipboardKind::Text, t0), "text needs an exact match");
        // Not applied (auto_apply off): no window.
        let mut g2 = EchoGuard::default();
        g2.note_received(&content_hash(b"png"), ClipboardKind::Image, false, t0);
        assert!(!g2.is_echo(&reencoded, ClipboardKind::Image, t0));
    }

    #[test]
    fn only_the_newest_update_from_a_device_counts() {
        let mut n = Newest::default();
        let (a, b) = (peer(1), peer(2));
        assert!(n.accept(a, 10));
        assert!(n.accept(a, 12));
        assert!(!n.accept(a, 11), "older than the newest");
        assert!(!n.accept(a, 12), "the same update twice");
        assert!(n.accept(b, 1), "counted per device");
        assert!(n.is_newest(&a, 12));
        assert!(n.accept(a, 13));
        assert!(!n.is_newest(&a, 12), "an image that finished after a newer update is dropped");
    }

    #[tokio::test]
    async fn the_outbox_keeps_only_the_newest() {
        // The outbox is a watch channel: several changes while the sender is busy leave only the
        // last one to send.
        let (tx, mut rx) = watch::channel(Some(json!(1)));
        assert_eq!(rx.borrow_and_update().clone(), Some(json!(1)));
        tx.send(Some(json!(2))).unwrap();
        tx.send(Some(json!(3))).unwrap();
        tx.send(Some(json!(4))).unwrap();
        rx.changed().await.unwrap();
        assert_eq!(rx.borrow_and_update().clone(), Some(json!(4)));
        assert!(!rx.has_changed().unwrap());
    }

    #[test]
    fn hashes_and_extensions() {
        assert!(is_hash(&content_hash(b"x")));
        assert!(!is_hash("../../etc/passwd"));
        assert_eq!(ext_for("image/jpeg", ClipboardKind::Image), "jpg");
        assert_eq!(ext_for("image/png", ClipboardKind::Text), "txt");
    }
}
